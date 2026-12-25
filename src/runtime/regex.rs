//! Python 1.0.1's `regex` module (0.8.0): a port of Tatu Ylonen's
//! `Modules/regexpr.c`, the Emacs-style regular expressions that 1.0.1
//! has instead of `re`, and of `Modules/regexmodule.c` around it; plus
//! `regsub` (`Lib/regsub.py`) and the constants of `regex_syntax`.
//!
//! The compiler and the matcher follow the C code step by step: the same
//! byte code, the same backtracking with a failure stack of at most 4100
//! points ("match failure" beyond it), registers that are not restored on
//! backtracking, and the run-time change of a loop's jump into an update
//! jump when the loop cannot backtrack.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::files::{from_bytes, to_bytes};
use crate::value::{self, Value};
use crate::{PyErr, PyResult};

// Compiled operations (`enum regexp_compiled_ops`).
const CEND: u8 = 0;
const CBOL: u8 = 1;
const CEOL: u8 = 2;
const CSET: u8 = 3;
const CEXACT: u8 = 4;
const CANYCHAR: u8 = 5;
const CSTART_MEMORY: u8 = 6;
const CEND_MEMORY: u8 = 7;
const CMATCH_MEMORY: u8 = 8;
const CJUMP: u8 = 9;
const CSTAR_JUMP: u8 = 10;
const CFAILURE_JUMP: u8 = 11;
const CUPDATE_FAILURE_JUMP: u8 = 12;
const CDUMMY_FAILURE_JUMP: u8 = 13;
const CBEGBUF: u8 = 14;
const CENDBUF: u8 = 15;
const CWORDBEG: u8 = 16;
const CWORDEND: u8 = 17;
const CWORDBOUND: u8 = 18;
const CNOTWORDBOUND: u8 = 19;
const CSYNTAXSPEC: u8 = 20;
const CNOTSYNTAXSPEC: u8 = 21;

// Syntax operations (`enum regexp_syntax_op`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum R {
    End,
    Normal,
    Anychar,
    Quote,
    Bol,
    Eol,
    Optional,
    Star,
    Plus,
    Or,
    Openpar,
    Closepar,
    Memory,
    ExtendedMemory,
    Openset,
    Begbuf,
    Endbuf,
    Wordchar,
    Notwordchar,
    Wordbeg,
    Wordend,
    Wordbound,
    Notwordbound,
}

pub const RE_NO_BK_PARENS: i64 = 1;
pub const RE_NO_BK_VBAR: i64 = 2;
pub const RE_BK_PLUS_QM: i64 = 4;
pub const RE_TIGHT_VBAR: i64 = 8;
pub const RE_NEWLINE_OR: i64 = 16;
pub const RE_CONTEXT_INDEP_OPS: i64 = 32;
pub const RE_ANSI_HEX: i64 = 64;
pub const RE_NO_GNU_EXTENSIONS: i64 = 128;

const RE_NREGS: usize = 100;
const NUM_LEVELS: usize = 5;
const MAX_NESTING: usize = 100;
const MAX_FAILURES: usize = 4100;
const SWORD: u8 = 1;

fn syntax_of(c: u8) -> u8 {
    if c.is_ascii_alphanumeric() { SWORD } else { 0 }
}

thread_local! {
    static SYNTAX: Cell<i64> = const { Cell::new(0) };
}

/// `regex.set_syntax(flags)`: returns the old flags.
pub fn set_syntax(s: i64) -> i64 {
    SYNTAX.with(|c| c.replace(s))
}

struct Tables {
    plain: [R; 256],
    quoted: [R; 256],
    prec: [u8; 23],
    context_indep: bool,
    ansi: bool,
    syntax: i64,
}

fn tables() -> Tables {
    let syntax = SYNTAX.with(|c| c.get());
    let mut plain = [R::Normal; 256];
    let mut quoted = [R::Normal; 256];
    for a in b'0'..=b'9' {
        quoted[a as usize] = R::Memory;
    }
    plain[b'\\' as usize] = R::Quote;
    if syntax & RE_NO_BK_PARENS != 0 {
        plain[b'(' as usize] = R::Openpar;
        plain[b')' as usize] = R::Closepar;
    } else {
        quoted[b'(' as usize] = R::Openpar;
        quoted[b')' as usize] = R::Closepar;
    }
    if syntax & RE_NO_BK_VBAR != 0 {
        plain[b'|' as usize] = R::Or;
    } else {
        quoted[b'|' as usize] = R::Or;
    }
    plain[b'*' as usize] = R::Star;
    if syntax & RE_BK_PLUS_QM != 0 {
        quoted[b'+' as usize] = R::Plus;
        quoted[b'?' as usize] = R::Optional;
    } else {
        plain[b'+' as usize] = R::Plus;
        plain[b'?' as usize] = R::Optional;
    }
    if syntax & RE_NEWLINE_OR != 0 {
        plain[b'\n' as usize] = R::Or;
    }
    plain[b'[' as usize] = R::Openset;
    plain[b'^' as usize] = R::Bol;
    plain[b'$' as usize] = R::Eol;
    plain[b'.' as usize] = R::Anychar;
    if syntax & RE_NO_GNU_EXTENSIONS == 0 {
        quoted[b'w' as usize] = R::Wordchar;
        quoted[b'W' as usize] = R::Notwordchar;
        quoted[b'<' as usize] = R::Wordbeg;
        quoted[b'>' as usize] = R::Wordend;
        quoted[b'b' as usize] = R::Wordbound;
        quoted[b'B' as usize] = R::Notwordbound;
        quoted[b'`' as usize] = R::Begbuf;
        quoted[b'\'' as usize] = R::Endbuf;
    }
    if syntax & RE_ANSI_HEX != 0 {
        quoted[b'v' as usize] = R::ExtendedMemory;
    }
    let mut prec = [4u8; 23];
    if syntax & RE_TIGHT_VBAR != 0 {
        prec[R::Or as usize] = 3;
        prec[R::Bol as usize] = 2;
        prec[R::Eol as usize] = 2;
    } else {
        prec[R::Or as usize] = 2;
        prec[R::Bol as usize] = 3;
        prec[R::Eol as usize] = 3;
    }
    prec[R::Closepar as usize] = 1;
    prec[R::End as usize] = 0;
    Tables {
        plain,
        quoted,
        prec,
        context_indep: syntax & RE_CONTEXT_INDEP_OPS != 0,
        ansi: syntax & RE_ANSI_HEX != 0,
        syntax,
    }
}

