//! The first wave of 1.0.1's C modules (0.15.0): `strop`
//! (`Modules/stropmodule.c`), `marshal` (`Python/marshal.c`), `md5`
//! (`Modules/md5module.c` with RSA's `md5c.c`) and `rotor`
//! (`Modules/rotormodule.c`), written in Rust.

use std::cell::RefCell;
use std::rc::Rc;

use crate::files;
use crate::long::Long;
use crate::native::{Native, NativeObj};
use crate::value::{self as pv, Value};
use crate::{ErrorKind, PyErr, PyResult};

/// [1.0.1] what a C function that returns NULL with no error raises.
fn system_error(line: u32) -> PyErr {
    PyErr {
        name: Rc::from("SystemError"),
        value: crate::ErrValue::Message("error return without exception set".to_string()),
        line,
        trace: Vec::new(),
    }
}

fn type_error(message: &str, line: u32) -> PyErr {
    PyErr::new(ErrorKind::TypeError, message, line)
}

/// A string argument (`s#`): its bytes.
fn bytes_arg(v: Option<&Value>, format: &str, line: u32) -> PyResult<Vec<u8>> {
    match v {
        Some(Value::Str(s)) => Ok(files::to_bytes(s)),
        _ => Err(pv::bad_format(format, line)),
    }
}

/// The module's constants.
pub fn attr(name: &str) -> Option<Value> {
    // [1.0.1] initstrop: the characters 1-255 that the C library's
    // isspace, islower and isupper accept, in the C locale.
    Some(match name {
        "strop.whitespace" => Value::str("\t\n\u{b}\u{c}\r "),
        "strop.lowercase" => Value::str("abcdefghijklmnopqrstuvwxyz"),
        "strop.uppercase" => Value::str("ABCDEFGHIJKLMNOPQRSTUVWXYZ"),
        _ => return None,
    })
}

/// Calls `strop.f`, `marshal.f` or `md5.f`.
pub fn call(name: &str, args: &[Value], line: u32) -> PyResult<Value> {
    if let Some(f) = name.strip_prefix("strop.") {
        // `string`'s functions are strop's (string.py imports them).
        return crate::modules::call(&format!("string.{f}"), args, line);
    }
    match name {
        "marshal.dumps" => {
            let [x] = args else {
                return Err(pv::bad_format("O", line));
            };
            let mut out = Vec::new();
            dump(x, &mut out);
            Ok(files::from_bytes(&out))
        }
        "marshal.loads" => {
            if args.len() != 1 {
                return Err(pv::bad_format("s#", line));
            }
            let data = bytes_arg(args.first(), "s#", line)?;
            let mut pos = 0;
            let mut next = |n: usize| {
                let end = (pos + n).min(data.len());
                let got = data[pos..end].to_vec();
                pos = end;
                got
            };
            load(&mut next, line)?.ok_or_else(|| system_error(line))
        }
        "marshal.dump" => {
            let [x, f] = args else {
                return Err(pv::bad_format("(OO)", line));
            };
            let Value::File(file) = f else {
                return Err(type_error("marshal.dump() 2nd arg must be file", line));
            };
            let mut out = Vec::new();
            dump(x, &mut out);
            files::call_method(file, "write", &[files::from_bytes(&out)], line)?;
            Ok(Value::None)
        }
        "marshal.load" => {
            let [f] = args else {
                return Err(pv::bad_format("O", line));
            };
            let Value::File(file) = f else {
                return Err(type_error("marshal.load() arg must be file", line));
            };
            let mut err = None;
            let mut next = |n: usize| -> Vec<u8> {
                if err.is_some() || n == 0 {
                    return Vec::new();
                }
                match files::call_method(file, "read", &[Value::Int(n as i64)], line) {
                    Ok(Value::Str(s)) => files::to_bytes(&s),
                    Ok(_) => Vec::new(),
                    Err(e) => {
                        err = Some(e);
                        Vec::new()
                    }
                }
            };
            let r = load(&mut next, line);
            if let Some(e) = err {
                return Err(e);
            }
            r?.ok_or_else(|| system_error(line))
        }
        "md5.md5" => {
            // [1.0.1] MD5_md5: no argument, or a string to start with.
            let md5 = Md5::new();
            match args {
                [] => {}
                [Value::Str(s)] => md5.update(&files::to_bytes(s)),
                _ => return Err(pv::bad_format("s#", line)),
            }
            Ok(Value::Native(Rc::new(Md5Obj(RefCell::new(md5)))))
        }
        "rotor.newrotor" => {
            // [1.0.1] rotor_rotor: a key, and 6 rotors unless given.
            let (key, n) = match args {
                [Value::Str(k)] => (k, 6),
                [Value::Str(k), Value::Int(n)] => (k, *n),
                [_] => return Err(pv::bad_format("(s#i)", line)),
                _ => return Err(pv::bad_format("(s#i)", line)),
            };
            Ok(Value::Native(Rc::new(RotorObj(RefCell::new(Rotor::new(n.max(0) as usize, &files::to_bytes(key)))))))
        }
        _ => Err(PyErr::new(ErrorKind::AttributeError, name, line)),
    }
}

