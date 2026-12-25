//! Binary data (0.8.0): Python 1.0.1's `struct` (`Modules/structmodule.c`)
//! and `array` (`Modules/arraymodule.c`).
//!
//! Both use the machine's own sizes, alignment and byte order, as the C
//! code does: on a 64-bit Unix machine `h` is 2 bytes, `i` 4, `l` 8, `f` 4
//! and `d` 8. An array keeps its items as those bytes, so `tostring`,
//! `fromstring`, `byteswap`, `tofile` and `fromfile` see what 1.0.1 sees.

use std::cell::RefCell;
use std::rc::Rc;

use crate::files::{self, from_bytes, to_bytes};
use crate::value::{self, Value};
use crate::{ErrorKind, PyErr, PyResult, Repr};

fn struct_error(m: &str, line: u32) -> PyErr {
    value::raise(&Value::str("struct.error"), Some(Value::str(m)), line)
}

fn size_of(c: u8) -> Option<usize> {
    Some(match c {
        b'x' | b'b' | b'c' => 1,
        b'h' => std::mem::size_of::<std::ffi::c_short>(),
        b'i' => std::mem::size_of::<std::ffi::c_int>(),
        b'l' => std::mem::size_of::<std::ffi::c_long>(),
        b'f' => 4,
        b'd' => 8,
        _ => return None,
    })
}

/// `align` in structmodule.c: sizes round up to the item's alignment.
fn align(size: usize, c: u8) -> usize {
    let a = match c {
        b'h' | b'i' | b'l' | b'f' | b'd' => size_of(c).unwrap_or(1),
        _ => return size,
    };
    size.div_ceil(a) * a
}

/// The format as (count, code) pairs; a count with no code after it ends
/// the format, as in the C code.
fn parse(fmt: &str) -> Vec<(usize, u8)> {
    let b = fmt.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let mut c = b[i];
        i += 1;
        let num = if c.is_ascii_digit() {
            let mut n = (c - b'0') as usize;
            loop {
                if i >= b.len() {
                    return out;
                }
                c = b[i];
                i += 1;
                if !c.is_ascii_digit() {
                    break;
                }
                n = n.saturating_mul(10).saturating_add((c - b'0') as usize);
            }
            n
        } else {
            1
        };
        out.push((num, c));
    }
    out
}

fn calcsize(fmt: &str, line: u32) -> PyResult<usize> {
    let mut size = 0usize;
    for (num, c) in parse(fmt) {
        size = align(size, c);
        let Some(item) = size_of(c) else {
            return Err(struct_error("bad char in fmt", line));
        };
        let x = num
            .checked_mul(item)
            .ok_or_else(|| struct_error("total struct size too long", line))?;
        size = size
            .checked_add(x)
            .filter(|s| *s <= i32::MAX as usize)
            .ok_or_else(|| struct_error("total struct size too long", line))?;
    }
    Ok(size)
}

fn put_int(out: &mut [u8], c: u8, v: i64) {
    match c {
        b'b' => out[0] = v as u8,
        b'h' => out.copy_from_slice(&(v as i16).to_ne_bytes()),
        b'i' => out.copy_from_slice(&(v as i32).to_ne_bytes()),
        _ => out.copy_from_slice(&(v as std::ffi::c_long).to_ne_bytes()),
    }
}

fn get_int(b: &[u8], c: u8) -> i64 {
    match c {
        b'b' => b[0] as i8 as i64,
        b'h' => i16::from_ne_bytes([b[0], b[1]]) as i64,
        b'i' => i32::from_ne_bytes(b[..4].try_into().expect("4 bytes")) as i64,
        _ => {
            const N: usize = std::mem::size_of::<std::ffi::c_long>();
            let mut a = [0u8; N];
            a.copy_from_slice(&b[..N]);
            // `c_long` is `i64` on 64-bit Unix and `i32` elsewhere.
            #[allow(clippy::unnecessary_cast)]
            let v = std::ffi::c_long::from_ne_bytes(a) as i64;
            v
        }
    }
}