fn hex(c: u8) -> Option<u8> {
    (c as char).to_digit(16).map(|d| d as u8)
}

/// `re_compile_pattern`: the byte code, or 1.0.1's error message.
pub fn compile(regex: &[u8], translate: Option<&[u8]>) -> Result<Vec<u8>, &'static str> {
    let t = tables();
    let tr = |c: u8| translate.map_or(c, |tt| tt[c as usize]);
    let size = regex.len();
    let mut pattern: Vec<u8> = Vec::new();
    let mut starts = vec![0usize; NUM_LEVELS * MAX_NESTING];
    let mut starts_base = 0usize;
    let mut future_jumps: Vec<usize> = Vec::new();
    let mut current_level = 0usize;
    let mut open_registers: Vec<u8> = Vec::new();
    let mut next_register = 1usize;
    let mut paren_depth = 0usize;
    let mut beginning_context = true;
    let mut op = R::Normal;
    let mut pos = 0usize;
    starts[starts_base + current_level] = 0;

    macro_rules! nextchar {
        () => {{
            if pos >= size {
                return Err("Regular expression ends prematurely");
            }
            let c = regex[pos];
            pos += 1;
            c
        }};
    }
    let put_addr = |pattern: &mut Vec<u8>, offset: usize, addr: usize| {
        let disp = addr as i64 - offset as i64 - 2;
        pattern[offset] = (disp & 0xff) as u8;
        pattern[offset + 1] = ((disp >> 8) & 0xff) as u8;
    };
    let insert_jump = |pattern: &mut Vec<u8>, p: usize, ty: u8, addr: usize| {
        pattern.splice(p..p, [ty, 0, 0]);
        let disp = addr as i64 - (p + 1) as i64 - 2;
        pattern[p + 1] = (disp & 0xff) as u8;
        pattern[p + 2] = ((disp >> 8) & 0xff) as u8;
    };
    let ansi_translate = |c: u8, pos: &mut usize| -> Result<u8, &'static str> {
        Ok(match c {
            b'a' | b'A' => 7,
            b'b' | b'B' => 8,
            b'f' | b'F' => 12,
            b'n' | b'N' => 10,
            b'r' | b'R' => 13,
            b't' | b'T' => 9,
            b'v' | b'V' => 11,
            b'x' | b'X' => {
                if *pos + 2 > size {
                    return Err("Regular expression ends prematurely");
                }
                let (Some(h), Some(l)) = (hex(regex[*pos]), hex(regex[*pos + 1])) else {
                    return Err("Bad hexadecimal number");
                };
                *pos += 2;
                h * 16 + l
            }
            other => tr(other),
        })
    };

    while op != R::End {
        let mut ch = 0u8;
        if pos >= size {
            op = R::End;
        } else {
            ch = tr(nextchar!());
            op = t.plain[ch as usize];
            if op == R::Quote {
                ch = nextchar!();
                op = t.quoted[ch as usize];
                if op == R::Normal && t.ansi {
                    ch = ansi_translate(ch, &mut pos)?;
                }
            }
        }
        let level = t.prec[op as usize] as usize;
        if level > current_level {
            current_level += 1;
            while current_level < level {
                starts[starts_base + current_level] = pattern.len();
                current_level += 1;
            }
            starts[starts_base + current_level] = pattern.len();
        } else if level < current_level {
            current_level = level;
            while let Some(&j) = future_jumps.last() {
                if j < starts[starts_base + current_level] {
                    break;
                }
                future_jumps.pop();
                let end = pattern.len();
                put_addr(&mut pattern, j, end);
            }
        }
        let cls = starts[starts_base + current_level];
        // `normal_char` in the C code.
        let mut normal = false;
        match op {
            R::End => {}
            R::Normal => normal = true,
            R::Anychar => {
                starts[starts_base + current_level] = pattern.len();
                pattern.push(CANYCHAR);
            }
            R::Quote => unreachable!(),
            R::Bol => {
                if !beginning_context {
                    if t.context_indep {
                        return Err("Badly placed special character");
                    }
                    normal = true;
                } else {
                    starts[starts_base + current_level] = pattern.len();
                    pattern.push(CBOL);
                }
            }
            R::Eol => {
                let at_end = pos >= size
                    || if t.syntax & RE_NO_BK_VBAR != 0 {
                        regex[pos] == b'|'
                    } else {
                        pos + 1 < size && regex[pos] == b'\\' && regex[pos + 1] == b'|'
                    }
                    || if t.syntax & RE_NO_BK_PARENS != 0 {
                        regex[pos] == b')'
                    } else {
                        pos + 1 < size && regex[pos] == b'\\' && regex[pos + 1] == b')'
                    };
                if !at_end {
                    if t.context_indep {
                        return Err("Badly placed special character");
                    }
                    normal = true;
                } else {
                    starts[starts_base + current_level] = pattern.len();
                    pattern.push(CEOL);
                }
            }
            R::Optional => {
                if beginning_context {
                    if t.context_indep {
                        return Err("Badly placed special character");
                    }
                    normal = true;
                } else if cls != pattern.len() {
                    let addr = pattern.len() + 3;
                    insert_jump(&mut pattern, cls, CFAILURE_JUMP, addr);
                }
            }
            R::Star | R::Plus => {
                if beginning_context {
                    if t.context_indep {
                        return Err("Badly placed special character");
                    }
                    normal = true;
                } else if cls != pattern.len() {
                    let addr = pattern.len() + 6;
                    insert_jump(&mut pattern, cls, CFAILURE_JUMP, addr);
                    let at = pattern.len();
                    insert_jump(&mut pattern, at, CSTAR_JUMP, cls);
                    if op == R::Plus {
                        insert_jump(&mut pattern, cls, CDUMMY_FAILURE_JUMP, cls + 6);
                    }
                }
            }
            R::Or => {
                let addr = pattern.len() + 6;
                insert_jump(&mut pattern, cls, CFAILURE_JUMP, addr);
                if future_jumps.len() >= MAX_NESTING {
                    return Err("Regular expression too complex");
                }
                pattern.push(CJUMP);
                future_jumps.push(pattern.len());
                pattern.push(0);
                pattern.push(0);
                starts[starts_base + current_level] = pattern.len();
            }
            R::Openpar => {
                starts[starts_base + current_level] = pattern.len();
                if next_register < RE_NREGS {
                    pattern.push(CSTART_MEMORY);
                    pattern.push(next_register as u8);
                    open_registers.push(next_register as u8);
                    next_register += 1;
                }
                paren_depth += 1;
                if starts_base < (MAX_NESTING - 1) * NUM_LEVELS {
                    starts_base += NUM_LEVELS;
                } else {
                    return Err("Regular expression too complex");
                }
                current_level = 0;
                starts[starts_base + current_level] = pattern.len();
            }
            R::Closepar => {
                if paren_depth == 0 {
                    return Err("Badly placed parenthesis");
                }
                starts_base -= NUM_LEVELS;
                current_level = t.prec[R::Openpar as usize] as usize;
                paren_depth -= 1;
                if paren_depth < open_registers.len() {
                    pattern.push(CEND_MEMORY);
                    let r = open_registers.pop().expect("an open register");
                    pattern.push(r);
                }
            }
            R::Memory => {
                if ch == b'0' {
                    return Err("Bad match register number");
                }
                starts[starts_base + current_level] = pattern.len();
                pattern.push(CMATCH_MEMORY);
                pattern.push(ch - b'0');
            }
            R::ExtendedMemory => {
                let c1 = nextchar!();
                if !c1.is_ascii_digit() {
                    return Err("Bad match register number");
                }
                let a = nextchar!();
                if !a.is_ascii_digit() {
                    return Err("Bad match register number");
                }
                // As in the C code: the first digit is the units.
                let n = 10 * (a - b'0') as usize + (c1 - b'0') as usize;
                if n == 0 || n >= RE_NREGS {
                    return Err("Bad match register number");
                }
                starts[starts_base + current_level] = pattern.len();
                pattern.push(CMATCH_MEMORY);
                pattern.push(n as u8);
            }
            R::Openset => {
                starts[starts_base + current_level] = pattern.len();
                pattern.push(CSET);
                let offset = pattern.len();
                pattern.extend_from_slice(&[0u8; 32]);
                let mut c = tr(nextchar!());
                let complement = c == b'^';
                if complement {
                    c = tr(nextchar!());
                }
                let mut prev: i32 = -1;
                let mut range = false;
                let mut firstchar = true;
                while c != b']' || firstchar {
                    firstchar = false;
                    if t.ansi && c == b'\\' {
                        let n = nextchar!();
                        c = ansi_translate(n, &mut pos)?;
                    }
                    if range {
                        let mut a = prev;
                        while a <= c as i32 {
                            pattern[offset + (a as usize) / 8] |= 1 << (a & 7);
                            a += 1;
                        }
                        prev = -1;
                        range = false;
                    } else if prev != -1 && c == b'-' {
                        range = true;
                    } else {
                        pattern[offset + (c as usize) / 8] |= 1 << (c & 7);
                        prev = c as i32;
                    }
                    c = tr(nextchar!());
                }
                if range {
                    pattern[offset + (b'-' as usize) / 8] |= 1 << (b'-' & 7);
                }
                if complement {
                    for b in &mut pattern[offset..offset + 32] {
                        *b ^= 0xff;
                    }
                }
            }
            R::Begbuf => {
                starts[starts_base + current_level] = pattern.len();
                pattern.push(CBEGBUF);
            }
            R::Endbuf => {
                starts[starts_base + current_level] = pattern.len();
                pattern.push(CENDBUF);
            }
            R::Wordchar | R::Notwordchar => {
                starts[starts_base + current_level] = pattern.len();
                pattern.push(if op == R::Wordchar {
                    CSYNTAXSPEC
                } else {
                    CNOTSYNTAXSPEC
                });
                pattern.push(SWORD);
            }
            R::Wordbeg => {
                starts[starts_base + current_level] = pattern.len();
                pattern.push(CWORDBEG);
            }
            R::Wordend => {
                starts[starts_base + current_level] = pattern.len();
                pattern.push(CWORDEND);
            }
            R::Wordbound => {
                starts[starts_base + current_level] = pattern.len();
                pattern.push(CWORDBOUND);
            }
            R::Notwordbound => {
                starts[starts_base + current_level] = pattern.len();
                pattern.push(CNOTWORDBOUND);
            }
        }
        if normal {
            starts[starts_base + current_level] = pattern.len();
            pattern.push(CEXACT);
            pattern.push(ch);
        }
        beginning_context = op == R::Openpar || op == R::Or;
    }
    if starts_base != 0 {
        return Err("Badly placed parenthesis");
    }
    pattern.push(CEND);
    Ok(pattern)
}