// ----- rotor -----------------------------------------------------------------

/// A rotor machine (`rotorobject`), byte for byte as 1.0.1's.
#[derive(Clone)]
struct Rotor {
    seed: [i32; 3],
    key: [i16; 5],
    isinited: bool,
    size: i32,
    rotors: usize,
    e_rotor: Vec<u8>,
    d_rotor: Vec<u8>,
    positions: Vec<u8>,
    advances: Vec<u8>,
}

impl Rotor {
    fn new(rotors: usize, key: &[u8]) -> Rotor {
        let mut r = Rotor {
            seed: [0; 3],
            key: [0; 5],
            isinited: false,
            size: 256,
            rotors,
            e_rotor: vec![0; rotors * 256],
            d_rotor: vec![0; rotors * 256],
            positions: vec![0; rotors],
            advances: vec![0; rotors],
        };
        r.set_key(key);
        r
    }

    fn set_seed(&mut self) {
        self.seed = [self.key[0] as i32, self.key[1] as i32, self.key[2] as i32];
        self.isinited = false;
    }

    /// [1.0.1] set_key: the portable variant; the key ends at a NUL byte
    /// (strlen), and its bytes are C's signed chars.
    fn set_key(&mut self, key: &[u8]) {
        let (mut k1, mut k2, mut k3, mut k4, mut k5): (u64, u64, u64, u64, u64) = (995, 576, 767, 671, 463);
        for &b in key.iter().take_while(|&&b| b != 0) {
            let c = b as i8 as i64 as u64;
            let rot = |k: u64| (k << 3) | (k >> 13);
            k1 = rot(k1).wrapping_add(c) & 65535;
            k2 = (rot(k2) ^ c) & 65535;
            k3 = rot(k3).wrapping_sub(c) & 65535;
            k4 = c.wrapping_sub(rot(k4)) & 65535;
            k5 = (rot(k5) ^ !c) & 65535;
        }
        self.key = [k1 as i16, (k2 | 1) as i16, k3 as i16, k4 as i16, k5 as i16];
        self.set_seed();
    }

    /// [1.0.1] r_random: Wichmann-Hill in C floats.
    fn random(&mut self) -> f32 {
        let [mut x, mut y, mut z] = self.seed;
        x = 171 * (x % 177) - 2 * (x / 177);
        y = 172 * (y % 176) - 35 * (y / 176);
        z = 170 * (z % 178) - 63 * (z / 178);
        if x < 0 {
            x += 30269;
        }
        if y < 0 {
            y += 30307;
        }
        if z < 0 {
            z += 30323;
        }
        self.seed = [x, y, z];
        let term: f32 = (x as f32 / 30269.0f32) + (y as f32 / 30307.0f32) + (z as f32 / 30323.0f32);
        let mut val = term - (term as f64).floor() as f32;
        if val >= 1.0 {
            val = 0.0;
        }
        val
    }

    fn rand(&mut self, s: i16) -> i16 {
        ((self.random() * s as f32) as i16) % s
    }

    fn init(&mut self) {
        self.set_seed();
        let size = self.size as usize;
        for i in 0..self.rotors {
            self.positions[i] = 1;
            self.advances[i] = 1;
            for j in 0..size {
                self.e_rotor[i * size + j] = j as u8;
                self.d_rotor[i * size + j] = j as u8;
            }
        }
        for i in 0..self.rotors {
            self.positions[i] = self.rand(self.size as i16) as u8;
            self.advances[i] = (1 + 2 * self.rand((self.size / 2) as i16)) as u8;
            // [1.0.1] RTR_permute_rotor.
            let base = i * size;
            for j in 0..size {
                self.e_rotor[base + j] = j as u8;
            }
            let mut n = self.size as i16;
            while 2 <= n {
                let q = self.rand(n) as usize;
                n -= 1;
                self.e_rotor.swap(base + q, base + n as usize);
                let j = self.e_rotor[base + n as usize];
                self.d_rotor[base + j as usize] = n as u8;
            }
            let e0 = self.e_rotor[base] as usize;
            self.d_rotor[base + e0] = 0;
        }
        self.isinited = true;
    }

