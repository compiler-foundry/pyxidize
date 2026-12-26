//! Dynamic values: what a program compiled in dynamic mode works with
//! (pyxidize 0.3.0, decision D27).
//!
//! A [`Value`] can hold any value of the supported part of Python 1.0.1.
//! Every operation checks the types at run time and raises the error that
//! Python 1.0.1 raises, with its message (`Python/ceval.c` and
//! `Objects/*.c` of the 1.0.1 sources).

use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::HashMap;
use std::rc::Rc;

use crate::long::Long;
use crate::{ErrorKind, List, PyErr, PyResult, Repr};

/// A Python 1.0.1 value.
#[derive(Clone)]
pub enum Value {
    None,
    Int(i64),
    /// A long integer (`10L`), of any size.
    Long(Rc<Long>),
    Float(f64),
    /// A byte string (decision D22: characters 0-255 stand for bytes).
    Str(Rc<str>),
    /// A shared, mutable list.
    List(List<Value>),
    Tuple(Rc<[Value]>),
    /// A shared, mutable dictionary that keeps insertion order (D19).
    Dict(Dict),
    /// A class object (0.5.0).
    Class(Rc<ClassObj>),
    /// An instance of a class.
    Instance(Rc<InstanceObj>),
    /// A function of the program used as a value (a method in a class's
    /// dictionary, or a function passed around).
    Func(FuncObj),
    /// A method bound to an instance (`obj.method`).
    Method(Rc<(Value, FuncObj)>),
    /// A built-in function used as a value (0.6.0): `len`, or a built-in
    /// module's function by its qualified name, `string.upper`.
    Builtin(Rc<str>),
    /// A built-in type's method bound to its object (0.9.0): `l.append`
    /// or `getattr(f, 'write')` without a call.
    BoundBuiltin(Rc<(Value, Rc<str>)>),
    /// A type object (0.10.0): what `type(x)` gives, named as 1.0.1's
    /// `tp_name`.
    Type(&'static str),
    /// A built-in module used as a value (0.10.0), by its name.
    Module(Rc<str>),
    /// A file object (0.7.0): `open()`, `sys.stdout`, `posix.popen()`.
    File(Rc<crate::files::FileObj>),
    /// A compiled regular expression (0.8.0): `regex.compile()`.
    Regex(Rc<crate::regex::RegexObj>),
    /// An array of numbers or characters (0.8.0): `array.array()`.
    Array(Rc<crate::binary::ArrayObj>),
    /// An `xrange()` object (0.11.0): numbers computed when asked.
    XRange(Rc<XRange>),
    /// A traceback object (0.12.0): `tb_lineno` and `tb_next`.
    Traceback(Rc<TbObj>),
    /// An access object (0.13.0), which `access` puts in a variable or a
    /// dictionary in place of the value it guards.
    Access(Rc<crate::access::AccessObj>),
    /// A function defined by code that `exec` ran (0.14.0): the
    /// interpreter runs it.
    IFunc(Rc<crate::interp::IFunc>),
    /// Such a function bound to an instance.
    IMethod(Rc<(Value, Rc<crate::interp::IFunc>)>),
    /// A code object from `compile()` (0.14.0).
    Code(Rc<crate::interp::CodeObj>),
    /// An object of one of 1.0.1's C modules (0.15.0, D56): `md5.new()`,
    /// `socket.socket()`, `rotor.newrotor()`.
    Native(crate::native::Native),
}

/// 1.0.1's range object (`Objects/rangeobject.c`): `len` numbers from
/// `start` by `step`, repeated `reps` times.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct XRange {
    pub start: i64,
    pub len: i64,
    pub step: i64,
    pub reps: i64,
}

impl XRange {
    fn total(&self) -> i64 {
        self.len * self.reps
    }

    fn item(&self, i: i64) -> i64 {
        self.start + (i % self.len) * self.step
    }

    /// `print`'s form (`range_print`): the numbers as a tuple.
    pub fn print_text(&self) -> String {
        let mut out = String::from("(");
        for i in 0..self.total() {
            if i > 0 {
                out.push_str(", ");
            }
            out.push_str(&self.item(i).to_string());
        }
        if self.total() == 1 {
            out.push(',');
        }
        out.push(')');
        out
    }
}

/// `xrange()` (`builtin_xrange`).
pub fn xrange(args: &[Value], line: u32) -> PyResult<Value> {
    let ints: Option<Vec<i64>> = args.iter().map(|v| match v {
        Value::Int(i) => Some(*i),
        _ => None,
    }).collect();
    let Some(ints) = ints.filter(|v| (1..=3).contains(&v.len())) else {
        return Err(type_error("xrange() requires 1-3 int arguments", line));
    };
    let (start, stop, step) = match ints.as_slice() {
        [stop] => (0, *stop, 1),
        [start, stop] => (*start, *stop, 1),
        [start, stop, step] => (*start, *stop, *step),
        _ => unreachable!("checked length"),
    };
    if step == 0 {
        return Err(PyErr::new(ErrorKind::ValueError, "zero step for xrange()", line));
    }
    let len = if step > 0 {
        if start < stop { (stop - start + step - 1) / step } else { 0 }
    } else if start > stop {
        (start - stop - step - 1) / -step
    } else {
        0
    };
    Ok(Value::XRange(Rc::new(XRange { start, len, step, reps: 1 })))
}

impl std::fmt::Debug for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.repr())
    }
}

/// A function of the generated program, by its index; generated code
/// dispatches calls on the index.
#[derive(Clone)]
pub struct FuncObj {
    pub id: usize,
    pub name: Rc<str>,
    /// The class it was found in, for a method taken from a class in a
    /// program with `access` (0.13.0): the method runs with that class as
    /// its owner (`instancemethod`'s `im_class`).
    pub class: Option<Rc<ClassObj>>,
}

impl FuncObj {
    pub fn new(id: usize, name: &str) -> FuncObj {
        FuncObj {
            id,
            name: Rc::from(name),
            class: None,
        }
    }
}

/// Attributes in definition order.
/// A class's or an instance's attributes: a real dictionary, so that
/// `__dict__` hands out the same object (`cl_dict`, `in_dict`).
type Attrs = Dict;

fn attr_get(attrs: &Attrs, name: &str) -> Option<Value> {
    attrs.get_str(name)
}

fn attr_set(attrs: &Attrs, name: &str, value: Value) {
    attrs.set_str(name, value);
}

/// Names that `class_setattr` and `instance_setattr` refuse: any
/// `__name__`-shaped name.
fn is_special(name: &str) -> bool {
    name.starts_with("__") && name.ends_with("__")
}

/// A class (`Objects/classobject.c`): a name, base classes and a
/// dictionary of attributes, methods included.
pub struct ClassObj {
    pub name: Rc<str>,
    pub bases: Vec<Rc<ClassObj>>,
    attrs: Attrs,
}

/// An instance: its class and its own attributes.
pub struct InstanceObj {
    pub class: Rc<ClassObj>,
    attrs: Attrs,
}

impl ClassObj {
    /// `class_lookup`: the class's own dictionary, then each base class in
    /// order, depth first.
    pub fn lookup(&self, name: &str) -> Option<Value> {
        attr_get(&self.attrs, name).or_else(|| self.bases.iter().find_map(|b| b.lookup(name)))
    }

    /// The class's own dictionary.
    pub fn attrs(&self) -> &Dict {
        &self.attrs
    }
}

/// `class_lookup` that also gives the class the name was found in.
pub fn lookup_in(class: &Rc<ClassObj>, name: &str) -> Option<(Value, Rc<ClassObj>)> {
    if let Some(v) = attr_get(&class.attrs, name) {
        return Some((v, class.clone()));
    }
    class.bases.iter().find_map(|b| lookup_in(b, name))
}

/// A function found in `class`, which becomes its owner when it runs
/// (programs with `access`).
fn with_class(f: FuncObj, class: &Rc<ClassObj>) -> FuncObj {
    if crate::access::enabled() {
        FuncObj {
            class: Some(class.clone()),
            ..f
        }
    } else {
        f
    }
}

/// [1.0.1] classobject.c addaccess: an instance gets a copy of each
/// value-less access object of its class and the class's bases (bases
/// first); a name copied twice is `ConflictError`.
fn add_access(class: &ClassObj, inst: &Dict, line: u32) -> PyResult<()> {
    for b in &class.bases {
        add_access(b, inst, line)?;
    }
    for (k, v) in class.attrs.items_vec() {
        let Value::Access(a) = &v else { continue };
        if a.value.borrow().is_some() {
            continue;
        }
        let Value::Str(name) = &k else { continue };
        if let Some(Value::Access(_)) = inst.get_str(name) {
            return Err(crate::access::conflict_error(name, line));
        }
        inst.set_str(name, crate::access::clone_access(a));
    }
    Ok(())
}

fn type_error(message: &str, line: u32) -> PyErr {
    PyErr::new(ErrorKind::TypeError, message, line)
}

pub fn bad_argument(line: u32) -> PyErr {
    type_error("illegal argument type for built-in operation", line)
}

fn coercion_failed(line: u32) -> PyErr {
    type_error("number coercion failed", line)
}

impl Value {
    pub fn str(s: &str) -> Value {
        Value::Str(Rc::from(s))
    }

    pub fn tuple(items: Vec<Value>) -> Value {
        Value::Tuple(Rc::from(items))
    }

    pub fn list(items: Vec<Value>) -> Value {
        Value::List(List::from_vec(items))
    }

    pub fn builtin(name: &str) -> Value {
        Value::Builtin(Rc::from(name))
    }

    /// The type's name as 1.0.1 spells it (`tp_name`); different types
    /// compare by these names.
    pub fn type_name(&self) -> &'static str {
        match self {
            Value::None => "None",
            Value::Int(_) => "int",
            Value::Long(_) => "long int",
            Value::Float(_) => "float",
            Value::Str(_) => "string",
            Value::List(_) => "list",
            Value::Tuple(_) => "tuple",
            Value::Dict(_) => "dictionary",
            Value::Class(_) => "class",
            Value::Instance(_) => "instance",
            Value::Func(_) => "function",
            Value::Method(_) => "instance method",
            Value::Builtin(_) | Value::BoundBuiltin(_) => "builtin_function_or_method",
            Value::Type(_) => "type",
            Value::Module(_) => "module",
            Value::File(_) => "file",
            Value::Regex(_) => "regex",
            Value::Native(n) => n.type_name(),
            Value::Array(_) => "array",
            Value::XRange(_) => "xrange",
            Value::Traceback(_) => "traceback",
            Value::Access(_) => "access",
            Value::IFunc(_) => "function",
            Value::IMethod(_) => "instance method",
            Value::Code(_) => "code",
        }
    }

    /// A number, or an instance (which has number methods in 1.0.1).
    pub fn is_number_like(&self) -> bool {
        self.is_number() || matches!(self, Value::Instance(_))
    }

    /// A string, list, tuple or array.
    pub fn is_sequence_like(&self) -> bool {
        self.is_sequence()
    }

    /// The object's address, as `repr` shows it for objects that have one.
    pub fn address(&self) -> usize {
        match self {
            Value::List(l) => Rc::as_ptr(&l.0) as *const u8 as usize,
            Value::Dict(d) => Rc::as_ptr(&d.0) as *const u8 as usize,
            Value::Str(s) => s.as_ptr() as usize,
            Value::Tuple(t) => t.as_ptr() as usize,
            Value::Instance(i) => Rc::as_ptr(i) as *const u8 as usize,
            Value::Class(c) => Rc::as_ptr(c) as *const u8 as usize,
            Value::File(f) => Rc::as_ptr(f) as *const u8 as usize,
            Value::Regex(r) => Rc::as_ptr(r) as *const u8 as usize,
            Value::Native(n) => crate::native::address(n),
            Value::Array(a) => Rc::as_ptr(a) as *const u8 as usize,
            Value::XRange(r) => Rc::as_ptr(r) as *const u8 as usize,
            Value::Traceback(t) => Rc::as_ptr(t) as *const u8 as usize,
            Value::Access(a) => Rc::as_ptr(a) as *const u8 as usize,
            Value::IFunc(f) => Rc::as_ptr(f) as *const u8 as usize,
            Value::IMethod(m) => Rc::as_ptr(m) as *const u8 as usize,
            Value::Code(c) => Rc::as_ptr(c) as *const u8 as usize,
            Value::Func(f) => f.id,
            _ => 0,
        }
    }

    /// Truth: `None`, `0` and empty sequences and dictionaries are false.
    pub fn truth(&self) -> bool {
        match self {
            Value::None => false,
            Value::Int(i) => *i != 0,
            Value::Long(l) => !l.is_zero(),
            Value::Float(f) => *f != 0.0,
            Value::Str(s) => !s.is_empty(),
            Value::List(l) => !l.is_empty(),
            Value::Tuple(t) => !t.is_empty(),
            Value::Dict(d) => !d.is_empty(),
            Value::Array(a) => !a.is_empty(),
            Value::XRange(r) => r.total() != 0,
            Value::Native(n) => n.nonzero().unwrap_or(true),
            Value::Traceback(_)
            | Value::Access(_)
            | Value::IFunc(_)
            | Value::IMethod(_)
            | Value::Code(_) => true,
            Value::Class(_)
            | Value::Instance(_)
            | Value::Func(_)
            | Value::Method(_)
            | Value::Builtin(_)
            | Value::BoundBuiltin(_)
            | Value::Type(_)
            | Value::Module(_)
            | Value::File(_)
            | Value::Regex(_) => true,
        }
    }

    fn is_number(&self) -> bool {
        match self {
            Value::Int(_) | Value::Long(_) | Value::Float(_) => true,
            Value::Native(n) => n.is_number(),
            _ => false,
        }
    }

    pub fn long(l: Long) -> Value {
        Value::Long(Rc::new(l))
    }

    fn is_sequence(&self) -> bool {
        matches!(
            self,
            Value::Str(_) | Value::List(_) | Value::Tuple(_) | Value::Array(_) | Value::XRange(_)
        )
    }

    /// An int, for operations that need one.
    pub fn as_int(&self) -> Option<i64> {
        match self {
            Value::Int(i) => Some(*i),
            _ => None,
        }
    }
}