fn disp(code: &[u8], at: usize) -> i64 {
    (code[at] as u16 | (code[at + 1] as u16) << 8) as i16 as i64
}

fn fastmap_aux(
    code: &[u8],
    mut pos: usize,
    visited: &mut [bool],
    can_be_null: &mut u8,
    map: &mut [bool; 256],
) {
    if visited[pos] {
        return;
    }
    visited[pos] = true;
    loop {
        let op = code[pos];
        pos += 1;
        match op {
            CEND => {
                *can_be_null = 1;
                return;
            }
            CBOL | CBEGBUF | CENDBUF | CWORDBEG | CWORDEND | CWORDBOUND | CNOTWORDBOUND => {}
            CSYNTAXSPEC | CNOTSYNTAXSPEC => {
                let sc = code[pos];
                for (a, m) in map.iter_mut().enumerate() {
                    if (syntax_of(a as u8) == sc) == (op == CSYNTAXSPEC) {
                        *m = true;
                    }
                }
                return;
            }
            CEOL => {
                map[b'\n' as usize] = true;
                if *can_be_null == 0 {
                    *can_be_null = 2;
                }
                return;
            }
            CSET => {
                for b in 0..256usize {
                    if code[pos + b / 8] & (1 << (b & 7)) != 0 {
                        map[b] = true;
                    }
                }
                return;
            }
            CEXACT => {
                map[code[pos] as usize] = true;
                return;
            }
            CANYCHAR => {
                for (a, m) in map.iter_mut().enumerate() {
                    if a != b'\n' as usize {
                        *m = true;
                    }
                }
                return;
            }
            CSTART_MEMORY | CEND_MEMORY => pos += 1,
            CMATCH_MEMORY => {
                *can_be_null = 1;
                return;
            }
            CJUMP | CDUMMY_FAILURE_JUMP | CUPDATE_FAILURE_JUMP | CSTAR_JUMP => {
                let a = disp(code, pos);
                pos = (pos as i64 + 2 + a) as usize;
                if visited[pos] {
                    return;
                }
                visited[pos] = true;
            }
            CFAILURE_JUMP => {
                let a = disp(code, pos);
                pos += 2;
                let target = (pos as i64 + a) as usize;
                fastmap_aux(code, target, visited, can_be_null, map);
            }
            _ => unreachable!("regex: unknown op {op}"),
        }
    }
}