    fn advance(&mut self) {
        for i in 0..self.rotors {
            let temp = self.positions[i] as i32 + self.advances[i] as i32;
            self.positions[i] = (temp % self.size) as u8;
            if temp >= self.size && i < self.rotors - 1 {
                self.positions[i + 1] = self.positions[i + 1].wrapping_add(1);
            }
        }
    }

    fn e_char(&mut self, p: u8) -> u8 {
        let size = self.size as usize;
        let mut tp = p;
        for i in 0..self.rotors {
            tp = self.e_rotor[i * size + ((self.positions[i] ^ tp) as usize % size)];
        }
        self.advance();
        tp
    }

    fn d_char(&mut self, c: u8) -> u8 {
        let size = self.size as usize;
        let mut tc = c;
        for i in (0..self.rotors).rev() {
            tc = ((self.positions[i] ^ self.d_rotor[i * size + tc as usize]) as usize % size) as u8;
        }
        self.advance();
        tc
    }

    fn region(&mut self, data: &[u8], encrypt: bool, doinit: bool) -> Vec<u8> {
        if doinit || !self.isinited {
            self.init();
        }
        data.iter()
            .map(|&b| if encrypt { self.e_char(b) } else { self.d_char(b) })
            .collect()
    }
}

struct RotorObj(RefCell<Rotor>);