impl From<i64> for Value {
    fn from(i: i64) -> Value {
        Value::Int(i)
    }
}

impl From<bool> for Value {
    fn from(b: bool) -> Value {
        Value::Int(i64::from(b))
    }
}

impl From<String> for Value {
    fn from(s: String) -> Value {
        Value::Str(Rc::from(s))
    }
}

impl From<&str> for Value {
    fn from(s: &str) -> Value {
        Value::str(s)
    }
}

// ---------------------------------------------------------------------------
// Arithmetic (ceval.c add, sub, mul, divide, rem, neg, pos)

/// A number after 1.0.1's `coerce`: both operands are made the same kind,
/// int < long < float.
enum Num {
    I(i64, i64),
    L(Long, Long),
    F(f64, f64),
}

fn as_long(v: &Value) -> Option<Long> {
    match v {
        Value::Int(i) => Some(Long::from_i64(*i)),
        Value::Long(l) => Some((**l).clone()),
        _ => None,
    }
}

fn as_float(v: &Value) -> Option<f64> {
    match v {
        Value::Int(i) => Some(*i as f64),
        Value::Long(l) => Some(l.to_f64()),
        Value::Float(f) => Some(*f),
        _ => None,
    }
}

fn coerce(a: &Value, b: &Value) -> Option<Num> {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => Some(Num::I(*x, *y)),
        (Value::Float(_), _) | (_, Value::Float(_)) => Some(Num::F(as_float(a)?, as_float(b)?)),
        _ => Some(Num::L(as_long(a)?, as_long(b)?)),
    }
}

/// The operands of a binary number operation, or 1.0.1's error: "number
/// coercion failed" when the left one is a number, "bad operand type(s)"
/// otherwise.
fn numbers(a: &Value, b: &Value, symbol: &str, line: u32) -> PyResult<Num> {
    if !a.is_number() {
        return Err(type_error(
            &format!("bad operand type(s) for {symbol}"),
            line,
        ));
    }
    coerce(a, b).ok_or_else(|| coercion_failed(line))
}

/// 1.0.1's `coerce` when an operand is a number of a C module (an mpz):
/// the two operands after that kind's `nb_coerce` (0.15.0).
fn native_coerce(a: &Value, b: &Value, line: u32) -> Option<PyResult<(Value, Value)>> {
    if let Value::Native(n) = a
        && n.is_number()
        && let Some(r) = n.coerce(a, b, line)
    {
        return Some(r);
    }
    if let Value::Native(n) = b
        && n.is_number()
        && let Some(r) = n.coerce(b, a, line)
    {
        return Some(r.map(|(y, x)| (x, y)));
    }
    None
}

/// A binary number operation where an operand is such a number.
fn native_binop(op: &str, a: &Value, b: &Value, line: u32) -> Option<PyResult<Value>> {
    if !matches!(a, Value::Native(_)) && !matches!(b, Value::Native(_)) {
        return None;
    }
    if !a.is_number() || !b.is_number() {
        return None;
    }
    let (x, y) = match native_coerce(a, b, line)? {
        Ok(p) => p,
        Err(e) => return Some(Err(e)),
    };
    if let (Value::Native(n), Value::Native(_)) = (&x, &y) {
        return n.binary(op, &y, line);
    }
    Some(match op {
        "+" => add(&x, &y, line),
        "-" => sub(&x, &y, line),
        "*" => mul(&x, &y, line),
        "/" => div(&x, &y, line),
        "%" => rem(&x, &y, line),
        "divmod" => divmod(&x, &y, line),
        "pow" => pow(&x, &y, line),
        _ => bitop(op, &x, &y, line),
    })
}

/// A unary operation or conversion of such a number.
fn native_unary(a: &Value, op: &str, line: u32) -> Option<PyResult<Value>> {
    match a {
        Value::Native(n) if n.is_number() => n.unary(op, line),
        _ => None,
    }
}

#[inline]
pub fn add(a: &Value, b: &Value, line: u32) -> PyResult<Value> {
    if let (Value::Int(x), Value::Int(y)) = (a, b) {
        return Ok(Value::Int(crate::add(*x, *y, line)?));
    }
    if let Some(r) = native_binop("+", a, b, line) {
        return r;
    }
    match (a, b) {
        (Value::Str(x), Value::Str(y)) => Ok(Value::from(crate::concat(x, y))),
        (Value::List(x), Value::List(y)) => Ok(Value::List(x.concat(y))),
        (Value::Tuple(x), Value::Tuple(y)) => {
            let mut v = x.to_vec();
            v.extend(y.iter().cloned());
            Ok(Value::tuple(v))
        }
        (Value::Array(x), y) => crate::binary::array_concat(x, y, line),
        (Value::XRange(_), _) => Err(type_error("cannot concatenate range objects", line)),
        (Value::Str(_) | Value::List(_) | Value::Tuple(_), _) => Err(bad_argument(line)),
        _ => Ok(match numbers(a, b, "+", line)? {
            Num::I(x, y) => Value::Int(crate::add(x, y, line)?),
            Num::L(x, y) => Value::long(x.add(&y)),
            Num::F(x, y) => Value::Float(x + y),
        }),
    }
}

#[inline]
pub fn sub(a: &Value, b: &Value, line: u32) -> PyResult<Value> {
    if let (Value::Int(x), Value::Int(y)) = (a, b) {
        return Ok(Value::Int(crate::sub(*x, *y, line)?));
    }
    if let Some(r) = native_binop("-", a, b, line) {
        return r;
    }
    Ok(match numbers(a, b, "-", line)? {
        Num::I(x, y) => Value::Int(crate::sub(x, y, line)?),
        Num::L(x, y) => Value::long(x.sub(&y)),
        Num::F(x, y) => Value::Float(x - y),
    })
}

fn long_divmod(x: &Long, y: &Long, line: u32) -> PyResult<(Long, Long)> {
    x.divmod(y).ok_or_else(|| {
        PyErr::new(
            ErrorKind::ZeroDivisionError,
            "long division or modulo",
            line,
        )
    })
}

/// 1.0.1's `float_rem`: the remainder takes the sign of the divisor.
/// `x / y` on floats, as 1.0.1 does it.
#[inline]
pub fn float_div(x: f64, y: f64, line: u32) -> PyResult<f64> {
    if y == 0.0 {
        return Err(float_zero("float division", line));
    }
    Ok(x / y)
}

/// `x % y` on floats, as 1.0.1 does it.
#[inline]
pub fn float_rem(x: f64, y: f64, line: u32) -> PyResult<f64> {
    if y == 0.0 {
        return Err(float_zero("float modulo", line));
    }
    Ok(float_mod(x, y))
}

fn float_mod(x: f64, y: f64) -> f64 {
    let m = x % y;
    if y * m < 0.0 { m + y } else { m }
}

fn float_zero(what: &str, line: u32) -> PyErr {
    PyErr::new(ErrorKind::ZeroDivisionError, what, line)
}

#[inline]
pub fn div(a: &Value, b: &Value, line: u32) -> PyResult<Value> {
    if let (Value::Int(x), Value::Int(y)) = (a, b) {
        return Ok(Value::Int(crate::div(*x, *y, line)?));
    }
    if let Some(r) = native_binop("/", a, b, line) {
        return r;
    }
    Ok(match numbers(a, b, "/", line)? {
        Num::I(x, y) => Value::Int(crate::div(x, y, line)?),
        Num::L(x, y) => Value::long(long_divmod(&x, &y, line)?.0),
        Num::F(x, y) => Value::Float(float_div(x, y, line)?),
    })
}

#[inline]
pub fn rem(a: &Value, b: &Value, line: u32) -> PyResult<Value> {
    if let (Value::Int(x), Value::Int(y)) = (a, b) {
        return Ok(Value::Int(crate::rem(*x, *y, line)?));
    }
    if let Some(r) = native_binop("%", a, b, line) {
        return r;
    }
    if let Value::Str(f) = a {
        return format_string(f, b, line);
    }
    Ok(match numbers(a, b, "%", line)? {
        Num::I(x, y) => Value::Int(crate::rem(x, y, line)?),
        Num::L(x, y) => Value::long(long_divmod(&x, &y, line)?.1),
        Num::F(x, y) => Value::Float(float_rem(x, y, line)?),
    })
}

/// `divmod(a, b)`.
pub fn divmod(a: &Value, b: &Value, line: u32) -> PyResult<Value> {
    if !a.is_number() || !b.is_number() {
        return Err(type_error("divmod() requires numeric arguments", line));
    }
    if let Some(r) = native_binop("divmod", a, b, line) {
        return r;
    }
    let (q, r) = match numbers(a, b, "divmod", line)? {
        Num::I(x, y) => (
            Value::Int(crate::div(x, y, line)?),
            Value::Int(crate::rem(x, y, line)?),
        ),
        Num::L(x, y) => {
            let (q, r) = long_divmod(&x, &y, line)?;
            (Value::long(q), Value::long(r))
        }
        Num::F(x, y) => {
            if y == 0.0 {
                return Err(float_zero("float divmod()", line));
            }
            let m = x % y;
            let mut d = (x - m) / y;
            let mut m = m;
            if y * m < 0.0 {
                m += y;
                d -= 1.0;
            }
            (Value::Float(d), Value::Float(m))
        }
    };
    Ok(Value::tuple(vec![q, r]))
}

/// `pow(a, b)` (`int_pow`, `long_pow`, `float_pow`).
pub fn pow(a: &Value, b: &Value, line: u32) -> PyResult<Value> {
    if !a.is_number() || !b.is_number() {
        return Err(type_error("pow() requires numeric arguments", line));
    }
    if let Some(r) = native_binop("pow", a, b, line) {
        return r;
    }
    let value_error = |m: &str| PyErr::new(ErrorKind::ValueError, m, line);
    Ok(match numbers(a, b, "pow", line)? {
        Num::I(x, y) => {
            if y < 0 {
                return Err(value_error("integer to the negative power"));
            }
            let mut r: i64 = 1;
            for _ in 0..y.min(64) {
                r = r
                    .checked_mul(x)
                    .ok_or_else(|| PyErr::new(ErrorKind::OverflowError, "integer pow()", line))?;
            }
            if y > 64 && x.abs() > 1 {
                return Err(PyErr::new(ErrorKind::OverflowError, "integer pow()", line));
            }
            if y > 64 && x == -1 && y % 2 == 1 {
                r = -1;
            }
            Value::Int(r)
        }
        Num::L(x, y) => {
            if y.is_negative() {
                return Err(value_error("long integer to the negative power"));
            }
            Value::long(x.pow(&y))
        }
        Num::F(x, y) => {
            if y == 0.0 {
                return Ok(Value::Float(1.0));
            }
            if x == 0.0 {
                if y < 0.0 {
                    return Err(value_error("0.0 to the negative power"));
                }
                return Ok(Value::Float(0.0));
            }
            if x < 0.0 {
                return Err(value_error("negative float to float power"));
            }
            let r = x.powf(y);
            if r.is_infinite() {
                return Err(PyErr::new(
                    ErrorKind::OverflowError,
                    "Numerical result out of range",
                    line,
                ));
            }
            Value::Float(r)
        }
    })
}

#[inline]
pub fn mul(a: &Value, b: &Value, line: u32) -> PyResult<Value> {
    if let (Value::Int(x), Value::Int(y)) = (a, b) {
        return Ok(Value::Int(crate::mul(*x, *y, line)?));
    }
    if let Some(r) = native_binop("*", a, b, line) {
        return r;
    }
    // number * sequence: 1.0.1 swaps the operands.
    let (seq, count) = if a.is_number() && b.is_sequence() {
        (b, a)
    } else {
        (a, b)
    };
    match (seq, count) {
        (Value::Str(_) | Value::List(_) | Value::Tuple(_) | Value::Array(_), other) => {
            let Some(n) = other.as_int() else {
                return Err(type_error("can't multiply sequence with non-int", line));
            };
            match seq {
                Value::Str(s) => Ok(Value::from(crate::repeat(s, n, line)?)),
                Value::List(l) => Ok(Value::List(l.repeat(n, line)?)),
                Value::Tuple(t) => {
                    let l = List::from_vec(t.to_vec()).repeat(n, line)?;
                    Ok(Value::tuple(l.to_vec()))
                }
                Value::Array(a) => Ok(crate::binary::array_repeat(a, n)),
                _ => unreachable!("matched a sequence"),
            }
        }
        (Value::XRange(r), other) => {
            let Some(n) = other.as_int() else {
                return Err(type_error("can't multiply sequence with non-int", line));
            };
            // range_repeat
            Ok(if n < 0 {
                Value::XRange(Rc::new(XRange { start: 0, len: 0, step: 1, reps: 1 }))
            } else if n == 1 {
                seq.clone()
            } else {
                Value::XRange(Rc::new(XRange { reps: r.reps * n, ..(**r).clone() }))
            })
        }
        _ => Ok(match numbers(seq, count, "*", line)? {
            Num::I(x, y) => Value::Int(crate::mul(x, y, line)?),
            Num::L(x, y) => Value::long(x.mul(&y)),
            Num::F(x, y) => Value::Float(x * y),
        }),
    }
}