/// `re_do_compile_fastmap`: the first bytes a match from `pos` can start
/// with, and whether it can match nothing (1) or nothing at the end (2).
fn fastmap(code: &[u8], pos: usize) -> ([bool; 256], u8) {
    let mut map = [false; 256];
    let mut can_be_null = 0u8;
    let mut visited = vec![false; code.len() + 1];
    fastmap_aux(code, pos, &mut visited, &mut can_be_null, &mut map);
    (map, can_be_null)
}

/// The registers of the last match, as `(start, end)` pairs.
pub type Regs = Vec<(i64, i64)>;

enum Match {
    Len(usize, Regs),
    No,
    Error,
}

/// `re_match`: matches at `pos`. `code` may be changed (star jumps).
fn re_match(code: &mut [u8], translate: Option<&[u8]>, s: &[u8], pos: usize) -> Match {
    let size = s.len();
    let tr = |c: u8| translate.map_or(c, |t| t[c as usize]);
    let mut regstart = [0usize; RE_NREGS];
    let mut regend: [Option<usize>; RE_NREGS] = [None; RE_NREGS];
    // (text or None for a dummy point, code)
    let mut failures: Vec<(Option<usize>, usize)> = Vec::new();
    let mut text = pos;
    let mut pc = 0usize;
    let word = |i: usize| syntax_of(s[i]) == SWORD;
    loop {
        let mut fail = false;
        let op = code[pc];
        pc += 1;
        match op {
            CEND => {
                let mut regs = vec![(-1i64, -1i64); RE_NREGS];
                regs[0] = (pos as i64, text as i64);
                for a in 1..RE_NREGS {
                    if let Some(e) = regend[a] {
                        regs[a] = (regstart[a] as i64, e as i64);
                    }
                }
                return Match::Len(text - pos, regs);
            }
            CBOL => fail = !(text == 0 || s[text - 1] == b'\n'),
            CEOL => fail = !(text == size || s[text] == b'\n'),
            CSET => {
                if text == size {
                    fail = true;
                } else {
                    let ch = tr(s[text]);
                    text += 1;
                    if code[pc + ch as usize / 8] & (1 << (ch & 7)) != 0 {
                        pc += 32;
                    } else {
                        fail = true;
                    }
                }
            }
            CEXACT => {
                if text == size {
                    fail = true;
                } else {
                    let ch = tr(s[text]);
                    text += 1;
                    fail = ch != code[pc];
                    pc += 1;
                }
            }
            CANYCHAR => {
                if text == size {
                    fail = true;
                } else {
                    let ch = tr(s[text]);
                    text += 1;
                    fail = ch == b'\n';
                }
            }
            CSTART_MEMORY => {
                regstart[code[pc] as usize] = text;
                pc += 1;
            }
            CEND_MEMORY => {
                regend[code[pc] as usize] = Some(text);
                pc += 1;
            }
            CMATCH_MEMORY => {
                let reg = code[pc] as usize;
                pc += 1;
                match regend[reg] {
                    None => fail = true,
                    Some(e) => {
                        let mut r = regstart[reg];
                        while r < e {
                            if text == size || tr(s[text]) != tr(s[r]) {
                                fail = true;
                                break;
                            }
                            text += 1;
                            r += 1;
                        }
                    }
                }
            }
            CSTAR_JUMP => {
                let a = disp(code, pc);
                pc += 2;
                let p1_start = (pc as i64 + a + 3) as usize;
                let p2 = pc;
                if star_can_update(code, p1_start, p2) {
                    // make_update_jump
                    let a3 = a + 3;
                    code[pc - 3] = CUPDATE_FAILURE_JUMP;
                    code[pc - 2] = (a3 & 0xff) as u8;
                    code[pc - 1] = ((a3 >> 8) & 0xff) as u8;
                    if let Some(top) = failures.last_mut() {
                        top.0 = Some(text);
                    }
                    pc = (pc as i64 + a3) as usize;
                } else {
                    // make_normal_jump
                    code[pc - 3] = CJUMP;
                    pc = (pc as i64 + a) as usize;
                }
            }
            CUPDATE_FAILURE_JUMP => {
                if let Some(top) = failures.last_mut() {
                    top.0 = Some(text);
                }
                let a = disp(code, pc);
                pc = (pc as i64 + 2 + a) as usize;
            }
            CJUMP => {
                let a = disp(code, pc);
                pc = (pc as i64 + 2 + a) as usize;
            }
            CDUMMY_FAILURE_JUMP | CFAILURE_JUMP => {
                if failures.len() == MAX_FAILURES {
                    return Match::Error;
                }
                let a = disp(code, pc);
                pc += 2;
                if op == CDUMMY_FAILURE_JUMP {
                    let b = disp(code, pc + 1);
                    failures.push((None, (pc as i64 + b + 3) as usize));
                    pc = (pc as i64 + a) as usize;
                } else {
                    failures.push((Some(text), (pc as i64 + a) as usize));
                }
            }
            CBEGBUF => fail = text != 0,
            CENDBUF => fail = text != size,
            CWORDBEG => {
                fail = text == size || !word(text) || (text != 0 && word(text - 1));
            }
            CWORDEND => {
                fail = text == 0 || !word(text - 1) || (text != size && word(text));
            }
            CWORDBOUND => {
                fail = !(text == 0 || text == size || (word(text - 1) ^ word(text)));
            }
            CNOTWORDBOUND => {
                fail = text == 0 || text == size || !(word(text - 1) ^ word(text));
            }
            CSYNTAXSPEC | CNOTSYNTAXSPEC => {
                if text == size {
                    fail = true;
                } else {
                    let ch = tr(s[text]);
                    text += 1;
                    let same = syntax_of(ch) == code[pc];
                    pc += 1;
                    fail = same != (op == CSYNTAXSPEC);
                }
            }
            _ => unreachable!("regex: unknown op {op}"),
        }
        if fail {
            loop {
                match failures.pop() {
                    None => return Match::No,
                    Some((None, _)) => continue,
                    Some((Some(t), c)) => {
                        text = t;
                        pc = c;
                        break;
                    }
                }
            }
        }
    }
}