fn struct_pack(args: &[Value], line: u32) -> PyResult<Value> {
    let Some(Value::Str(fmt)) = args.first() else {
        return Err(value::bad_argument(line));
    };
    let size = calcsize(fmt, line)?;
    let mut res = vec![0u8; size];
    let mut pos = 0usize;
    let mut i = 1usize;
    let mut next = |line: u32| -> PyResult<Value> {
        let v = args
            .get(i)
            .cloned()
            .ok_or_else(|| struct_error("insufficient arguments to pack", line))?;
        i += 1;
        Ok(v)
    };
    for (num, c) in parse(fmt) {
        pos = align(pos, c);
        for _ in 0..num {
            let n = size_of(c).expect("checked by calcsize");
            match c {
                b'x' => {}
                b'b' | b'h' | b'i' | b'l' => match next(line)? {
                    Value::Int(v) => put_int(&mut res[pos..pos + n], c, v),
                    _ => return Err(struct_error("bad argument type to pack", line)),
                },
                b'c' => match next(line)? {
                    Value::Str(s) if s.chars().count() == 1 => res[pos] = to_bytes(&s)[0],
                    _ => return Err(struct_error("bad argument type to pack", line)),
                },
                _ => match next(line)? {
                    Value::Float(f) => {
                        if c == b'f' {
                            res[pos..pos + 4].copy_from_slice(&(f as f32).to_ne_bytes());
                        } else {
                            res[pos..pos + 8].copy_from_slice(&f.to_ne_bytes());
                        }
                    }
                    _ => return Err(struct_error("bad argument type to pack", line)),
                },
            }
            pos += n;
        }
    }
    if i < args.len() {
        return Err(struct_error("too many arguments for pack fmt", line));
    }
    Ok(from_bytes(&res))
}

fn struct_unpack(fmt: &str, s: &str, line: u32) -> PyResult<Value> {
    let b = to_bytes(s);
    if calcsize(fmt, line)? != b.len() {
        return Err(struct_error("unpack str size does not match fmt", line));
    }
    let mut out = Vec::new();
    let mut pos = 0usize;
    for (num, c) in parse(fmt) {
        pos = align(pos, c);
        for _ in 0..num {
            let n = size_of(c).expect("checked by calcsize");
            let item = &b[pos..pos + n];
            match c {
                b'x' => {}
                b'c' => out.push(from_bytes(item)),
                b'f' => out.push(Value::Float(
                    f32::from_ne_bytes(item.try_into().expect("4 bytes")) as f64,
                )),
                b'd' => out.push(Value::Float(f64::from_ne_bytes(
                    item.try_into().expect("8 bytes"),
                ))),
                _ => out.push(Value::Int(get_int(item, c))),
            }
            pos += n;
        }
    }
    Ok(Value::tuple(out))
}

// ---------------------------------------------------------------------------
// array

pub struct ArrayObj {
    pub typecode: u8,
    pub data: RefCell<Vec<u8>>,
}

impl ArrayObj {
    fn itemsize(&self) -> usize {
        size_of(self.typecode).expect("a valid type code")
    }