pub fn neg(a: &Value, line: u32) -> PyResult<Value> {
    match a {
        Value::Int(i) => Ok(Value::Int(crate::neg(*i, line)?)),
        Value::Long(l) => Ok(Value::long(l.neg())),
        Value::Float(f) => Ok(Value::Float(-f)),
        _ => native_unary(a, "neg", line)
            .unwrap_or_else(|| Err(type_error("bad operand type(s) for unary -", line))),
    }
}

/// `~a` (`int_invert`, `long_invert`).
pub fn invert(a: &Value, line: u32) -> PyResult<Value> {
    match a {
        Value::Int(i) => Ok(Value::Int(!i)),
        Value::Long(l) => Ok(Value::long(l.invert())),
        _ => native_unary(a, "invert", line)
            .unwrap_or_else(|| Err(type_error("bad operand type(s) for unary ~", line))),
    }
}

/// `a & b`, `a | b`, `a ^ b`, `a << b` and `a >> b` (`and`, `or`, `xor`,
/// `lshift`, `rshift` in ceval.c): ints and long ints only, after
/// coercion. Ints shift without an overflow check, as in 1.0.1.
pub fn bitop(op: &str, a: &Value, b: &Value, line: u32) -> PyResult<Value> {
    let bad = || type_error(&format!("bad operand type(s) for {op}"), line);
    let negative = || PyErr::new(ErrorKind::ValueError, "negative shift count", line);
    if !a.is_number() {
        return Err(bad());
    }
    if let Some(r) = native_binop(op, a, b, line) {
        return r;
    }
    match coerce(a, b).ok_or_else(|| coercion_failed(line))? {
        Num::F(..) => Err(bad()),
        Num::I(x, y) => Ok(Value::Int(match op {
            "&" => x & y,
            "|" => x | y,
            "^" => x ^ y,
            "<<" => {
                if y < 0 {
                    return Err(negative());
                }
                if y >= 64 { 0 } else { ((x as u64) << y) as i64 }
            }
            _ => {
                if y < 0 {
                    return Err(negative());
                }
                if y >= 64 {
                    if x < 0 { -1 } else { 0 }
                } else {
                    x >> y
                }
            }
        })),
        Num::L(x, y) => Ok(Value::long(match op {
            "&" => x.bitwise(&y, b'&'),
            "|" => x.bitwise(&y, b'|'),
            "^" => x.bitwise(&y, b'^'),
            _ => {
                // [1.0.1] longobject.c converts the count with
                // getlongvalue first, then checks its sign.
                let Some(n) = y.to_i64() else {
                    return Err(PyErr::new(
                        ErrorKind::ValueError,
                        "long int too long to convert",
                        line,
                    ));
                };
                if n < 0 {
                    return Err(negative());
                }
                if op == "<<" {
                    if n > i64::from(i32::MAX) {
                        return Err(PyErr::new(
                            ErrorKind::ValueError,
                            "outrageous left shift count",
                            line,
                        ));
                    }
                    x.shl(n as u64)
                } else {
                    x.shr(n as u64)
                }
            }
        })),
    }
}

/// `type(x)`.
pub fn type_of(v: &Value) -> Value {
    Value::Type(v.type_name())
}

/// `cmp(a, b)`: -1, 0 or 1 (`cmpobject`).
pub fn cmp(a: &Value, b: &Value) -> Value {
    Value::Int(cmp_int(a, b))
}

/// `min(seq)` or `min(a, b, ...)`, and `max` (`min_max`): the arguments
/// come as one value, a tuple when there are several.
pub fn min_max(arg: &Value, sign: i32, line: u32) -> PyResult<Value> {
    if !arg.is_sequence() {
        return Err(type_error("min() or max() of non-sequence", line));
    }
    let n = len(arg, line)?;
    let Value::Int(n) = n else {
        return Err(bad_argument(line));
    };
    if n == 0 {
        return Err(PyErr::new(
            ErrorKind::ValueError,
            "min() or max() of empty sequence",
            line,
        ));
    }
    let mut w = getitem(arg, &Value::Int(0), line)?;
    for i in 1..n {
        let x = getitem(arg, &Value::Int(i), line)?;
        let c = match compare(&x, &w) {
            Ordering::Less => -1,
            Ordering::Equal => 0,
            Ordering::Greater => 1,
        };
        if c * sign > 0 {
            w = x;
        }
    }
    Ok(w)
}

/// `hash(x)`, with 1.0.1's functions for numbers, strings and tuples
/// (`int_hash`, `long_hash`, `float_hash`, `string_hash`, `tuplehash`)
/// and the address for other hashable objects.
pub fn hash(v: &Value, line: u32) -> PyResult<Value> {
    fn fix(x: i64) -> i64 {
        if x == -1 { -2 } else { x }
    }
    fn h(v: &Value, line: u32) -> PyResult<i64> {
        Ok(match v {
            Value::Int(i) => fix(*i),
            Value::Long(l) => fix(l.hash_1_0_1()),
            Value::Float(f) => {
                let (ip, fp) = (f.trunc(), f.fract());
                if fp == 0.0 {
                    if ip.abs() > 2147483647.0 {
                        match Long::from_f64(*f) {
                            Some(l) => fix(l.hash_1_0_1()),
                            None => 0,
                        }
                    } else {
                        fix(ip as i64)
                    }
                } else {
                    // frexp: fp = m * 2**e with 0.5 <= |m| < 1.
                    let e = if fp == 0.0 {
                        0
                    } else {
                        fp.abs().log2().floor() as i32 + 1
                    };
                    let m = fp / 2f64.powi(e);
                    fix(((ip + m * 4294967296.0) as i64) ^ i64::from(e))
                }
            }
            Value::Str(s) => {
                let b: Vec<u8> = s.chars().map(|c| c as u32 as u8).collect();
                let mut x: i64 = b.first().map_or(0, |&c| i64::from(c) << 7);
                for &c in &b {
                    x = x.wrapping_mul(3) ^ i64::from(c);
                }
                fix(x ^ b.len() as i64)
            }
            Value::Tuple(t) => {
                let mut x: i64 = 0x345678;
                for item in t.iter() {
                    let y = h(item, line)?;
                    x = x.wrapping_add(x).wrapping_add(x) ^ y;
                }
                fix(x ^ t.len() as i64)
            }
            Value::None | Value::Builtin(_) | Value::Type(_) => fix(v
                .repr()
                .bytes()
                .fold(0i64, |a, c| a.wrapping_mul(31) ^ i64::from(c))),
            Value::List(_)
            | Value::Dict(_)
            | Value::Array(_)
            | Value::XRange(_)
            | Value::Method(_)
            | Value::IMethod(_)
            | Value::BoundBuiltin(_) => {
                return Err(type_error("unhashable type", line));
            }
            _ => v.address() as i64,
        })
    }
    Ok(Value::Int(h(v, line)?))
}

/// `id(x)`: the object's address; numbers and strings, which have none
/// here, give their hash.
pub fn id(v: &Value, line: u32) -> PyResult<Value> {
    match v.address() {
        0 => hash(v, line),
        a => Ok(Value::Int(a as i64)),
    }
}

/// `coerce(a, b)`: both numbers as one kind, in a tuple.
pub fn coerce_pair(a: &Value, b: &Value, line: u32) -> PyResult<Value> {
    // [1.0.1] two values of one type come back as they are, numbers or not.
    if std::mem::discriminant(a) == std::mem::discriminant(b) && !matches!(a, Value::Instance(_)) {
        return Ok(Value::tuple(vec![a.clone(), b.clone()]));
    }
    if !a.is_number() || !b.is_number() {
        return Err(coercion_failed(line));
    }
    Ok(match coerce(a, b).ok_or_else(|| coercion_failed(line))? {
        Num::I(x, y) => Value::tuple(vec![Value::Int(x), Value::Int(y)]),
        Num::L(x, y) => Value::tuple(vec![Value::long(x), Value::long(y)]),
        Num::F(x, y) => Value::tuple(vec![Value::Float(x), Value::Float(y)]),
    })
}

/// `a is b`: the same object. Mutable objects (lists, dictionaries,
/// instances, classes, files and the like) compare by address; immutable
/// values (None, numbers, strings, tuples) by type and value (D42).
pub fn is(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::None, Value::None) => true,
        (Value::Int(x), Value::Int(y)) => x == y,
        (Value::Long(x), Value::Long(y)) => x == y,
        (Value::Float(x), Value::Float(y)) => x.to_bits() == y.to_bits(),
        (Value::Str(x), Value::Str(y)) => x == y,
        (Value::Tuple(x), Value::Tuple(y)) => {
            x.len() == y.len() && x.iter().zip(y.iter()).all(|(p, q)| is(p, q))
        }
        (Value::Builtin(x), Value::Builtin(y)) => x == y,
        (Value::Type(x), Value::Type(y)) => x == y,
        (Value::Module(x), Value::Module(y)) => x == y,
        (Value::Func(x), Value::Func(y)) => x.id == y.id,
        (Value::Method(_), _) | (Value::IMethod(_), _) | (Value::BoundBuiltin(_), _) => false,
        _ => {
            std::mem::discriminant(a) == std::mem::discriminant(b)
                && a.address() != 0
                && a.address() == b.address()
        }
    }
}

pub fn pos(a: &Value, line: u32) -> PyResult<Value> {
    match a {
        Value::Int(_) | Value::Long(_) | Value::Float(_) => Ok(a.clone()),
        _ => native_unary(a, "pos", line)
            .unwrap_or_else(|| Err(type_error("bad operand type(s) for unary +", line))),
    }
}

// ---------------------------------------------------------------------------
// Comparison (object.c cmpobject)

/// 1.0.1's `cmpobject`: values of one type compare by value; values of
/// different types compare by their type names.
pub fn compare(a: &Value, b: &Value) -> Ordering {
    cmp_int(a, b).cmp(&0)
}

fn sign(o: Ordering) -> i64 {
    match o {
        Ordering::Less => -1,
        Ordering::Equal => 0,
        Ordering::Greater => 1,
    }
}

/// 1.0.1's `cmpobject`: the number whose sign orders `a` and `b`. Most
/// types give -1, 0 or 1, but strings give the difference of their first
/// bytes (as signed chars), and tuples and lists the difference of their
/// lengths, which `cmp()` shows.
pub fn cmp_int(a: &Value, b: &Value) -> i64 {
    match (a, b) {
        (Value::None, Value::None) => 0,
        (Value::Int(x), Value::Int(y)) => sign(x.cmp(y)),
        (Value::Long(x), Value::Long(y)) => sign(x.cmp(y)),
        (Value::Float(x), Value::Float(y)) => sign(x.partial_cmp(y).unwrap_or(Ordering::Equal)),
        (Value::Str(x), Value::Str(y)) => string_cmp(x.as_bytes(), y.as_bytes()),
        (Value::List(x), Value::List(y)) => items_cmp(&x.to_vec(), &y.to_vec()),
        (Value::Tuple(x), Value::Tuple(y)) => items_cmp(x, y),
        (Value::Dict(x), Value::Dict(y)) => x.compare(y),
        // Objects without `__cmp__` compare by address, as in 1.0.1.
        (Value::Instance(x), Value::Instance(y)) => sign(Rc::as_ptr(x).cmp(&Rc::as_ptr(y))),
        (Value::Class(x), Value::Class(y)) => sign(Rc::as_ptr(x).cmp(&Rc::as_ptr(y))),
        (Value::Func(x), Value::Func(y)) => sign(x.id.cmp(&y.id)),
        (Value::Type(x), Value::Type(y)) => sign(x.cmp(y)),
        (Value::Module(x), Value::Module(y)) => sign(x.cmp(y)),
        (Value::File(x), Value::File(y)) => sign(Rc::as_ptr(x).cmp(&Rc::as_ptr(y))),
        (Value::Regex(x), Value::Regex(y)) => sign(Rc::as_ptr(x).cmp(&Rc::as_ptr(y))),
        (Value::Native(x), Value::Native(_)) if x.compare(b).is_some() => sign(x.compare(b).unwrap()),
        (Value::Native(x), Value::Native(y)) => {
            sign(crate::native::address(x).cmp(&crate::native::address(y)))
        }
        // A C module's number and another number: after its coercion.
        (Value::Native(_), _) | (_, Value::Native(_)) if a.is_number() && b.is_number() => {
            match native_coerce(a, b, 0) {
                Some(Ok((x, y))) => cmp_int(&x, &y),
                _ => 0,
            }
        }
        (Value::Array(x), Value::Array(y)) => sign(crate::binary::array_compare(x, y)),
        // range_compare
        (Value::XRange(x), Value::XRange(y)) => {
            if x.start != y.start {
                x.start - y.start
            } else if x.step != y.step {
                x.step - y.step
            } else if x.len != y.len {
                x.len - y.len
            } else {
                x.reps - y.reps
            }
        }
        // Numbers of different kinds are coerced first.
        _ if a.is_number() && b.is_number() => match coerce(a, b) {
            Some(Num::I(x, y)) => sign(x.cmp(&y)),
            Some(Num::L(x, y)) => sign(x.cmp(&y)),
            Some(Num::F(x, y)) => sign(x.partial_cmp(&y).unwrap_or(Ordering::Equal)),
            None => 0,
        },
        _ => sign(a.type_name().cmp(b.type_name())),
    }
}