/// The analysis of `Cstar_jump`: whether the loop from `p1` (after its
/// failure jump) to `p2` (after the star jump) can never need to
/// backtrack into an earlier pass.
fn star_can_update(code: &[u8], mut p1: usize, p2: usize) -> bool {
    let (map, _) = fastmap(code, p2);
    loop {
        let op = code[p1];
        p1 += 1;
        match op {
            CBOL | CEOL | CBEGBUF | CENDBUF | CWORDBEG | CWORDEND | CWORDBOUND | CNOTWORDBOUND => {
                continue;
            }
            CSTART_MEMORY | CEND_MEMORY => {
                p1 += 1;
                continue;
            }
            CEXACT => {
                if map[code[p1] as usize] {
                    return false;
                }
                p1 += 1;
            }
            CANYCHAR => {
                if (0..256).any(|b| b != b'\n' as usize && map[b]) {
                    return false;
                }
            }
            CSET => {
                if (0..256).any(|b| code[p1 + b / 8] & (1 << (b & 7)) != 0 && map[b]) {
                    return false;
                }
                p1 += 32;
            }
            _ => return false,
        }
        break;
    }
    while p1 != p2 - 3 {
        let op = code[p1];
        p1 += 1;
        match op {
            CBOL | CEOL | CANYCHAR | CBEGBUF | CENDBUF | CWORDBEG | CWORDEND | CWORDBOUND
            | CNOTWORDBOUND => {}
            CSET => p1 += 32,
            CEXACT | CSTART_MEMORY | CEND_MEMORY | CMATCH_MEMORY | CSYNTAXSPEC | CNOTSYNTAXSPEC => {
                p1 += 1
            }
            CJUMP | CSTAR_JUMP | CFAILURE_JUMP | CUPDATE_FAILURE_JUMP | CDUMMY_FAILURE_JUMP => {
                return false;
            }
            _ => {}
        }
    }
    true
}