impl NativeObj for RotorObj {
    fn type_name(&self) -> &'static str {
        "rotor"
    }
    fn methods(&self) -> &'static [&'static str] {
        &["encrypt", "encryptmore", "decrypt", "decryptmore", "setkey"]
    }
    fn call_method(&self, _me: &Native, name: &str, args: &[Value], line: u32) -> PyResult<Value> {
        if name == "setkey" {
            // [1.0.1] rotor_setkey ignores an argument that is not a string.
            if let [Value::Str(k)] = args {
                self.0.borrow_mut().set_key(&files::to_bytes(k));
            }
            return Ok(Value::None);
        }
        if args.len() != 1 {
            return Err(pv::bad_format("s#", line));
        }
        let data = bytes_arg(args.first(), "s#", line)?;
        let (encrypt, doinit) = match name {
            "encrypt" => (true, true),
            "encryptmore" => (true, false),
            "decrypt" => (false, true),
            _ => (false, false),
        };
        Ok(files::from_bytes(&self.0.borrow_mut().region(&data, encrypt, doinit)))
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

// ----- marshal -------------------------------------------------------------

/// [1.0.1] w_long: the low 32 bits, least significant byte first.
fn w_long(x: i64, out: &mut Vec<u8>) {
    out.extend_from_slice(&(x as u32).to_le_bytes());
}

/// [1.0.1] w_object.
fn dump(v: &Value, out: &mut Vec<u8>) {
    match v {
        Value::None => out.push(b'N'),
        // [profile] 1.0.1 writes a C long in 4 bytes; an int outside 32
        // bits is written as a long ('l') so that it keeps its value.
        Value::Int(i) if i32::try_from(*i).is_ok() => {
            out.push(b'i');
            w_long(*i, out);
        }
        Value::Int(i) => dump_long(&Long::from_i64(*i), out),
        Value::Long(l) => dump_long(l, out),
        Value::Float(x) => {
            let s = crate::fmt::float_repr(*x);
            out.push(b'f');
            out.push(s.len() as u8);
            out.extend_from_slice(s.as_bytes());
        }
        Value::Str(s) => {
            let b = files::to_bytes(s);
            out.push(b's');
            w_long(b.len() as i64, out);
            out.extend_from_slice(&b);
        }
        Value::Tuple(t) => {
            out.push(b'(');
            w_long(t.len() as i64, out);
            for x in t.iter() {
                dump(x, out);
            }
        }
        Value::List(l) => {
            let items = l.to_vec();
            out.push(b'[');
            w_long(items.len() as i64, out);
            for x in &items {
                dump(x, out);
            }
        }
        Value::Dict(d) => {
            out.push(b'{');
            for (k, x) in d.items_vec() {
                dump(&k, out);
                dump(&x, out);
            }
            out.push(b'0');
        }
        // [1.0.1] anything else, code objects included (they have no byte
        // code here): TYPE_UNKNOWN.
        _ => out.push(b'?'),
    }
}

fn dump_long(l: &Long, out: &mut Vec<u8>) {
    let digits = l.digits15();
    let n = digits.len() as i64;
    out.push(b'l');
    w_long(if l.is_negative() { -n } else { n }, out);
    for d in digits {
        out.extend_from_slice(&d.to_le_bytes());
    }
}

fn eof(line: u32) -> PyErr {
    PyErr::new(ErrorKind::EOFError, "EOF read where object expected", line)
}

/// [1.0.1] r_object; `None` for TYPE_NULL, which ends a dictionary.
fn load(next: &mut dyn FnMut(usize) -> Vec<u8>, line: u32) -> PyResult<Option<Value>> {
    // [1.0.1] r_long reads 4 bytes; past the end each missing byte is EOF
    // (-1), as getc gives. Sign-extended as on a 32-bit machine.
    fn r_long(next: &mut dyn FnMut(usize) -> Vec<u8>) -> i64 {
        let b = next(4);
        let byte = |i: usize| b.get(i).map_or(-1i64, |&x| x as i64);
        let x = byte(0) | (byte(1) << 8) | (byte(2) << 16) | (byte(3) << 24);
        x as i32 as i64
    }
    let Some(&kind) = next(1).first() else {
        return Err(eof(line));
    };
    Ok(Some(match kind {
        b'0' => return Ok(None),
        b'N' => Value::None,
        b'i' => Value::Int(r_long(next)),
        b'l' => {
            let n = r_long(next);
            let size = n.unsigned_abs() as usize;
            let raw = next(size * 2);
            let digits: Vec<u16> = (0..size)
                .map(|i| {
                    let lo = raw.get(2 * i).copied().unwrap_or(0xff) as u16;
                    let hi = raw.get(2 * i + 1).copied().unwrap_or(0xff) as u16;
                    (lo | (hi << 8)) & 0x7fff
                })
                .collect();
            Value::Long(Rc::new(Long::from_digits15(n < 0, &digits)))
        }
        b'f' => {
            let n = next(1).first().copied().map_or(0, |b| b as usize);
            let buf = next(n);
            if buf.len() != n {
                return Err(eof(line));
            }
            let text: String = buf.iter().map(|&b| b as char).collect();
            match text.parse::<f64>() {
                Ok(x) if x.is_finite() || text.contains("inf") || text.contains("nan") => Value::Float(x),
                Ok(_) => return Err(PyErr::new(ErrorKind::ValueError, "float constant too large", line)),
                Err(_) => return Err(PyErr::new(ErrorKind::ValueError, "bad float syntax", line)),
            }
        }
        b's' => {
            let n = r_long(next).max(0) as usize;
            let b = next(n);
            if b.len() != n {
                return Err(eof(line));
            }
            files::from_bytes(&b)
        }
        b'(' | b'[' => {
            let n = r_long(next).max(0);
            let mut items = Vec::new();
            for _ in 0..n {
                items.push(load(next, line)?.unwrap_or(Value::None));
            }
            if kind == b'(' {
                Value::tuple(items)
            } else {
                Value::list(items)
            }
        }
        b'{' => {
            let d = pv::Dict::new();
            while let Some(k) = load(next, line)? {
                let x = load(next, line)?.unwrap_or(Value::None);
                d.set(k, x, line)?;
            }
            Value::Dict(d)
        }
        _ => return Err(type_error("read unknown object", line)),
    }))
}

// ----- md5 -----------------------------------------------------------------

/// An `md5` object: RFC 1321's MD5 state, as `MD5_CTX`.
struct Md5Obj(RefCell<Md5>);

impl NativeObj for Md5Obj {
    fn type_name(&self) -> &'static str {
        "md5"
    }
    fn methods(&self) -> &'static [&'static str] {
        &["update", "digest", "copy"]
    }
    fn call_method(&self, _me: &Native, name: &str, args: &[Value], line: u32) -> PyResult<Value> {
        match name {
            "update" => {
                if args.len() != 1 {
                    return Err(pv::bad_format("s#", line));
                }
                let b = bytes_arg(args.first(), "s#", line)?;
                self.0.borrow().update(&b);
                Ok(Value::None)
            }
            "digest" | "copy" if !args.is_empty() => Err(type_error("no arguments needed", line)),
            "digest" => Ok(files::from_bytes(&self.0.borrow().digest())),
            _ => Ok(Value::Native(Rc::new(Md5Obj(RefCell::new(self.0.borrow().clone()))))),
        }
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// MD5 (RFC 1321), the algorithm of 1.0.1's bundled `md5c.c`.
#[derive(Clone)]
pub struct Md5 {
    state: std::cell::Cell<[u32; 4]>,
    buffer: RefCell<Vec<u8>>,
    length: std::cell::Cell<u64>,
}

const S: [u32; 64] = [
    7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9,
    14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10, 15,
    21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
];

impl Md5 {
    pub fn new() -> Md5 {
        Md5 {
            state: std::cell::Cell::new([0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476]),
            buffer: RefCell::new(Vec::new()),
            length: std::cell::Cell::new(0),
        }
    }

    pub fn update(&self, data: &[u8]) {
        self.length.set(self.length.get().wrapping_add(data.len() as u64));
        let mut buf = self.buffer.borrow_mut();
        buf.extend_from_slice(data);
        let full = buf.len() / 64 * 64;
        let mut state = self.state.get();
        for block in buf[..full].chunks(64) {
            transform(&mut state, block);
        }
        self.state.set(state);
        buf.drain(..full);
    }

    pub fn digest(&self) -> [u8; 16] {
        let copy = self.clone();
        let bits = self.length.get().wrapping_mul(8);
        let pad = (if self.buffer.borrow().len() < 56 { 56 } else { 120 }) - self.buffer.borrow().len();
        let mut tail = vec![0u8; pad];
        tail[0] = 0x80;
        tail.extend_from_slice(&bits.to_le_bytes());
        copy.update(&tail);
        let mut out = [0u8; 16];
        for (i, w) in copy.state.get().iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
        }
        out
    }
}