/// `string_compare`: the first bytes are subtracted as C `char`s, which
/// are signed on the machines 1.0.1 ran on, then `memcmp` decides, then
/// the lengths.
fn string_cmp(a: &[u8], b: &[u8]) -> i64 {
    let n = a.len().min(b.len());
    if n > 0 {
        let c = i64::from(a[0] as i8) - i64::from(b[0] as i8);
        if c != 0 {
            return c;
        }
        let c = sign(a[..n].cmp(&b[..n]));
        if c != 0 {
            return c;
        }
    }
    sign(a.len().cmp(&b.len()))
}

/// `tuplecompare` and `list_compare`: the first unequal items, or the
/// difference of the lengths.
fn items_cmp(a: &[Value], b: &[Value]) -> i64 {
    for (x, y) in a.iter().zip(b.iter()) {
        let c = cmp_int(x, y);
        if c != 0 {
            return c;
        }
    }
    a.len() as i64 - b.len() as i64
}

fn compare_items(a: &[Value], b: &[Value]) -> Ordering {
    for (x, y) in a.iter().zip(b.iter()) {
        let c = compare(x, y);
        if c != Ordering::Equal {
            return c;
        }
    }
    a.len().cmp(&b.len())
}

impl PartialEq for Value {
    fn eq(&self, other: &Self) -> bool {
        compare(self, other) == Ordering::Equal
    }
}

impl Eq for Value {}

impl PartialOrd for Value {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Value {
    fn cmp(&self, other: &Self) -> Ordering {
        compare(self, other)
    }
}

/// `a < b` and the other ordering tests, by [`compare`].
#[inline]
pub fn lt(a: &Value, b: &Value) -> bool {
    if let (Value::Int(x), Value::Int(y)) = (a, b) {
        return x < y;
    }
    compare(a, b) == Ordering::Less
}

#[inline]
pub fn le(a: &Value, b: &Value) -> bool {
    if let (Value::Int(x), Value::Int(y)) = (a, b) {
        return x <= y;
    }
    compare(a, b) != Ordering::Greater
}

#[inline]
pub fn eq(a: &Value, b: &Value) -> bool {
    if let (Value::Int(x), Value::Int(y)) = (a, b) {
        return x == y;
    }
    compare(a, b) == Ordering::Equal
}

#[inline]
pub fn ne(a: &Value, b: &Value) -> bool {
    if let (Value::Int(x), Value::Int(y)) = (a, b) {
        return x != y;
    }
    compare(a, b) != Ordering::Equal
}

#[inline]
pub fn gt(a: &Value, b: &Value) -> bool {
    if let (Value::Int(x), Value::Int(y)) = (a, b) {
        return x > y;
    }
    compare(a, b) == Ordering::Greater
}

#[inline]
pub fn ge(a: &Value, b: &Value) -> bool {
    if let (Value::Int(x), Value::Int(y)) = (a, b) {
        return x >= y;
    }
    compare(a, b) != Ordering::Less
}

/// `item in seq` (ceval.c cmp_member).
pub fn contains(item: &Value, seq: &Value, line: u32) -> PyResult<bool> {
    match seq {
        Value::Str(s) => match item {
            Value::Str(c) if crate::len(c) == 1 => {
                let ch = c.chars().next().expect("one character");
                Ok(s.contains(ch))
            }
            _ => Err(type_error(
                "string member test needs char left operand",
                line,
            )),
        },
        Value::List(l) => Ok(l.contains(item)),
        Value::Tuple(t) => Ok(t.iter().any(|x| x == item)),
        Value::Array(a) => Ok(a.tolist().iter().any(|x| x == item)),
        Value::XRange(r) => Ok((0..r.total()).any(|i| Value::Int(r.item(i)) == *item)),
        _ => Err(type_error(
            "'in' or 'not in' needs sequence right argument",
            line,
        )),
    }
}

// ---------------------------------------------------------------------------
// Sequences and dictionaries

/// `len(v)`.
pub fn len(v: &Value, line: u32) -> PyResult<Value> {
    let n = match v {
        Value::Str(s) => crate::len(s),
        Value::List(l) => l.len_py(),
        Value::Tuple(t) => t.len() as i64,
        Value::Dict(d) => d.len() as i64,
        Value::Array(a) => a.len() as i64,
        Value::XRange(r) => r.total(),
        Value::Native(n) => match n.length(line) {
            Some(r) => r?,
            None => return Err(type_error("len() of unsized object", line)),
        },
        _ => return Err(type_error("len() of unsized object", line)),
    };
    Ok(Value::Int(n))
}

fn index_in(n: usize, i: i64) -> Option<usize> {
    let n = n as i64;
    let i = if i < 0 { i + n } else { i };
    if i < 0 || i >= n {
        None
    } else {
        Some(i as usize)
    }
}

/// `v[key]` (ceval.c apply_subscript).
#[inline]
pub fn getitem(v: &Value, key: &Value, line: u32) -> PyResult<Value> {
    if let (Value::List(l), Value::Int(i)) = (v, key) {
        return l.get(*i, line);
    }
    if let Value::Dict(d) = v {
        return d.get(key, line);
    }
    if let Value::Native(n) = v
        && let Some(r) = n.getitem(key, line)
    {
        return r;
    }
    if !v.is_sequence() {
        return Err(type_error("unsubscriptable object", line));
    }
    let Some(i) = key.as_int() else {
        return Err(type_error("sequence subscript not int", line));
    };
    match v {
        Value::Str(s) => Ok(Value::from(crate::str_index(s, i, line)?)),
        Value::List(l) => l.get(i, line),
        Value::Tuple(t) => match index_in(t.len(), i) {
            Some(i) => Ok(t[i].clone()),
            None => Err(PyErr::new(
                ErrorKind::IndexError,
                "tuple index out of range",
                line,
            )),
        },
        Value::Array(a) => crate::binary::array_item(a, i, line),
        // ceval adds the length to a negative index; range_item then
        // checks 0 <= i < len.
        Value::XRange(r) if (i < 0 && i + r.total() >= 0) || (i >= 0 && i < r.total()) => {
            Ok(Value::Int(r.item(if i < 0 { i + r.total() } else { i })))
        }
        Value::XRange(_) => Err(PyErr::new(
            ErrorKind::IndexError,
            "range object index out of range",
            line,
        )),
        _ => unreachable!("matched a sequence"),
    }
}

/// `v[key] = value` (ceval.c assign_subscript).
#[inline]
pub fn setitem(v: &Value, key: &Value, value: Value, line: u32) -> PyResult<()> {
    if let (Value::List(l), Value::Int(i)) = (v, key) {
        return l.set(*i, value, line);
    }
    if let Value::Native(n) = v
        && let Some(r) = n.setitem(key, Some(value.clone()), line)
    {
        return r;
    }
    match v {
        Value::Dict(d) => d.set(key.clone(), value, line),
        Value::List(l) => match key.as_int() {
            Some(i) => l.set(i, value, line),
            None => Err(type_error(
                "sequence subscript must be integer (assign or del)",
                line,
            )),
        },
        Value::Array(a) => match key.as_int() {
            Some(i) => crate::binary::array_set(a, i, &value, line),
            None => Err(type_error(
                "sequence subscript must be integer (assign or del)",
                line,
            )),
        },
        _ => Err(type_error("can't assign to this subscripted object", line)),
    }
}

fn slice_bound(b: Option<&Value>, line: u32) -> PyResult<Option<i64>> {
    match b {
        None => Ok(None),
        Some(Value::Int(i)) => Ok(Some(*i)),
        Some(_) => Err(type_error("slice index must be int", line)),
    }
}

/// `v[lower:upper]` (ceval.c apply_slice).
pub fn getslice(
    v: &Value,
    lower: Option<&Value>,
    upper: Option<&Value>,
    line: u32,
) -> PyResult<Value> {
    if !v.is_sequence() {
        return Err(type_error("only sequences can be sliced", line));
    }
    let lo = slice_bound(lower, line)?;
    let hi = slice_bound(upper, line)?;
    Ok(match v {
        Value::Str(s) => Value::from(crate::str_slice(s, lo, hi)),
        Value::List(l) => Value::List(l.slice(lo, hi)),
        Value::Tuple(t) => {
            let l = List::from_vec(t.to_vec()).slice(lo, hi);
            Value::tuple(l.to_vec())
        }
        Value::Array(a) => crate::binary::array_slice(a, lo, hi),
        Value::XRange(r) => return xrange_slice(r, lo, hi, line),
        _ => unreachable!("matched a sequence"),
    })
}

/// `range_slice`, after ceval's `apply_slice` added the length to negative
/// bounds.
fn xrange_slice(r: &Rc<XRange>, lo: Option<i64>, hi: Option<i64>, line: u32) -> PyResult<Value> {
    let n = r.total();
    let fix = |b: i64| if b < 0 { b + n } else { b };
    let mut low = lo.map_or(0, fix);
    let mut high = hi.map_or(n, fix);
    if r.reps != 1 {
        return Err(type_error("cannot slice a replicated range", line));
    }
    if low < 0 {
        low = 0;
    } else if low > r.len {
        low = r.len;
    }
    if high < 0 {
        high = 0;
    }
    if high < low {
        high = low;
    } else if high > r.len {
        high = r.len;
    }
    if low == 0 && high == r.len {
        return Ok(Value::XRange(r.clone()));
    }
    Ok(Value::XRange(Rc::new(XRange {
        start: low * r.step + r.start,
        len: high - low,
        step: r.step,
        reps: 1,
    })))
}

/// `v[lower:upper] = value` (ceval.c assign_slice).
pub fn setslice(
    v: &Value,
    lower: Option<&Value>,
    upper: Option<&Value>,
    value: &Value,
    line: u32,
) -> PyResult<()> {
    match v {
        Value::List(l) => {
            let lo = slice_bound(lower, line)?;
            let hi = slice_bound(upper, line)?;
            match value {
                Value::List(items) => {
                    l.set_slice(lo, hi, items);
                    Ok(())
                }
                _ => Err(bad_argument(line)),
            }
        }
        Value::Array(a) => crate::binary::array_set_slice(
            a,
            slice_bound(lower, line)?,
            slice_bound(upper, line)?,
            Some(value),
            line,
        ),
        Value::Str(_) | Value::Tuple(_) => Err(type_error("unassignable slice", line)),
        _ => Err(type_error("assign to slice of non-sequence", line)),
    }
}

/// The item a `for` loop reads at index `i`, or `None` at the end
/// (ceval.c loop_subscript).
pub fn loop_item(v: &Value, i: usize, line: u32) -> PyResult<Option<Value>> {
    match v {
        Value::Str(s) => {
            if (i as i64) < crate::len(s) {
                Ok(Some(Value::from(crate::str_index(s, i as i64, line)?)))
            } else {
                Ok(None)
            }
        }
        Value::List(l) => Ok(l.item(i)),
        Value::Tuple(t) => Ok(t.get(i).cloned()),
        Value::Array(a) => Ok((i < a.len())
            .then(|| crate::binary::array_item(a, i as i64, line))
            .transpose()?),
        Value::XRange(r) => Ok(((i as i64) < r.total()).then(|| Value::Int(r.item(i as i64)))),
        _ => Err(type_error("loop over non-sequence", line)),
    }
}

// ---------------------------------------------------------------------------
// Dictionaries (Objects/mappingobject.c)

/// A hashable key: ints, strings, None, and tuples of hashable values.
#[derive(Clone, PartialEq, Eq, Hash)]
enum Key {
    None,
    /// Equal numbers are one key, whatever their kind (1, 1L and 1.0).
    Int(i64),
    Long(String),
    Float(u64),
    /// An instance or a class, by address.
    Ptr(usize),
    Func(usize),
    Builtin(Rc<str>),
    Str(Rc<str>),
    Tuple(Vec<Key>),
}

fn key_of(v: &Value, line: u32) -> PyResult<Key> {
    Ok(match v {
        Value::None => Key::None,
        Value::Int(i) => Key::Int(*i),
        Value::Long(l) => match l.to_i64() {
            Some(i) => Key::Int(i),
            None => Key::Long(l.to_string()),
        },
        Value::Float(f) => {
            if f.fract() == 0.0 && f.abs() < 9.2e18 {
                Key::Int(*f as i64)
            } else if f.fract() == 0.0 && f.is_finite() {
                Key::Long(
                    Long::from_f64(*f)
                        .map(|l| l.to_string())
                        .unwrap_or_default(),
                )
            } else {
                Key::Float(f.to_bits())
            }
        }
        Value::Str(s) => Key::Str(s.clone()),
        Value::Tuple(t) => Key::Tuple(
            t.iter()
                .map(|x| key_of(x, line))
                .collect::<PyResult<Vec<Key>>>()?,
        ),
        Value::List(_) | Value::Dict(_) => return Err(type_error("unhashable type", line)),
        Value::Instance(i) => Key::Ptr(Rc::as_ptr(i) as *const u8 as usize),
        Value::Class(c) => Key::Ptr(Rc::as_ptr(c) as *const u8 as usize),
        Value::Func(f) => Key::Func(f.id),
        Value::Builtin(b) => Key::Builtin(b.clone()),
        Value::Type(t) => Key::Builtin(Rc::from(format!("<type {t}>"))),
        Value::Module(m) => Key::Builtin(Rc::from(format!("<module {m}>"))),
        Value::File(f) => Key::Ptr(Rc::as_ptr(f) as *const u8 as usize),
        Value::Regex(r) => Key::Ptr(Rc::as_ptr(r) as *const u8 as usize),
        Value::Native(n) => Key::Ptr(crate::native::address(n)),
        Value::Traceback(t) => Key::Ptr(Rc::as_ptr(t) as *const u8 as usize),
        Value::IFunc(f) => Key::Ptr(Rc::as_ptr(f) as *const u8 as usize),
        Value::Code(c) => Key::Ptr(Rc::as_ptr(c) as *const u8 as usize),
        Value::Array(_) | Value::XRange(_) | Value::Access(_) | Value::IMethod(_) => {
            return Err(type_error("unhashable type", line));
        }
        Value::Method(_) | Value::BoundBuiltin(_) => {
            return Err(type_error("unhashable type", line));
        }
    })
}

#[derive(Default)]
struct DictInner {
    entries: Vec<(Value, Value)>,
    index: HashMap<Key, usize>,
}

/// A dictionary. Cloning copies the handle, as for lists.
#[derive(Clone, Default)]
pub struct Dict(Rc<RefCell<DictInner>>);

impl Dict {
    pub fn new() -> Dict {
        Dict::default()
    }