/// `re_search` forwards from `pos` to the end: the position of the first
/// match.
fn re_search(code: &mut [u8], translate: Option<&[u8]>, s: &[u8], mut pos: usize) -> Match {
    let (map, can_be_null) = fastmap(code, 0);
    let use_map = can_be_null != 1;
    let anchor = match code[0] {
        CBOL => 1,
        CBEGBUF => 2,
        _ => 0,
    };
    let size = s.len();
    let tr = |c: u8| translate.map_or(c, |t| t[c as usize]);
    if anchor == 2 && pos != 0 {
        return Match::No;
    }
    loop {
        if use_map {
            while pos < size && !map[tr(s[pos]) as usize] {
                pos += 1;
            }
            if pos == size && can_be_null == 0 {
                return Match::No;
            }
        }
        if anchor == 1 && pos > 0 && s[pos - 1] != b'\n' {
            // not at the start of a line
        } else {
            match re_match(code, translate, s, pos) {
                Match::Len(_, regs) => return Match::Len(pos, regs),
                Match::Error => return Match::Error,
                Match::No => {}
            }
        }
        if pos >= size || anchor == 2 {
            return Match::No;
        }
        pos += 1;
    }
}

// ---------------------------------------------------------------------------
// The regex object (`Modules/regexmodule.c`)

pub struct RegexObj {
    code: RefCell<Vec<u8>>,
    translate: Option<Rc<str>>,
    last: RefCell<Option<(Rc<str>, Regs)>>,
}

fn error(m: &str, line: u32) -> PyErr {
    value::raise(&Value::str("regex.error"), Some(Value::str(m)), line)
}

fn bad(line: u32) -> PyErr {
    value::bad_argument(line)
}

/// `regex.compile(pattern[, translate])`.
pub fn new(pat: &Value, translate: Option<&Value>, line: u32) -> PyResult<Value> {
    let Value::Str(p) = pat else {
        return Err(bad(line));
    };
    let tr = match translate {
        None => None,
        Some(Value::Str(t)) => {
            if t.chars().count() != 256 {
                return Err(error("translation table must be 256 bytes", line));
            }
            Some(t.clone())
        }
        Some(_) => return Err(bad(line)),
    };
    let tbytes = tr.as_ref().map(|t| to_bytes(t));
    let code = compile(&to_bytes(p), tbytes.as_deref()).map_err(|m| error(m, line))?;
    Ok(Value::Regex(Rc::new(RegexObj {
        code: RefCell::new(code),
        translate: tr,
        last: RefCell::new(None),
    })))
}

impl RegexObj {
    fn run(&self, args: &[Value], search: bool, line: u32) -> PyResult<Value> {
        let (s, offset) = match args {
            [Value::Str(s)] => (s.clone(), 0),
            [Value::Str(s), o] => (s.clone(), o.as_int().ok_or_else(|| bad(line))?),
            _ => return Err(bad(line)),
        };
        let bytes = to_bytes(&s);
        if offset < 0 || offset as usize > bytes.len() {
            return Err(error(
                if search {
                    "search offset out of range"
                } else {
                    "match offset out of range"
                },
                line,
            ));
        }
        *self.last.borrow_mut() = None;
        let tbytes = self.translate.as_ref().map(|t| to_bytes(t));
        let mut code = self.code.borrow_mut();
        let r = if search {
            re_search(&mut code, tbytes.as_deref(), &bytes, offset as usize)
        } else {
            re_match(&mut code, tbytes.as_deref(), &bytes, offset as usize)
        };
        match r {
            Match::Len(n, regs) => {
                *self.last.borrow_mut() = Some((s, regs));
                Ok(Value::Int(n as i64))
            }
            Match::No => Ok(Value::Int(-1)),
            Match::Error => Err(error("match failure", line)),
        }
    }

    fn group(&self, arg: &Value, line: u32) -> PyResult<Value> {
        if let Value::Tuple(t) = arg {
            let mut out = Vec::new();
            for v in t.iter() {
                out.push(self.group(v, line)?);
            }
            return Ok(Value::tuple(out));
        }
        let i = arg.as_int().ok_or_else(|| bad(line))?;
        if i < 0 || i >= RE_NREGS as i64 {
            return Err(error("group() index out of range", line));
        }
        let last = self.last.borrow();
        let Some((s, regs)) = last.as_ref() else {
            return Err(error(
                "group() only valid after successful match/search",
                line,
            ));
        };
        let (a, b) = regs[i as usize];
        if a < 0 || b < 0 {
            return Ok(Value::None);
        }
        Ok(from_bytes(&to_bytes(s)[a as usize..b as usize]))
    }