    pub fn len(&self) -> usize {
        self.data.borrow().len() / self.itemsize()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn get(&self, i: usize) -> Value {
        let n = self.itemsize();
        let d = self.data.borrow();
        let b = &d[i * n..(i + 1) * n];
        match self.typecode {
            b'c' => from_bytes(b),
            b'f' => Value::Float(f32::from_ne_bytes(b.try_into().expect("4 bytes")) as f64),
            b'd' => Value::Float(f64::from_ne_bytes(b.try_into().expect("8 bytes"))),
            c => Value::Int(get_int(b, c)),
        }
    }

    /// The bytes of one item (`*_setitem`), or the TypeError 1.0.1 gives.
    fn encode(&self, v: &Value, line: u32) -> PyResult<Vec<u8>> {
        let c = self.typecode;
        let mut out = vec![0u8; self.itemsize()];
        let err = |m: &str| PyErr::new(ErrorKind::TypeError, m, line);
        match c {
            b'c' => match v {
                Value::Str(s) if s.chars().count() == 1 => out[0] = to_bytes(s)[0],
                _ => return Err(err("array item must be char")),
            },
            b'f' | b'd' => {
                let f = match v {
                    Value::Float(f) => *f,
                    Value::Int(i) => *i as f64,
                    _ => return Err(err("array item must be float")),
                };
                if c == b'f' {
                    out.copy_from_slice(&(f as f32).to_ne_bytes());
                } else {
                    out.copy_from_slice(&f.to_ne_bytes());
                }
            }
            _ => match v {
                Value::Int(i) => put_int(&mut out, c, *i),
                _ => return Err(err("array item must be integer")),
            },
        }
        Ok(out)
    }

    pub fn tolist(&self) -> Vec<Value> {
        (0..self.len()).map(|i| self.get(i)).collect()
    }

    fn insert(&self, where_: i64, v: &Value, line: u32) -> PyResult<()> {
        let bytes = self.encode(v, line)?;
        let n = self.len() as i64;
        let w = where_.clamp(0, n) as usize * self.itemsize();
        self.data.borrow_mut().splice(w..w, bytes);
        Ok(())
    }
}

fn new_array(typecode: u8, data: Vec<u8>) -> Value {
    Value::Array(Rc::new(ArrayObj {
        typecode,
        data: RefCell::new(data),
    }))
}

/// `array.array(typecode[, initializer])`.
fn array_new(args: &[Value], line: u32) -> PyResult<Value> {
    let (c, init) = match args {
        [Value::Str(c)] if c.chars().count() == 1 => (c.clone(), None),
        [Value::Str(c), i] if c.chars().count() == 1 => {
            if !matches!(i, Value::List(_) | Value::Str(_)) {
                return Err(PyErr::new(
                    ErrorKind::TypeError,
                    "array initializer must be list or string",
                    line,
                ));
            }
            (c.clone(), Some(i.clone()))
        }
        _ => return Err(value::bad_argument(line)),
    };
    let code = to_bytes(&c)[0];
    if !b"cbhilfd".contains(&code) {
        return Err(PyErr::new(
            ErrorKind::ValueError,
            "bad typecode (must be c, b, h, l, f or d)",
            line,
        ));
    }
    let a = new_array(code, Vec::new());
    let Value::Array(arr) = &a else {
        unreachable!()
    };
    match init {
        Some(Value::List(l)) => {
            let mut data = Vec::new();
            for v in l.to_vec() {
                data.extend(arr.encode(&v, line)?);
            }
            *arr.data.borrow_mut() = data;
        }
        Some(Value::Str(s)) => {
            array_method(arr, "fromstring", &[Value::Str(s)], line)?;
        }
        _ => {}
    }
    Ok(a)
}

fn file_of(v: &Value, msg: &str, line: u32) -> PyResult<Rc<files::FileObj>> {
    match v {
        Value::File(f) if f.is_open() => Ok(f.clone()),
        _ => Err(PyErr::new(ErrorKind::TypeError, msg, line)),
    }
}

/// A method of an array.
pub fn array_method(a: &ArrayObj, name: &str, args: &[Value], line: u32) -> PyResult<Value> {
    let bad = || value::bad_argument(line);
    let one = || match args {
        [v] => Ok(v.clone()),
        [] => Err(bad()),
        many => Ok(Value::tuple(many.to_vec())),
    };
    match name {
        "append" => {
            let v = one()?;
            a.insert(a.len() as i64, &v, line)?;
            Ok(Value::None)
        }
        "insert" => match args {
            [Value::Int(i), v] => {
                a.insert(*i, v, line)?;
                Ok(Value::None)
            }
            _ => Err(bad()),
        },
        "byteswap" => {
            let n = a.itemsize();
            for chunk in a.data.borrow_mut().chunks_mut(n) {
                chunk.reverse();
            }
            Ok(Value::None)
        }
        "reverse" => {
            if !args.is_empty() {
                return Err(bad());
            }
            let n = a.itemsize();
            let mut d = a.data.borrow_mut();
            let items: Vec<Vec<u8>> = d.chunks(n).rev().map(|c| c.to_vec()).collect();
            *d = items.concat();
            Ok(Value::None)
        }
        "fromfile" | "read" => {
            let [f, Value::Int(n)] = args else {
                return Err(bad());
            };
            let f = file_of(f, "arg1 must be open file", line)?;
            if *n > 0 {
                let want = *n as usize * a.itemsize();
                let got = match files::call_method(&f, "read", &[Value::Int(want as i64)], line)? {
                    Value::Str(s) => to_bytes(&s),
                    _ => Vec::new(),
                };
                let whole = got.len() / a.itemsize() * a.itemsize();
                a.data.borrow_mut().extend_from_slice(&got[..whole]);
                if got.len() < want {
                    return Err(PyErr::new(
                        ErrorKind::EOFError,
                        "not enough items in file",
                        line,
                    ));
                }
            }
            Ok(Value::None)
        }
        "tofile" | "write" => {
            let f = file_of(&one()?, "arg must be open file", line)?;
            let s = from_bytes(&a.data.borrow());
            files::call_method(&f, "write", &[s], line)?;
            Ok(Value::None)
        }
        "fromlist" => {
            let Value::List(l) = one()? else {
                return Err(PyErr::new(ErrorKind::TypeError, "arg must be list", line));
            };
            let mut data = Vec::new();
            for v in l.to_vec() {
                data.extend(a.encode(&v, line)?);
            }
            a.data.borrow_mut().extend(data);
            Ok(Value::None)
        }
        "tolist" => Ok(Value::list(a.tolist())),
        "fromstring" => {
            let Value::Str(s) = one()? else {
                return Err(bad());
            };
            let b = to_bytes(&s);
            if b.len() % a.itemsize() != 0 {
                return Err(PyErr::new(
                    ErrorKind::ValueError,
                    "string length not a multiple of item size",
                    line,
                ));
            }
            a.data.borrow_mut().extend(b);
            Ok(Value::None)
        }
        "tostring" => Ok(from_bytes(&a.data.borrow())),
        _ => Err(PyErr::new(ErrorKind::AttributeError, name, line)),
    }
}

/// `a.typecode`.
/// `array_methods`, in its table's order (1.0.1 leaves count, index,
/// remove and sort commented out).
pub const ARRAY_METHODS: &[&str] = &[
    "append",
    "byteswap",
    "fromfile",
    "fromlist",
    "fromstring",
    "insert",
    "read",
    "reverse",
    "tofile",
    "tolist",
    "tostring",
    "write",
];

pub fn array_getattr(a: &ArrayObj, name: &str, line: u32) -> PyResult<Value> {
    match name {
        "typecode" => Ok(from_bytes(&[a.typecode])),
        "__members__" => Ok(Value::list(vec![Value::str("typecode")])),
        _ => Err(PyErr::new(ErrorKind::AttributeError, name, line)),
    }
}

/// `array('i', [1, 2])`, `array('c', 'text')` or `array('d')`.
pub fn array_repr(a: &ArrayObj) -> String {
    let tc = a.typecode as char;
    if a.is_empty() {
        return format!("array('{tc}')");
    }
    if a.typecode == b'c' {
        let s = from_bytes(&a.data.borrow());
        return format!("array('c', {})", s.repr());
    }
    let items: Vec<String> = a.tolist().iter().map(|v| v.repr()).collect();
    format!("array('{tc}', [{}])", items.join(", "))
}

/// `array_compare`: item by item, then by length.
pub fn array_compare(x: &ArrayObj, y: &ArrayObj) -> std::cmp::Ordering {
    let (a, b) = (x.tolist(), y.tolist());
    for (p, q) in a.iter().zip(b.iter()) {
        let c = value::compare(p, q);
        if c != std::cmp::Ordering::Equal {
            return c;
        }
    }
    a.len().cmp(&b.len())
}

fn index_of(a: &ArrayObj, i: i64) -> Option<usize> {
    let n = a.len() as i64;
    let i = if i < 0 { i + n } else { i };
    (0..n).contains(&i).then_some(i as usize)
}

/// `a[i]`.
pub fn array_item(a: &ArrayObj, i: i64, line: u32) -> PyResult<Value> {
    match index_of(a, i) {
        Some(i) => Ok(a.get(i)),
        None => Err(PyErr::new(
            ErrorKind::IndexError,
            "array index out of range",
            line,
        )),
    }
}

/// `a[i] = v`.
pub fn array_set(a: &ArrayObj, i: i64, v: &Value, line: u32) -> PyResult<()> {
    let Some(i) = index_of(a, i) else {
        return Err(PyErr::new(
            ErrorKind::IndexError,
            "array assignment index out of range",
            line,
        ));
    };
    let bytes = a.encode(v, line)?;
    let n = a.itemsize();
    a.data.borrow_mut()[i * n..(i + 1) * n].copy_from_slice(&bytes);
    Ok(())
}

/// Slice bounds as ceval.c and `array_slice` work them out.
fn bounds(a: &ArrayObj, lo: Option<i64>, hi: Option<i64>) -> (usize, usize) {
    let n = a.len() as i64;
    let fix = |x: i64| if x < 0 { x + n } else { x };
    let lo = fix(lo.unwrap_or(0)).clamp(0, n);
    let hi = fix(hi.unwrap_or(n)).clamp(0, n).max(lo);
    (lo as usize, hi as usize)
}

pub fn array_slice(a: &ArrayObj, lo: Option<i64>, hi: Option<i64>) -> Value {
    let (l, h) = bounds(a, lo, hi);
    let n = a.itemsize();
    new_array(a.typecode, a.data.borrow()[l * n..h * n].to_vec())
}

/// `a[i:j] = b` (another array of the same type) or `del a[i:j]`.
pub fn array_set_slice(
    a: &ArrayObj,
    lo: Option<i64>,
    hi: Option<i64>,
    v: Option<&Value>,
    line: u32,
) -> PyResult<()> {
    let bytes = match v {
        None => Vec::new(),
        Some(Value::Array(b)) if b.typecode == a.typecode => b.data.borrow().clone(),
        _ => return Err(value::bad_argument(line)),
    };
    let (l, h) = bounds(a, lo, hi);
    let n = a.itemsize();
    a.data.borrow_mut().splice(l * n..h * n, bytes);
    Ok(())
}

/// `del a[i]`.
pub fn array_del(a: &ArrayObj, i: i64, line: u32) -> PyResult<()> {
    let Some(i) = index_of(a, i) else {
        return Err(PyErr::new(
            ErrorKind::IndexError,
            "array assignment index out of range",
            line,
        ));
    };
    let n = a.itemsize();
    a.data.borrow_mut().drain(i * n..(i + 1) * n);
    Ok(())
}

/// `a + b`: arrays of the same type.
pub fn array_concat(a: &ArrayObj, b: &Value, line: u32) -> PyResult<Value> {
    match b {
        Value::Array(b) if b.typecode == a.typecode => {
            let mut d = a.data.borrow().clone();
            d.extend_from_slice(&b.data.borrow());
            Ok(new_array(a.typecode, d))
        }
        _ => Err(value::bad_argument(line)),
    }
}

/// `a * n`.
pub fn array_repeat(a: &ArrayObj, n: i64) -> Value {
    new_array(a.typecode, a.data.borrow().repeat(n.max(0) as usize))
}

/// A function of `struct` or `array`, by qualified name.
pub fn call(name: &str, args: &[Value], line: u32) -> PyResult<Value> {
    let text = |i: usize| match args.get(i) {
        Some(Value::Str(s)) => Ok(s.clone()),
        _ => Err(value::bad_argument(line)),
    };
    match name {
        "struct.calcsize" => Ok(Value::Int(calcsize(&text(0)?, line)? as i64)),
        "struct.pack" => struct_pack(args, line),
        "struct.unpack" => {
            if args.len() != 2 {
                return Err(value::bad_argument(line));
            }
            struct_unpack(&text(0)?, &text(1)?, line)
        }
        "array.array" => array_new(args, line),
        _ => Err(value::bad_argument(line)),
    }
}

/// `struct.error`.
pub fn attr(name: &str) -> Option<Value> {
    (name == "struct.error").then(|| Value::str("struct.error"))
}