    /// A dictionary display `{k: v, ...}`; later keys replace earlier ones.
    pub fn from_pairs(pairs: Vec<(Value, Value)>, line: u32) -> PyResult<Dict> {
        let d = Dict::new();
        for (k, v) in pairs {
            d.set(k, v, line)?;
        }
        Ok(d)
    }

    pub fn len(&self) -> usize {
        self.0.borrow().entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// `d[key]`: `KeyError` with the key as its message when missing.
    pub fn get(&self, key: &Value, line: u32) -> PyResult<Value> {
        let k = key_of(key, line)?;
        let inner = self.0.borrow();
        match inner.index.get(&k) {
            Some(&i) => Ok(inner.entries[i].1.clone()),
            None => Err(PyErr::with_value(ErrorKind::KeyError, key.clone(), line)),
        }
    }

    /// The value under a string key, for attribute lookups. Small
    /// dictionaries are scanned, which needs no allocation.
    pub fn get_str(&self, name: &str) -> Option<Value> {
        let inner = self.0.borrow();
        if inner.entries.len() <= 8 {
            return inner.entries.iter().find_map(|(k, v)| match k {
                Value::Str(s) if &**s == name => Some(v.clone()),
                _ => None,
            });
        }
        let i = *inner.index.get(&Key::Str(Rc::from(name)))?;
        Some(inner.entries[i].1.clone())
    }

    /// `d[name] = value` with a string key.
    pub fn set_str(&self, name: &str, value: Value) {
        let mut inner = self.0.borrow_mut();
        if let Some(e) = inner
            .entries
            .iter_mut()
            .find(|(k, _)| matches!(k, Value::Str(s) if &**s == name))
        {
            e.1 = value;
            return;
        }
        let key: Rc<str> = Rc::from(name);
        let i = inner.entries.len();
        inner.entries.push((Value::Str(key.clone()), value));
        inner.index.insert(Key::Str(key), i);
    }

    /// Removes a string key; false when it was not there.
    pub fn remove_str(&self, name: &str) -> bool {
        self.remove(&Value::str(name), 0).is_ok()
    }

    /// `d[key] = value`.
    pub fn set(&self, key: Value, value: Value, line: u32) -> PyResult<()> {
        let k = key_of(&key, line)?;
        let mut inner = self.0.borrow_mut();
        match inner.index.get(&k) {
            Some(&i) => inner.entries[i].1 = value,
            None => {
                let i = inner.entries.len();
                inner.entries.push((key, value));
                inner.index.insert(k, i);
            }
        }
        Ok(())
    }

    /// `del d[key]`: `KeyError` with the key when missing.
    pub fn remove(&self, key: &Value, line: u32) -> PyResult<()> {
        let k = key_of(key, line)?;
        let mut inner = self.0.borrow_mut();
        let Some(i) = inner.index.remove(&k) else {
            return Err(PyErr::with_value(ErrorKind::KeyError, key.clone(), line));
        };
        inner.entries.remove(i);
        for pos in inner.index.values_mut() {
            if *pos > i {
                *pos -= 1;
            }
        }
        Ok(())
    }

    /// `d.has_key(k)`.
    pub fn has_key(&self, key: &Value, line: u32) -> PyResult<bool> {
        let k = key_of(key, line)?;
        Ok(self.0.borrow().index.contains_key(&k))
    }

    /// `d.keys()`, in insertion order.
    pub fn keys(&self) -> Value {
        Value::list(
            self.0
                .borrow()
                .entries
                .iter()
                .map(|e| e.0.clone())
                .collect(),
        )
    }

    /// `d.values()`.
    pub fn values(&self) -> Value {
        Value::list(
            self.0
                .borrow()
                .entries
                .iter()
                .map(|e| e.1.clone())
                .collect(),
        )
    }

    /// `d.items()`: a list of `(key, value)` tuples.
    pub fn items(&self) -> Value {
        Value::list(
            self.0
                .borrow()
                .entries
                .iter()
                .map(|e| Value::tuple(vec![e.0.clone(), e.1.clone()]))
                .collect(),
        )
    }

    /// The entries, in order.
    pub fn items_vec(&self) -> Vec<(Value, Value)> {
        self.0.borrow().entries.iter().map(|(k, v)| (k.clone(), v.clone())).collect()
    }

    fn sorted_entries(&self) -> Vec<(Value, Value)> {
        let mut v = self.0.borrow().entries.clone();
        v.sort_by(|a, b| compare(&a.0, &b.0));
        v
    }

    /// 1.0.1's `mapping_compare`: an empty dictionary is smallest; otherwise
    /// keys are compared in sorted order, then their values, then sizes.
    /// `mapping_compare`.
    fn compare(&self, other: &Dict) -> i64 {
        if Rc::ptr_eq(&self.0, &other.0) {
            return 0;
        }
        match (self.is_empty(), other.is_empty()) {
            (true, true) => return 0,
            (true, false) => return -1,
            (false, true) => return 1,
            _ => {}
        }
        let (a, b) = (self.sorted_entries(), other.sorted_entries());
        for ((ka, va), (kb, vb)) in a.iter().zip(b.iter()) {
            let c = cmp_int(ka, kb);
            if c != 0 {
                return c;
            }
            let c = cmp_int(va, vb);
            if c != 0 {
                return c;
            }
        }
        sign(a.len().cmp(&b.len()))
    }
}

// ---------------------------------------------------------------------------
// Methods

/// Calls a method by name. The compiler checks the names and the number of
/// arguments of list and dictionary methods; the receiver's type is checked
/// here. Values without attributes raise `TypeError: attribute-less object`
/// and lists and dictionaries raise `AttributeError` for a name they lack,
/// as in 1.0.1.
pub fn call_method(recv: &Value, name: &str, args: &[Value], line: u32) -> PyResult<Value> {
    let attr_error = || PyErr::new(ErrorKind::AttributeError, name, line);
    // [1.0.1] listobject.c and mappingobject.c: a built-in method gets no
    // argument object, the one argument, or the tuple of several.
    let one = match args {
        [] => None,
        [a] => Some(a.clone()),
        _ => Some(Value::tuple(args.to_vec())),
    };
    match recv {
        Value::List(l) => {
            match (name, one) {
                ("append", Some(v)) => l.append(v),
                ("append", None) => return Err(bad_format("O", line)),
                ("insert", _) => match args {
                    [i, v] if i.as_int().is_some() => {
                        l.insert(i.as_int().expect("checked"), v.clone())
                    }
                    _ => return Err(bad_format("(iO)", line)),
                },
                ("remove", Some(v)) => l.remove(&v, line)?,
                ("index", Some(v)) => return Ok(Value::Int(l.index(&v, line)?)),
                ("count", Some(v)) => return Ok(Value::Int(l.count(&v))),
                ("remove" | "index" | "count", None) => return Err(bad_argument(line)),
                ("reverse", None) => l.reverse(),
                ("reverse", Some(_)) => return Err(bad_argument(line)),
                ("sort", None) => l.sort(),
                ("sort", Some(_)) => return Err(bad_argument(line)),
                _ => return Err(attr_error()),
            }
            Ok(Value::None)
        }
        Value::Dict(d) => {
            if matches!(name, "keys" | "values" | "items") && !args.is_empty() {
                return Err(type_error("no arguments needed", line));
            }
            match name {
                "keys" => Ok(d.keys()),
                "values" => Ok(d.values()),
                "items" => Ok(d.items()),
                "has_key" => match one {
                    Some(k) => Ok(Value::from(d.has_key(&k, line)?)),
                    None => Err(bad_format("O", line)),
                },
                _ => Err(attr_error()),
            }
        }
        Value::Module(m) => crate::func::call_builtin(&format!("{m}.{name}"), args.to_vec(), line),
        Value::File(f) => crate::files::call_method(f, name, args, line),
        Value::Regex(r) => crate::regex::call_method(r, name, args, line),
        Value::Native(n) => {
            if !n.methods().contains(&name) {
                return Err(attr_error());
            }
            n.call_method(n, name, args, line)
        }
        Value::Array(a) => crate::binary::array_method(a, name, args, line),
        // range_tolist
        Value::XRange(r) if name == "tolist" => {
            if !args.is_empty() {
                return Err(bad_argument_list(line));
            }
            Ok(Value::list((0..r.total()).map(|i| Value::Int(r.item(i))).collect()))
        }
        Value::XRange(_) => Err(attr_error()),
        _ => Err(type_error("attribute-less object", line)),
    }
}

// ---------------------------------------------------------------------------
// Classes and instances (Objects/classobject.c)

/// Builds a class object from the `class` statement. Bases must be
/// classes.
pub fn new_class(
    name: &str,
    bases: Vec<Value>,
    attrs: Vec<(&str, Value)>,
    line: u32,
) -> PyResult<Value> {
    let mut bs = Vec::new();
    for b in bases {
        match b {
            Value::Class(c) => bs.push(c),
            _ => return Err(type_error("base is not a class object", line)),
        }
    }
    let class = ClassObj {
        name: Rc::from(name),
        bases: bs,
        attrs: Dict::new(),
    };
    for (k, v) in attrs {
        attr_set(&class.attrs, k, v);
    }
    let class = Rc::new(class);
    // [1.0.1] newclassobject: the class owns the access objects of its
    // body.
    for (_, v) in class.attrs.items_vec() {
        if let Value::Access(a) = v {
            *a.owner.borrow_mut() = crate::access::Owner::Class(Rc::downgrade(&class));
        }
    }
    Ok(Value::Class(class))
}

/// A new instance with no attributes of its own (`__init__` is called by
/// the generated code).
pub fn new_instance(class: &Rc<ClassObj>, line: u32) -> PyResult<Value> {
    let attrs = Dict::new();
    if crate::access::enabled() {
        add_access(class, &attrs, line)?;
    }
    Ok(Value::Instance(Rc::new(InstanceObj {
        class: class.clone(),
        attrs,
    })))
}

/// `object.name` (`instance_getattr`, `class_getattr`): an instance's own
/// attributes first, then its class's; a function found through an
/// instance becomes a bound method.
pub fn getattr(v: &Value, name: &str, line: u32) -> PyResult<Value> {
    let missing = || PyErr::new(ErrorKind::AttributeError, name, line);
    match v {
        Value::Instance(inst) => {
            if name == "__class__" {
                return Ok(Value::Class(inst.class.clone()));
            }
            if name == "__dict__" {
                return Ok(Value::Dict(inst.attrs.clone()));
            }
            if let Some(x) = attr_get(&inst.attrs, name) {
                return crate::access::unwrap(x, crate::access::Caller::Method, line);
            }
            match lookup_in(&inst.class, name) {
                Some((x, class)) => {
                    match crate::access::unwrap(x, crate::access::Caller::Method, line)? {
                        Value::Func(f) => Ok(Value::Method(Rc::new((v.clone(), with_class(f, &class))))),
                        Value::IFunc(f) => Ok(Value::IMethod(Rc::new((v.clone(), f)))),
                        x => Ok(x),
                    }
                }
                None => Err(missing()),
            }
        }
        Value::Class(c) => match name {
            "__name__" => Ok(Value::Str(c.name.clone())),
            "__bases__" => Ok(Value::tuple(
                c.bases.iter().map(|b| Value::Class(b.clone())).collect(),
            )),
            "__dict__" => Ok(Value::Dict(c.attrs.clone())),
            _ => match lookup_in(c, name) {
                Some((x, class)) => {
                    match crate::access::unwrap(x, crate::access::Caller::Method, line)? {
                        Value::Func(f) => Ok(Value::Func(with_class(f, &class))),
                        x => Ok(x),
                    }
                }
                None => Err(missing()),
            },
        },
        Value::Access(a) => crate::access::getattr(a, name, line),
        // A module's constant, or its function as a value.
        Value::Module(m) => {
            if let Some(v) = crate::modules::extra_get(m, name) {
                return Ok(v);
            }
            // [1.0.1] A built-in module's dictionary: its members (0.14.0).
            if name == "__dict__" && &**m != "__main__" && crate::members::is_builtin_module(m) {
                let d = Dict::new();
                let prefix = format!("{m}.");
                for (q, _) in crate::members::MEMBERS {
                    if let Some(rest) = q.strip_prefix(&prefix) {
                        let rest = rest.split('.').next().unwrap_or(rest);
                        if d.get_str(rest).is_none() {
                            d.set_str(rest, getattr(v, rest, line)?);
                        }
                    }
                }
                d.set_str("__name__", Value::str(m));
                return Ok(Value::Dict(d));
            }
            let q = if &**m == "os" && name == "path" {
                return Ok(Value::Module(Rc::from("os.path")));
            } else {
                format!("{m}.{name}")
            };
            Ok(match crate::modules::attr(&q, "") {
                Value::None => Value::builtin(&q),
                v => v,
            })
        }
        // [1.0.1] traceback.c tb_getattr (0.12.0): no frame objects.
        Value::Traceback(t) => match name {
            "tb_lineno" => Ok(Value::Int(t.lineno as i64)),
            "tb_next" => Ok(t.next.clone().map(Value::Traceback).unwrap_or(Value::None)),
            "tb_lasti" => Ok(Value::Int(0)),
            "__members__" => Ok(Value::list(
                ["tb_frame", "tb_lasti", "tb_lineno", "tb_next"]
                    .into_iter()
                    .map(Value::str)
                    .collect(),
            )),
            _ => Err(PyErr::new(ErrorKind::AttributeError, name, line)),
        },
        Value::List(_) => builtin_method(v, LIST_METHODS, name, line),
        Value::Dict(_) => builtin_method(v, DICT_METHODS, name, line),
        Value::File(_) => builtin_method(v, crate::files::METHODS, name, line),
        Value::Regex(r) => r
            .getattr(name, line)
            .or_else(|_| builtin_method(v, crate::regex::METHODS, name, line)),
        Value::Native(n) => match n.getattr(name, line) {
            Some(r) => r,
            None => builtin_method(v, n.methods(), name, line),
        },
        Value::Array(a) => crate::binary::array_getattr(a, name, line)
            .or_else(|_| builtin_method(v, crate::binary::ARRAY_METHODS, name, line)),
        // `func_memberlist`: only the name is kept at run time.
        Value::Func(f) if name == "func_name" => Ok(Value::str(&f.name)),
        Value::Func(_) => Err(missing()),
        Value::IFunc(f) if name == "func_name" => Ok(Value::str(&f.name)),
        Value::IFunc(_) | Value::Code(_) => Err(missing()),
        Value::IMethod(m) => match name {
            "im_func" => Ok(Value::IFunc(m.1.clone())),
            "im_self" => Ok(m.0.clone()),
            "im_class" => match &m.0 {
                Value::Instance(i) => Ok(Value::Class(i.class.clone())),
                _ => Ok(Value::None),
            },
            _ => Err(missing()),
        },
        // `instancemethod_memberlist`.
        Value::Method(m) => match name {
            "im_func" => Ok(Value::Func(m.1.clone())),
            "im_self" => Ok(m.0.clone()),
            "im_class" => match &m.0 {
                Value::Instance(i) => Ok(Value::Class(i.class.clone())),
                _ => Ok(Value::None),
            },
            _ => Err(missing()),
        },
        _ => Err(type_error("attribute-less object", line)),
    }
}

/// `setattr` in `Objects/object.c` for a type without `tp_setattr`.
fn read_only(v: &Value, line: u32) -> PyErr {
    if matches!(
        v,
        Value::List(_)
            | Value::Dict(_)
            | Value::File(_)
            | Value::Regex(_)
            | Value::Native(_)
            | Value::Array(_)
            | Value::Func(_)
            | Value::Method(_)
            | Value::IFunc(_)
            | Value::IMethod(_)
    ) {
        type_error("object has read-only attributes", line)
    } else {
        type_error("attribute-less object (assign or del)", line)
    }
}

/// `getattr(object, name)` (`builtin_getattr`).
pub fn builtin_getattr(args: &[Value], line: u32) -> PyResult<Value> {
    match args {
        [o, Value::Str(n)] => getattr(o, n, line),
        _ => Err(type_error("bad argument list (format '(OS)')", line)),
    }
}

/// `hasattr(object, name)`: 1 when `getattr` succeeds, whatever the error
/// otherwise.
pub fn builtin_hasattr(args: &[Value], line: u32) -> PyResult<Value> {
    match args {
        [o, Value::Str(n)] => Ok(Value::Int(getattr(o, n, line).is_ok() as i64)),
        _ => Err(type_error("bad argument list (format '(OS)')", line)),
    }
}

/// `setattr(object, name, value)`.
pub fn builtin_setattr(args: &[Value], line: u32) -> PyResult<Value> {
    match args {
        [o, Value::Str(n), v] => {
            setattr(o, n, v.clone(), line)?;
            Ok(Value::None)
        }
        _ => Err(type_error("bad argument list (format '(OSO)')", line)),
    }
}

/// `dir(object)`: the sorted keys of its `__dict__`.
pub fn dir(v: &Value, line: u32) -> PyResult<Value> {
    match getattr(v, "__dict__", line) {
        Ok(Value::Dict(d)) => Ok(sorted_keys(&d)),
        Ok(_) => Ok(Value::list(Vec::new())),
        Err(_) => Err(type_error(
            "dir() argument must have __dict__ attribute",
            line,
        )),
    }
}

fn sorted_keys(d: &Dict) -> Value {
    let keys = d.keys();
    if let Value::List(l) = &keys {
        l.0.borrow_mut().sort_by(compare);
    }
    keys
}

/// `dir()` with no argument: the names bound in the current scope, sorted
/// (`getlocals`). `names` pairs each variable with whether it is bound.
pub fn dir_scope(names: &[(&str, bool)]) -> Value {
    let mut bound: Vec<&str> = names.iter().filter(|(_, b)| *b).map(|(n, _)| *n).collect();
    bound.sort_unstable();
    Value::list(bound.into_iter().map(Value::str).collect())
}

/// The methods of lists (`list_methods`) and dictionaries
/// (`mapp_methods`), in their tables' order.
pub const LIST_METHODS: &[&str] = &[
    "append", "count", "index", "insert", "sort", "remove", "reverse",
];
pub const DICT_METHODS: &[&str] = &["has_key", "items", "keys", "values"];

/// `findmethod`: `name` from a built-in type's method table as a bound
/// method, or `__methods__` for the sorted table.
fn builtin_method(v: &Value, table: &[&str], name: &str, line: u32) -> PyResult<Value> {
    if name == "__methods__" {
        let mut names: Vec<&str> = table.to_vec();
        names.sort_unstable();
        return Ok(Value::list(names.into_iter().map(Value::str).collect()));
    }
    if table.contains(&name) {
        return Ok(Value::BoundBuiltin(Rc::new((v.clone(), Rc::from(name)))));
    }
    Err(PyErr::new(ErrorKind::AttributeError, name, line))
}

/// `object.name = value` on an instance or a class.
pub fn setattr(v: &Value, name: &str, value: Value, line: u32) -> PyResult<()> {
    match v {
        Value::Instance(inst) => {
            if is_special(name) {
                return Err(type_error("read-only special attribute", line));
            }
            if let Some(Value::Access(a)) = attr_get(&inst.attrs, name) {
                return crate::access::set(&a, crate::access::Caller::Method, Some(value), line);
            }
            attr_set(&inst.attrs, name, value);
            Ok(())
        }
        Value::Class(c) => {
            if is_special(name) {
                return Err(type_error("read-only special attribute", line));
            }
            if let Some(Value::Access(a)) = attr_get(&c.attrs, name) {
                return crate::access::set(&a, crate::access::Caller::Method, Some(value), line);
            }
            attr_set(&c.attrs, name, value);
            Ok(())
        }
        // [1.0.1] moduleobject.c module_setattr (0.12.0).
        Value::Module(m) => {
            if name == "__dict__" {
                return Err(type_error("read-only special attribute", line));
            }
            crate::modules::set_attr(&format!("{m}.{name}"), value, line)
        }
        _ => Err(read_only(v, line)),
    }
}

/// How the generated code should run a call of a value.
pub enum Callee {
    /// A program function, with the arguments to pass (a bound method's
    /// instance first).
    Func(usize, Vec<Value>),
    /// A class: make an instance, then call `__init__` if there is one.
    Class(Rc<ClassObj>, Vec<Value>),
    /// A built-in function value.
    Builtin(Rc<str>, Vec<Value>),
    /// A built-in type's bound method: call it as `receiver.name(args)`.
    BoundBuiltin(Value, Rc<str>, Vec<Value>),
    /// A function that `exec`'d code defined (0.14.0): the interpreter runs
    /// it (a bound method's instance first).
    Interp(Rc<crate::interp::IFunc>, Vec<Value>),
}

/// Sorts out a call of `f` (`call_object`).
pub fn callee(f: &Value, args: Vec<Value>, line: u32) -> PyResult<Callee> {
    match f {
        Value::Func(func) => Ok(Callee::Func(func.id, args)),
        Value::Method(m) => {
            let mut all = Vec::with_capacity(args.len() + 1);
            all.push(m.0.clone());
            all.extend(args);
            Ok(Callee::Func(m.1.id, all))
        }
        Value::Class(c) => Ok(Callee::Class(c.clone(), args)),
        Value::Builtin(b) => Ok(Callee::Builtin(b.clone(), args)),
        Value::BoundBuiltin(m) => Ok(Callee::BoundBuiltin(m.0.clone(), m.1.clone(), args)),
        Value::IFunc(f) => Ok(Callee::Interp(f.clone(), args)),
        Value::IMethod(m) => {
            let mut all = Vec::with_capacity(args.len() + 1);
            all.push(m.0.clone());
            all.extend(args);
            Ok(Callee::Interp(m.1.clone(), all))
        }
        _ => Err(type_error("call of non-function", line)),
    }
}

/// [1.0.1] newinstanceobject: the new instance's `__init__`
/// (`instance_getattr`), or `None` when that fails, even for an access
/// error.
pub fn init_method(inst: &Value) -> Option<Value> {
    getattr(inst, "__init__", 0).ok()
}

/// `__init__` found in a class, bound to the new instance.
pub fn bind(f: &Value, inst: &Value) -> Value {
    match f {
        Value::Func(func) => Value::Method(Rc::new((inst.clone(), func.clone()))),
        other => other.clone(),
    }
}

/// The error for an argument list that is not a tuple (`apply(f, 5)`).
pub fn bad_argument_list(line: u32) -> PyErr {
    type_error("bad argument list", line)
}

/// A call with the wrong number of arguments (`UNPACK_ARG`).
pub fn arg_count_mismatch(line: u32) -> PyErr {
    type_error("arg count mismatch", line)
}

/// Too few arguments for `def f(a, *rest)` (`UNPACK_VARARG`).
pub fn not_enough_arguments(line: u32) -> PyErr {
    type_error("not enough arguments", line)
}

/// `a, b = v` and tuple parameters (`UNPACK_TUPLE`): the items of a tuple
/// of exactly `n` items.
pub fn unpack_tuple(v: Value, n: usize, line: u32) -> PyResult<Vec<Value>> {
    match v {
        Value::Tuple(t) if t.len() == n => Ok(t.to_vec()),
        Value::Tuple(_) => Err(PyErr::new(
            ErrorKind::ValueError,
            "unpack tuple of wrong size",
            line,
        )),
        _ => Err(type_error("unpack non-tuple", line)),
    }
}

/// `[a, b] = v` (`UNPACK_LIST`): the items of a list of exactly `n` items.
pub fn unpack_list(v: Value, n: usize, line: u32) -> PyResult<Vec<Value>> {
    match v {
        Value::List(l) if l.len_py() == n as i64 => Ok(l.to_vec()),
        Value::List(_) => Err(PyErr::new(
            ErrorKind::ValueError,
            "unpack list of wrong size",
            line,
        )),
        _ => Err(type_error("unpack non-list", line)),
    }
}

/// `del v[key]` (assign_subscript with no value).
pub fn delitem(v: &Value, key: &Value, line: u32) -> PyResult<()> {
    if let Value::Native(n) = v
        && let Some(r) = n.setitem(key, None, line)
    {
        return r;
    }
    match v {
        Value::Dict(d) => d.remove(key, line),
        Value::List(l) => match key.as_int() {
            Some(i) => l.delete(i, line),
            None => Err(type_error(
                "sequence subscript must be integer (assign or del)",
                line,
            )),
        },
        Value::Array(a) => match key.as_int() {
            Some(i) => crate::binary::array_del(a, i, line),
            None => Err(type_error(
                "sequence subscript must be integer (assign or del)",
                line,
            )),
        },
        _ => Err(type_error("can't assign to this subscripted object", line)),
    }
}

/// `del v[lower:upper]` (assign_slice with no value).
pub fn delslice(
    v: &Value,
    lower: Option<&Value>,
    upper: Option<&Value>,
    line: u32,
) -> PyResult<()> {
    match v {
        Value::List(l) => {
            let lo = slice_bound(lower, line)?;
            let hi = slice_bound(upper, line)?;
            l.delete_slice(lo, hi);
            Ok(())
        }
        Value::Array(a) => crate::binary::array_set_slice(
            a,
            slice_bound(lower, line)?,
            slice_bound(upper, line)?,
            None,
            line,
        ),
        Value::Str(_) | Value::Tuple(_) => Err(type_error("unassignable slice", line)),
        _ => Err(type_error("assign to slice of non-sequence", line)),
    }
}

/// `del object.name` on an instance or a class.
pub fn delattr(v: &Value, name: &str, line: u32) -> PyResult<()> {
    let remove = |attrs: &Attrs| attrs.remove_str(name);
    match v {
        // [1.0.1] moduleobject.c module_setattr with no value (0.12.0).
        Value::Module(m) => {
            if crate::modules::extra_del(m, name) {
                Ok(())
            } else {
                Err(PyErr::new(
                    ErrorKind::AttributeError,
                    "delete non-existing module attribute",
                    line,
                ))
            }
        }
        Value::Instance(inst) => {
            if is_special(name) {
                return Err(type_error("read-only special attribute", line));
            }
            if let Some(Value::Access(a)) = attr_get(&inst.attrs, name) {
                return crate::access::set(&a, crate::access::Caller::Method, None, line);
            }
            if remove(&inst.attrs) {
                Ok(())
            } else {
                Err(PyErr::new(
                    ErrorKind::AttributeError,
                    "delete non-existing instance attribute",
                    line,
                ))
            }
        }
        Value::Class(c) => {
            if is_special(name) {
                return Err(type_error("read-only special attribute", line));
            }
            if let Some(Value::Access(a)) = attr_get(&c.attrs, name) {
                return crate::access::set(&a, crate::access::Caller::Method, None, line);
            }
            if remove(&c.attrs) {
                Ok(())
            } else {
                Err(PyErr::new(
                    ErrorKind::AttributeError,
                    "delete non-existing class attribute",
                    line,
                ))
            }
        }
        _ => Err(read_only(v, line)),
    }
}

/// [1.0.1] traceback.c: one frame of a traceback, from the frame where
/// the exception was caught inwards.
pub struct TbObj {
    pub lineno: u32,
    pub next: Option<Rc<TbObj>>,
}

/// The name 1.0.1 gives a built-in function (modsupport.c `initmodule`:
/// `module.name`): `__builtin__.len`, `strop.upper` for the `string`
/// functions that 1.0.1's `string.py` takes from `strop`, `posix.listdir`
/// for `os`'s.
fn builtin_c_name(b: &str) -> String {
    match b.split_once('.') {
        None => format!("__builtin__.{b}"),
        Some(("string", f))
            if matches!(
                f,
                "index"
                    | "joinfields"
                    | "lower"
                    | "rindex"
                    | "split"
                    | "splitfields"
                    | "strip"
                    | "swapcase"
                    | "upper"
            ) =>
        {
            format!("strop.{f}")
        }
        Some(("os", f)) if !f.contains('.') => format!("posix.{f}"),
        Some(_) => b.to_string(),
    }
}

/// A name that is not bound where it is read (1.0.1's `NameError`).
pub fn name_error(name: &str, line: u32) -> PyResult<Value> {
    Err(PyErr::new(ErrorKind::NameError, name, line))
}

/// `del name` for a variable that may be unassigned: `NameError` if it
/// is, and unassigned afterwards.
pub fn del_checked(slot: &mut Option<Value>, name: &str, line: u32) -> PyResult<()> {
    match slot.take() {
        Some(_) => Ok(()),
        None => Err(PyErr::new(ErrorKind::NameError, name, line)),
    }
}

/// After `__init__`: it must return None.
pub fn check_init(result: Value, line: u32) -> PyResult<()> {
    match result {
        Value::None => Ok(()),
        _ => Err(type_error("__init__() should return None", line)),
    }
}

/// A class called with arguments but no `__init__`.
pub fn no_init_args(line: u32) -> PyErr {
    type_error("this classobject() takes no arguments", line)
}

/// `repr()` of a value whose instances may define `__repr__`: `hook` is
/// asked for each instance and returns its `__repr__` result, if any.
pub fn repr_with(
    v: &Value,
    hook: &mut dyn FnMut(&Value) -> PyResult<Option<String>>,
) -> PyResult<String> {
    Ok(match v {
        Value::Instance(_) => match hook(v)? {
            Some(s) => s,
            None => v.repr(),
        },
        Value::List(l) => {
            let items = l.to_vec();
            let mut parts = Vec::new();
            for x in &items {
                parts.push(repr_with(x, hook)?);
            }
            format!("[{}]", parts.join(", "))
        }
        Value::Tuple(t) => {
            let mut parts = Vec::new();
            for x in t.iter() {
                parts.push(repr_with(x, hook)?);
            }
            if parts.len() == 1 {
                format!("({},)", parts[0])
            } else {
                format!("({})", parts.join(", "))
            }
        }
        Value::Dict(d) => {
            let entries: Vec<(Value, Value)> = d.0.borrow().entries.clone();
            let mut parts = Vec::new();
            for (k, x) in &entries {
                parts.push(format!("{}: {}", repr_with(k, hook)?, repr_with(x, hook)?));
            }
            format!("{{{}}}", parts.join(", "))
        }
        other => other.repr(),
    })
}

// ---------------------------------------------------------------------------
// Built-in functions and bindings

/// An int argument for a Rust binding.
pub fn to_int(v: &Value, line: u32) -> PyResult<i64> {
    v.as_int().ok_or_else(|| bad_argument(line))
}

/// A string argument for a Rust binding.
pub fn to_text(v: &Value, line: u32) -> PyResult<Rc<str>> {
    match v {
        Value::Str(s) => Ok(s.clone()),
        _ => Err(bad_argument(line)),
    }
}

pub fn abs(v: &Value, line: u32) -> PyResult<Value> {
    match v {
        Value::Int(i) => Ok(Value::Int(crate::abs(*i, line)?)),
        Value::Long(l) => Ok(Value::long(l.abs())),
        Value::Float(f) => Ok(Value::Float(f.abs())),
        _ => native_unary(v, "abs", line)
            .unwrap_or_else(|| Err(type_error("abs() requires numeric argument", line))),
    }
}

/// `float(x)`.
pub fn float(v: &Value, line: u32) -> PyResult<Value> {
    if let Some(r) = native_unary(v, "float", line) {
        return r;
    }
    as_float(v)
        .map(Value::Float)
        .ok_or_else(|| type_error("float() argument can't be converted to float", line))
}

/// `int(x)`: a long must fit, a float is truncated.
pub fn int(v: &Value, line: u32) -> PyResult<Value> {
    match v {
        Value::Int(_) => Ok(v.clone()),
        Value::Long(l) => l
            .to_i64()
            .map(Value::Int)
            .ok_or_else(|| PyErr::new(ErrorKind::ValueError, "long int too long to convert", line)),
        Value::Float(f) => {
            // [profile] 1.0.1 casts with C's `(long)x`, undefined when the
            // float does not fit; pyxidize raises OverflowError.
            if f.is_finite() && f.trunc().abs() < 9.223_372_036_854_776e18 {
                Ok(Value::Int(f.trunc() as i64))
            } else {
                Err(PyErr::new(
                    ErrorKind::OverflowError,
                    "float too large to convert",
                    line,
                ))
            }
        }
        _ => native_unary(v, "int", line)
            .unwrap_or_else(|| Err(type_error("int() argument can't be converted to int", line))),
    }
}

/// `long(x)`.
pub fn long(v: &Value, line: u32) -> PyResult<Value> {
    match v {
        Value::Int(i) => Ok(Value::long(Long::from_i64(*i))),
        Value::Long(_) => Ok(v.clone()),
        Value::Float(f) => Long::from_f64(*f).map(Value::long).ok_or_else(|| {
            PyErr::new(ErrorKind::OverflowError, "float too large to convert", line)
        }),
        _ => native_unary(v, "long", line).unwrap_or_else(|| {
            Err(type_error("long() argument can't be converted to long", line))
        }),
    }
}

/// A long integer literal as written (`10L`, `0x1fL`, `017L`).
pub fn long_lit(text: &str) -> Value {
    Value::long(Long::parse(text, 0).expect("the compiler checked the literal"))
}

/// `hex(x)` and `oct(x)` (`int_hex`, `int_oct`, `long_format`).
pub fn hex_oct(v: &Value, base: u32, line: u32) -> PyResult<Value> {
    if let Some(r) = native_unary(v, if base == 16 { "hex" } else { "oct" }, line) {
        return r;
    }
    let (sign, digits, suffix) = match v {
        Value::Int(i) => (i < &0, Long::from_i64(*i).digits(base), ""),
        Value::Long(l) => (l.is_negative(), l.digits(base), "L"),
        _ => {
            let name = if base == 16 { "hex" } else { "oct" };
            return Err(type_error(
                &format!("{name}() argument can't be converted to {name}"),
                line,
            ));
        }
    };
    let prefix = match (base, v, digits.as_str()) {
        (16, _, _) => "0x",
        (_, Value::Int(_), "0") => "",
        (_, Value::Long(_), "0") => "",
        _ => "0",
    };
    let digits = if matches!(v, Value::Long(_)) && digits == "0" && base == 8 {
        String::from("0")
    } else if matches!(v, Value::Long(_)) {
        // [1.0.1] long_format writes hex digits in upper case.
        digits.to_ascii_uppercase()
    } else {
        digits
    };
    Ok(Value::from(format!(
        "{}{prefix}{digits}{suffix}",
        if sign { "-" } else { "" }
    )))
}

/// `round(x)` and `round(x, n)`, as `builtin_round` computes it.
pub fn round(args: &[Value], line: u32) -> PyResult<Value> {
    // [1.0.1] getargs "d", then "(di)": that format names any error.
    if args.is_empty() || args.len() > 2 {
        return Err(bad_format("(di)", line));
    }
    let x = args
        .first()
        .and_then(as_float)
        .ok_or_else(|| bad_format("(di)", line))?;
    let n = match args.get(1) {
        None => 0,
        Some(v) => v.as_int().ok_or_else(|| bad_format("(di)", line))?,
    };
    let mut f = 1.0f64;
    let mut i = n;
    while i > 0 {
        f *= 10.0;
        i -= 1;
    }
    let mut i = n;
    while i < 0 {
        f *= 0.1;
        i += 1;
    }
    Ok(Value::Float(if x >= 0.0 {
        (x * f + 0.5).floor() / f
    } else {
        (x * f - 0.5).ceil() / f
    }))
}

// ---------------------------------------------------------------------------
// String formatting (Objects/stringobject.c formatstring)

/// `format % args`: C `printf`-like formatting. A tuple supplies one value
/// per conversion; anything else is the one value.
pub fn format_string(format: &str, args: &Value, line: u32) -> PyResult<Value> {
    use crate::fmt;
    let err = |kind: ErrorKind, m: &str| PyErr::new(kind, m, line);
    let items: Vec<Value> = match args {
        Value::Tuple(t) => t.to_vec(),
        other => vec![other.clone()],
    };
    let single = !matches!(args, Value::Tuple(_));
    let mut next = 0usize;
    let mut take = || -> PyResult<Value> {
        let v = items.get(next).cloned();
        next += 1;
        v.ok_or_else(|| type_error("not enough arguments for format string", line))
    };
    let chars: Vec<char> = format.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        i += 1;
        if c != '%' {
            out.push(c);
            continue;
        }
        let (mut ljust, mut plus, mut blank, mut alt, mut zero) =
            (false, false, false, false, false);
        while i < chars.len() {
            match chars[i] {
                '-' => ljust = true,
                '+' => plus = true,
                ' ' => blank = true,
                '#' => alt = true,
                '0' => zero = true,
                _ => break,
            }
            i += 1;
        }
        let mut width: Option<usize> = None;
        if i < chars.len() && chars[i] == '*' {
            i += 1;
            let w = take()?
                .as_int()
                .ok_or_else(|| type_error("* wants int", line))?;
            width = Some(w.max(0) as usize);
        } else {
            let mut w = None;
            while i < chars.len() && chars[i].is_ascii_digit() {
                let d = chars[i] as usize - '0' as usize;
                w = Some(
                    w.unwrap_or(0usize)
                        .checked_mul(10)
                        .and_then(|x| x.checked_add(d))
                        .ok_or_else(|| err(ErrorKind::ValueError, "width too big"))?,
                );
                i += 1;
            }
            if w.is_some() {
                width = w;
            }
        }
        let mut prec: Option<usize> = None;
        if i < chars.len() && chars[i] == '.' {
            i += 1;
            if i < chars.len() && chars[i] == '*' {
                i += 1;
                let p = take()?
                    .as_int()
                    .ok_or_else(|| type_error("* wants int", line))?;
                prec = Some(p.max(0) as usize);
            } else {
                let mut p = 0usize;
                while i < chars.len() && chars[i].is_ascii_digit() {
                    let d = chars[i] as usize - '0' as usize;
                    p = p
                        .checked_mul(10)
                        .and_then(|x| x.checked_add(d))
                        .ok_or_else(|| err(ErrorKind::ValueError, "prec too big"))?;
                    i += 1;
                }
                prec = Some(p);
            }
        }
        if i < chars.len() && matches!(chars[i], 'h' | 'l' | 'L') {
            i += 1;
        }
        if i >= chars.len() {
            return Err(err(ErrorKind::ValueError, "incomplete format"));
        }
        let conv = chars[i];
        i += 1;
        let mut fill = ' ';
        let mut signed = false;
        let body: String = match conv {
            '%' => "%".to_string(),
            's' => match take()? {
                Value::Str(s) => match prec {
                    Some(p) => s.chars().take(p).collect(),
                    None => s.to_string(),
                },
                _ => return Err(type_error("%s wants string", line)),
            },
            'd' | 'i' | 'u' | 'o' | 'x' | 'X' => {
                let v = take()?;
                let Value::Int(x) = v else {
                    return Err(type_error("int argument required", line));
                };
                let conv = match conv {
                    'i' | 'u' => 'd',
                    c => c,
                };
                signed = conv == 'd';
                if zero {
                    fill = '0';
                }
                fmt::format_int(x, prec.unwrap_or(1), conv, alt)
            }
            'e' | 'E' | 'f' | 'g' | 'G' => {
                let x = as_float(&take()?)
                    .ok_or_else(|| type_error("float argument required", line))?;
                let p = prec.unwrap_or(6).min(50);
                signed = true;
                if zero {
                    fill = '0';
                }
                let conv = if conv == 'f' && x.abs() / 1e25 >= 1e25 {
                    'g'
                } else {
                    conv
                };
                match conv {
                    'e' | 'E' => fmt::format_e(x, p, conv == 'E', alt),
                    'f' => fmt::format_f(x, p, alt),
                    _ => fmt::format_g(x, p, conv == 'G', alt),
                }
            }
            'c' => match take()? {
                Value::Str(s) if crate::len(&s) == 1 => s.to_string(),
                Value::Int(n) => char::from(n as u8).to_string(),
                _ => return Err(type_error("%c requires int or char", line)),
            },
            _ => return Err(err(ErrorKind::ValueError, "unsupported format character")),
        };
        // Sign handling and padding, as formatstring does it.
        let mut text = body;
        let mut sign = String::new();
        if signed {
            if text.starts_with('-') || text.starts_with('+') {
                sign = text[..1].to_string();
                text = text[1..].to_string();
            } else if plus {
                sign = "+".to_string();
            } else if blank {
                sign = " ".to_string();
            }
        }
        let len = text.chars().count();
        let mut w = width.unwrap_or(0).max(len);
        if !sign.is_empty() {
            if fill != ' ' {
                out.push_str(&sign);
            }
            if w > len {
                w -= 1;
            }
        }
        if w > len && !ljust {
            for _ in len..w {
                out.push(fill);
            }
        }
        if !sign.is_empty() && fill == ' ' {
            out.push_str(&sign);
        }
        out.push_str(&text);
        if ljust {
            for _ in len..w {
                out.push(' ');
            }
        }
    }
    let _ = single;
    if next < items.len() {
        return Err(type_error("not all arguments converted", line));
    }
    Ok(Value::from(out))
}

pub fn ord(v: &Value, line: u32) -> PyResult<Value> {
    match v {
        Value::Str(s) => Ok(Value::Int(crate::ord(s, line)?)),
        _ => Err(bad_format("s#", line)),
    }
}

pub fn chr(v: &Value, line: u32) -> PyResult<Value> {
    match v {
        Value::Int(i) => Ok(Value::from(crate::chr(*i, line)?)),
        _ => Err(bad_format("l", line)),
    }
}

/// 1.0.1's `getargs` error for an argument of the wrong type: the message
/// names the format letters the built-in asked for.
pub fn bad_format(format: &str, line: u32) -> PyErr {
    type_error(&format!("bad argument list (format '{format}')"), line)
}

/// `range()` with one to three arguments.
pub fn range(args: &[Value], line: u32) -> PyResult<Value> {
    let ints: Option<Vec<i64>> = args.iter().map(Value::as_int).collect();
    let Some(ints) = ints.filter(|v| (1..=3).contains(&v.len())) else {
        return Err(type_error("range() requires 1-3 int arguments", line));
    };
    let (a, b, c) = match ints.as_slice() {
        [stop] => (0, *stop, 1),
        [start, stop] => (*start, *stop, 1),
        [start, stop, step] => (*start, *stop, *step),
        _ => unreachable!("checked length"),
    };
    let l = crate::range_list(a, b, c, line)?;
    Ok(Value::list(
        l.to_vec().into_iter().map(Value::Int).collect(),
    ))
}

/// The numbers a `for` loop over `range(...)` counts through.
pub fn range_iter(args: &[Value], line: u32) -> PyResult<crate::Range> {
    let ints: Option<Vec<i64>> = args.iter().map(Value::as_int).collect();
    let Some(ints) = ints.filter(|v| (1..=3).contains(&v.len())) else {
        return Err(type_error("range() requires 1-3 int arguments", line));
    };
    match ints.as_slice() {
        [stop] => crate::range(0, *stop, 1, line),
        [start, stop] => crate::range(*start, *stop, 1, line),
        [start, stop, step] => crate::range(*start, *stop, *step, line),
        _ => unreachable!("checked length"),
    }
}

// ---------------------------------------------------------------------------
// String conversion

impl Repr for Value {
    fn repr(&self) -> String {
        match self {
            Value::None => "None".to_string(),
            Value::Int(i) => i.to_string(),
            Value::Long(l) => format!("{l}L"),
            Value::Class(c) => format!(
                "<class {} at {:x}>",
                c.name,
                Rc::as_ptr(c) as *const u8 as usize
            ),
            Value::Instance(i) => format!(
                "<{} instance at {:x}>",
                i.class.name,
                Rc::as_ptr(i) as *const u8 as usize
            ),
            // A lambda has no name (`func_repr`).
            Value::Func(f) if f.name.is_empty() => format!("<anonymous function at {:x}>", f.id),
            Value::Func(f) => format!("<function {} at {:x}>", f.name, f.id),
            Value::Builtin(b) => format!("<built-in function {}>", builtin_c_name(b)),
            Value::Method(m) => format!("<method {}>", m.1.name),
            Value::Type(t) => format!("<type '{t}'>"),
            Value::Module(m) => format!("<module '{m}'>"),
            Value::BoundBuiltin(m) => format!(
                "<built-in method {} of {} object at {:x}>",
                m.1,
                m.0.type_name(),
                m.0.address()
            ),
            Value::File(f) => crate::files::repr(f),
            Value::Regex(r) => format!(
                "<regex object at {:x}>",
                Rc::as_ptr(r) as *const u8 as usize
            ),
            Value::Native(n) => crate::native::repr(n),
            Value::Array(a) => crate::binary::array_repr(a),
            Value::Traceback(t) => {
                format!("<traceback object at {:x}>", Rc::as_ptr(t) as *const u8 as usize)
            }
            Value::Access(a) => crate::access::repr(a),
            Value::IFunc(f) => format!("<function {} at {:x}>", f.name, Rc::as_ptr(f) as *const u8 as usize),
            Value::IMethod(m) => format!("<method {}>", m.1.name),
            Value::Code(c) => format!("<code object at {:x}>", Rc::as_ptr(c) as *const u8 as usize),
            Value::XRange(r) => format!(
                "(range({}, {}, {}) * {})",
                r.start,
                r.start + r.len * r.step,
                r.step,
                r.reps
            ),
            Value::Float(f) => crate::fmt::float_repr(*f),
            Value::Str(s) => crate::repr_str(s),
            Value::List(l) => l.repr(),
            Value::Tuple(t) => {
                let mut out = String::from("(");
                for (i, item) in t.iter().enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    out.push_str(&item.repr());
                }
                if t.len() == 1 {
                    out.push(',');
                }
                out.push(')');
                out
            }
            Value::Dict(d) => {
                let mut out = String::from("{");
                for (i, (k, v)) in d.0.borrow().entries.iter().enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    out.push_str(&k.repr());
                    out.push_str(": ");
                    out.push_str(&v.repr());
                }
                out.push('}');
                out
            }
        }
    }
}