    /// `regs`, `last` and `translate`.
    pub fn getattr(&self, name: &str, line: u32) -> PyResult<Value> {
        let last = self.last.borrow();
        match name {
            "regs" => Ok(match last.as_ref() {
                None => Value::None,
                Some((_, regs)) => Value::tuple(
                    regs.iter()
                        .map(|&(a, b)| Value::tuple(vec![Value::Int(a), Value::Int(b)]))
                        .collect(),
                ),
            }),
            "last" => Ok(match last.as_ref() {
                None => Value::None,
                Some((s, _)) => Value::Str(s.clone()),
            }),
            "translate" => Ok(match &self.translate {
                None => Value::None,
                Some(t) => Value::Str(t.clone()),
            }),
            "__members__" => Ok(Value::list(vec![
                Value::str("last"),
                Value::str("regs"),
                Value::str("translate"),
            ])),
            _ => Err(PyErr::new(crate::ErrorKind::AttributeError, name, line)),
        }
    }
}

/// A method of a regex object.
/// `reg_methods`.
pub const METHODS: &[&str] = &["match", "search", "group"];

pub fn call_method(r: &RegexObj, name: &str, args: &[Value], line: u32) -> PyResult<Value> {
    match name {
        "match" => r.run(args, false, line),
        "search" => r.run(args, true, line),
        "group" => match args {
            [one] => r.group(one, line),
            [] => Err(bad(line)),
            many => r.group(&Value::tuple(many.to_vec()), line),
        },
        _ => Err(PyErr::new(crate::ErrorKind::AttributeError, name, line)),
    }
}

thread_local! {
    static CACHE: RefCell<Option<(Rc<str>, i64, Value)>> = const { RefCell::new(None) };
}

/// The compiled form of a pattern for `regex.match` and `regex.search`,
/// which keep the last one (`update_cache`).
fn cached(pat: &Value, line: u32) -> PyResult<Value> {
    let Value::Str(p) = pat else {
        return Err(bad(line));
    };
    let syntax = SYNTAX.with(|c| c.get());
    if let Some(v) = CACHE.with(|c| {
        c.borrow()
            .as_ref()
            .filter(|(cp, cs, _)| cp == p && *cs == syntax)
            .map(|(_, _, v)| v.clone())
    }) {
        return Ok(v);
    }
    let v = new(pat, None, line)?;
    CACHE.with(|c| *c.borrow_mut() = Some((p.clone(), syntax, v.clone())));
    Ok(v)
}

fn compiled(pat: &Value, line: u32) -> PyResult<Rc<RegexObj>> {
    match pat {
        Value::Regex(r) => Ok(r.clone()),
        Value::Str(_) => match cached_regsub(pat, line)? {
            Value::Regex(r) => Ok(r),
            _ => unreachable!(),
        },
        _ => Err(bad(line)),
    }
}

thread_local! {
    static REGSUB: RefCell<Vec<(Rc<str>, i64, Value)>> = const { RefCell::new(Vec::new()) };
}

/// `regsub.compile`: a string pattern is compiled once and kept.
fn cached_regsub(pat: &Value, line: u32) -> PyResult<Value> {
    let Value::Str(p) = pat else {
        return Err(bad(line));
    };
    let syntax = SYNTAX.with(|c| c.get());
    if let Some(v) = REGSUB.with(|c| {
        c.borrow()
            .iter()
            .find(|(cp, cs, _)| cp == p && *cs == syntax)
            .map(|(_, _, v)| v.clone())
    }) {
        return Ok(v);
    }
    let v = new(pat, None, line)?;
    REGSUB.with(|c| c.borrow_mut().push((p.clone(), syntax, v.clone())));
    Ok(v)
}

/// `regsub.expand`: `\digit` becomes that group, `\\` a backslash, and
/// any other escape stays as it is.
fn expand(repl: &[u8], regs: &Regs, s: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < repl.len() {
        let c = repl[i];
        i += 1;
        if c != b'\\' || i >= repl.len() {
            out.push(c);
        } else {
            let c = repl[i];
            i += 1;
            if c.is_ascii_digit() {
                let (a, b) = regs[(c - b'0') as usize];
                // regsub.py slices str[a:b]; -1 slices from the end.
                let n = s.len() as i64;
                let fix = |x: i64| if x < 0 { (x + n).max(0) } else { x.min(n) } as usize;
                let (a, b) = (fix(a), fix(b));
                if a < b {
                    out.extend_from_slice(&s[a..b]);
                }
            } else if c == b'\\' {
                out.push(c);
            } else {
                out.push(b'\\');
                out.push(c);
            }
        }
    }
    out
}

fn search_at(r: &RegexObj, s: &Rc<str>, start: usize, line: u32) -> PyResult<Option<Regs>> {
    let v = r.run(
        &[Value::Str(s.clone()), Value::Int(start as i64)],
        true,
        line,
    )?;
    if v.as_int() == Some(-1) {
        return Ok(None);
    }
    Ok(r.last.borrow().as_ref().map(|(_, regs)| regs.clone()))
}

fn text(v: &Value, line: u32) -> PyResult<Rc<str>> {
    match v {
        Value::Str(s) => Ok(s.clone()),
        _ => Err(bad(line)),
    }
}