impl Default for Md5 {
    fn default() -> Self {
        Md5::new()
    }
}

#[allow(clippy::needless_range_loop)] // RFC 1321 indexes its tables by round
fn transform(state: &mut [u32; 4], block: &[u8]) {
    let m: Vec<u32> = block
        .chunks(4)
        .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect();
    let [mut a, mut b, mut c, mut d] = *state;
    for i in 0..64 {
        let (f, g) = match i / 16 {
            0 => ((b & c) | (!b & d), i),
            1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
            2 => (b ^ c ^ d, (3 * i + 5) % 16),
            _ => (c ^ (b | !d), (7 * i) % 16),
        };
        let k = ((i as f64 + 1.0).sin().abs() * 4294967296.0) as u32;
        let t = d;
        d = c;
        c = b;
        b = b.wrapping_add(
            a.wrapping_add(f).wrapping_add(k).wrapping_add(m[g]).rotate_left(S[i]),
        );
        a = t;
    }
    state[0] = state[0].wrapping_add(a);
    state[1] = state[1].wrapping_add(b);
    state[2] = state[2].wrapping_add(c);
    state[3] = state[3].wrapping_add(d);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(d: [u8; 16]) -> String {
        d.iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn md5_matches_rfc_1321() {
        let m = Md5::new();
        assert_eq!(hex(m.digest()), "d41d8cd98f00b204e9800998ecf8427e");
        m.update(b"abc");
        assert_eq!(hex(m.digest()), "900150983cd24fb0d6963f7d28e17f72");
        let m = Md5::new();
        m.update(&b"1234567890".repeat(8));
        assert_eq!(hex(m.digest()), "57edf4a22be3c955ac49da2e2107b67a");
    }

    #[test]
    fn longs_round_trip_in_15_bit_digits() {
        let l = Long::parse("-123456789012345678901234567890", 10).unwrap();
        let mut out = Vec::new();
        dump_long(&l, &mut out);
        let mut pos = 0;
        let mut next = |n: usize| {
            let end = (pos + n).min(out.len());
            let got = out[pos..end].to_vec();
            pos = end;
            got
        };
        let v = load(&mut next, 1).unwrap().unwrap();
        assert!(matches!(v, Value::Long(x) if *x == l));
    }
}