/// What `print` writes for a value that is not a string: its
/// representation, except that 1.0.1's `print` uses an object's own print
/// function, which for an xrange object writes its numbers, also inside
/// lists, tuples and dictionaries.
pub fn print_text(v: &Value) -> String {
    match v {
        Value::XRange(r) => r.print_text(),
        Value::List(l) if l.to_vec().iter().any(has_xrange) => {
            let items: Vec<String> = l.to_vec().iter().map(print_text).collect();
            format!("[{}]", items.join(", "))
        }
        Value::Tuple(t) if t.iter().any(has_xrange) => {
            let items: Vec<String> = t.iter().map(print_text).collect();
            if items.len() == 1 {
                format!("({},)", items[0])
            } else {
                format!("({})", items.join(", "))
            }
        }
        Value::Dict(d) if d.items_vec().iter().any(|(k, v)| has_xrange(k) || has_xrange(v)) => {
            let items: Vec<String> = d
                .items_vec()
                .iter()
                .map(|(k, v)| format!("{}: {}", print_text(k), print_text(v)))
                .collect();
            format!("{{{}}}", items.join(", "))
        }
        other => other.repr(),
    }
}

pub fn has_xrange(v: &Value) -> bool {
    match v {
        Value::XRange(_) => true,
        Value::List(l) => l.to_vec().iter().any(has_xrange),
        Value::Tuple(t) => t.iter().any(has_xrange),
        Value::Dict(d) => d.items_vec().iter().any(|(k, v)| has_xrange(k) || has_xrange(v)),
        _ => false,
    }
}