/// `regsub.sub`, `regsub.gsub` and `regsub.split`.
fn regsub(name: &str, args: &[Value], line: u32) -> PyResult<Value> {
    let arg = |i: usize| args.get(i).cloned().unwrap_or(Value::None);
    match name {
        "sub" => {
            let prog = compiled(&arg(0), line)?;
            let repl = to_bytes(&text(&arg(1), line)?);
            let s = text(&arg(2), line)?;
            let b = to_bytes(&s);
            match search_at(&prog, &s, 0, line)? {
                None => Ok(Value::Str(s)),
                Some(regs) => {
                    let (x, y) = (regs[0].0 as usize, regs[0].1 as usize);
                    let mut out = b[..x].to_vec();
                    out.extend(expand(&repl, &regs, &b));
                    out.extend_from_slice(&b[y..]);
                    Ok(from_bytes(&out))
                }
            }
        }
        "gsub" => {
            let prog = compiled(&arg(0), line)?;
            let repl = to_bytes(&text(&arg(1), line)?);
            let s = text(&arg(2), line)?;
            let b = to_bytes(&s);
            let mut new = Vec::new();
            let mut start = 0usize;
            let mut first = true;
            while let Some(mut regs) = search_at(&prog, &s, start, line)? {
                let (mut x, mut y) = (regs[0].0 as usize, regs[0].1 as usize);
                if x == y && y == start && !first {
                    if start >= b.len() {
                        break;
                    }
                    match search_at(&prog, &s, start + 1, line)? {
                        None => break,
                        Some(r) => {
                            regs = r;
                            x = regs[0].0 as usize;
                            y = regs[0].1 as usize;
                        }
                    }
                }
                new.extend_from_slice(&b[start..x]);
                new.extend(expand(&repl, &regs, &b));
                start = y;
                first = false;
            }
            new.extend_from_slice(&b[start.min(b.len())..]);
            Ok(from_bytes(&new))
        }
        "split" => {
            let s = text(&arg(0), line)?;
            let prog = compiled(&arg(1), line)?;
            let b = to_bytes(&s);
            let mut res = Vec::new();
            let (mut start, mut next) = (0usize, 0usize);
            while let Some(regs) = search_at(&prog, &s, next, line)? {
                let (x, y) = (regs[0].0 as usize, regs[0].1 as usize);
                if x == y {
                    next += 1;
                    if next >= b.len() {
                        break;
                    }
                } else {
                    res.push(from_bytes(&b[start..x]));
                    start = y;
                    next = y;
                }
            }
            res.push(from_bytes(&b[start..]));
            Ok(Value::list(res))
        }
        _ => Err(bad(line)),
    }
}

/// `regex.casefold`: a translation table that folds upper case to lower.
pub fn casefold() -> Value {
    from_bytes(
        &(0..=255u8)
            .map(|c| c.to_ascii_lowercase())
            .collect::<Vec<u8>>(),
    )
}

/// A function of `regex` or `regsub`, by qualified name.
pub fn call(name: &str, args: &[Value], line: u32) -> PyResult<Value> {
    let arg = |i: usize| args.get(i).cloned().unwrap_or(Value::None);
    match name {
        "regex.compile" => new(&arg(0), args.get(1), line),
        "regex.match" | "regex.search" => {
            let [_, s] = args else {
                return Err(bad(line));
            };
            let v = cached(&arg(0), line)?;
            let Value::Regex(r) = v else { unreachable!() };
            r.run(std::slice::from_ref(s), name == "regex.search", line)
        }
        "regex.set_syntax" => Ok(Value::Int(set_syntax(
            arg(0).as_int().ok_or_else(|| bad(line))?,
        ))),
        "regsub.sub" => regsub("sub", args, line),
        "regsub.gsub" => regsub("gsub", args, line),
        "regsub.split" => regsub("split", args, line),
        _ => Err(bad(line)),
    }
}

/// `regex.error`, `regex.casefold` and the `regex_syntax` constants.
pub fn attr(name: &str) -> Option<Value> {
    let i = |n: i64| Some(Value::Int(n));
    match name {
        "regex.error" => Some(Value::str("regex.error")),
        "regex.casefold" => Some(casefold()),
        "regex_syntax.RE_NO_BK_PARENS" => i(RE_NO_BK_PARENS),
        "regex_syntax.RE_NO_BK_VBAR" => i(RE_NO_BK_VBAR),
        "regex_syntax.RE_BK_PLUS_QM" => i(RE_BK_PLUS_QM),
        "regex_syntax.RE_TIGHT_VBAR" => i(RE_TIGHT_VBAR),
        "regex_syntax.RE_NEWLINE_OR" => i(RE_NEWLINE_OR),
        "regex_syntax.RE_CONTEXT_INDEP_OPS" => i(RE_CONTEXT_INDEP_OPS),
        "regex_syntax.RE_SYNTAX_AWK" => i(RE_NO_BK_PARENS | RE_NO_BK_VBAR | RE_CONTEXT_INDEP_OPS),
        "regex_syntax.RE_SYNTAX_EGREP" => {
            i(RE_NO_BK_PARENS | RE_NO_BK_VBAR | RE_CONTEXT_INDEP_OPS | RE_NEWLINE_OR)
        }
        "regex_syntax.RE_SYNTAX_GREP" => i(RE_BK_PLUS_QM | RE_NEWLINE_OR),
        "regex_syntax.RE_SYNTAX_EMACS" => i(0),
        _ => None,
    }
}