/// `str(v)`: strings as they are, anything else as its representation.
pub fn to_str(v: &Value) -> String {
    match v {
        Value::Str(s) => s.to_string(),
        other => other.repr(),
    }
}

/// `str(v)` as a value.
pub fn str_value(v: &Value) -> Value {
    match v {
        Value::Str(_) => v.clone(),
        other => Value::from(other.repr()),
    }
}

/// Backquotes.
pub fn repr_value(v: &Value) -> Value {
    Value::from(v.repr())
}

impl crate::Out {
    /// One `print` item of any type: strings raw, the rest as their
    /// representation.
    pub fn item_value(&mut self, v: &Value) {
        match v {
            Value::Str(s) => self.item_str(s),
            other if has_xrange(other) => {
                self.item_repr_text(&print_text(other))
            }
            other => self.item_repr(other),
        }
    }

    /// An expression statement: prints the value unless it is None.
    pub fn expr_value(&mut self, v: &Value) {
        match v {
            Value::None => {}
            Value::Str(s) => self.expr_str(s),
            other if has_xrange(other) => {
                self.expr_repr_text(&print_text(other))
            }
            other => self.expr_repr(other),
        }
    }
}

/// Reads a dynamic local before assignment: 1.0.1 raises `NameError` with
/// the name.
/// How a `try` body ended when it did not raise: generated code runs the
/// body in a closure, and `return`, `break` and `continue` leave it this
/// way.
pub enum Flow {
    Next,
    Return(Value),
    Break,
    Continue,
}

/// `raise exc, value` (`Python/ceval.c`, `RAISE_EXCEPTION`): a tuple stands
/// for its first item, and the exception must be a string.
pub fn raise(exc: &Value, value: Option<Value>, line: u32) -> PyErr {
    let mut exc = exc;
    while let Value::Tuple(t) = exc {
        match t.first() {
            Some(first) => exc = first,
            None => break,
        }
    }
    match exc {
        Value::Str(name) => PyErr {
            name: name.clone(),
            value: match value {
                None | Some(Value::None) => crate::ErrValue::None,
                Some(v) => crate::ErrValue::Value(v),
            },
            line,
            trace: Vec::new(),
        },
        _ => type_error("exceptions must be strings", line),
    }
}

/// Whether `except spec:` catches `err` (`cmp_exception`; a tuple catches
/// any of its items). [profile] D28: names compare by value, where 1.0.1
/// compares string objects by identity.
pub fn exc_matches(err: &PyErr, spec: &Value) -> bool {
    match spec {
        Value::Tuple(items) => items.iter().any(|s| exc_matches(err, s)),
        Value::Str(s) => **s == *err.name,
        _ => false,
    }
}

/// The value that `except E, v:` assigns to `v`.
pub fn exc_value(err: &PyErr) -> Value {
    match &err.value {
        crate::ErrValue::None => Value::None,
        crate::ErrValue::Message(m) => Value::str(m),
        crate::ErrValue::Value(v) => v.clone(),
    }
}

pub fn local(slot: &Option<Value>, name: &str, line: u32) -> PyResult<Value> {
    slot.clone()
        .ok_or_else(|| PyErr::new(ErrorKind::NameError, name, line))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arithmetic_errors_match_1_0_1() {
        let e = add(&Value::Int(1), &Value::str("a"), 3).err().unwrap();
        assert_eq!(e.message(), "number coercion failed");
        let e = add(&Value::str("a"), &Value::Int(1), 3).err().unwrap();
        assert_eq!(e.message(), "illegal argument type for built-in operation");
        let e = sub(&Value::str("a"), &Value::Int(1), 3).err().unwrap();
        assert_eq!(e.message(), "bad operand type(s) for -");
        let e = mul(&Value::str("a"), &Value::str("b"), 3).err().unwrap();
        assert_eq!(e.message(), "can't multiply sequence with non-int");
        assert_eq!(
            mul(&Value::Int(2), &Value::str("ab"), 1).unwrap().repr(),
            "'abab'"
        );
    }

    #[test]
    fn mixed_types_compare_by_type_name() {
        // "int" < "list" < "string" < "tuple"
        assert_eq!(compare(&Value::Int(9), &Value::str("a")), Ordering::Less);
        assert_eq!(
            compare(&Value::str("a"), &Value::list(vec![])),
            Ordering::Greater
        );
        assert_eq!(compare(&Value::None, &Value::Int(0)), Ordering::Less);
    }

    #[test]
    fn reprs() {
        assert_eq!(Value::tuple(vec![Value::Int(1)]).repr(), "(1,)");
        assert_eq!(Value::tuple(vec![]).repr(), "()");
        let d = Dict::from_pairs(
            vec![
                (Value::str("b"), Value::Int(1)),
                (Value::str("a"), Value::None),
            ],
            1,
        )
        .unwrap();
        assert_eq!(Value::Dict(d).repr(), "{'b': 1, 'a': None}");
    }

    #[test]
    fn dict_errors() {
        let d = Dict::new();
        let e = d.get(&Value::str("x"), 4).err().unwrap();
        assert!(e.is(ErrorKind::KeyError));
        assert_eq!(e.message(), "x");
        let e = d.set(Value::list(vec![]), Value::None, 4).err().unwrap();
        assert_eq!(e.message(), "unhashable type");
    }
}
