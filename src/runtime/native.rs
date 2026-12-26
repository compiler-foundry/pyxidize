//! Objects of 1.0.1's C modules (0.15.0, D56): an `md5` object, a socket,
//! a rotor. Each kind implements [`NativeObj`]; the value runtime handles
//! them all through `Value::Native`, as 1.0.1's `typeobject` does.

use std::any::Any;
use std::rc::Rc;

use crate::value::Value;
use crate::PyResult;

/// One kind of object of a C module.
pub trait NativeObj: Any {
    /// 1.0.1's `tp_name`: what `type(x)` and the default repr show.
    fn type_name(&self) -> &'static str;
    /// The names of its methods (`findmethod`'s table).
    fn methods(&self) -> &'static [&'static str];
    /// Calls one of [`NativeObj::methods`] on `me`, which is this object.
    fn call_method(&self, me: &Native, name: &str, args: &[Value], line: u32) -> PyResult<Value>;
    /// A data attribute, where the kind has any.
    fn getattr(&self, _name: &str, _line: u32) -> Option<PyResult<Value>> {
        None
    }
    /// Its repr, when not 1.0.1's default `<name object at addr>`.
    fn repr(&self) -> Option<String> {
        None
    }
    /// `len(x)`, for a kind with `mp_length` (a dbm database).
    fn length(&self, _line: u32) -> Option<PyResult<i64>> {
        None
    }
    /// `x[key]`, for a kind with `mp_subscript`.
    fn getitem(&self, _key: &Value, _line: u32) -> Option<PyResult<Value>> {
        None
    }
    /// `x[key] = value`, or `del x[key]` when `value` is `None`, for a
    /// kind with `mp_ass_subscript`.
    fn setitem(&self, _key: &Value, _value: Option<Value>, _line: u32) -> Option<PyResult<()>> {
        None
    }
    /// A number kind (`tp_as_number`): arithmetic, comparison and the
    /// conversions go through the methods below.
    fn is_number(&self) -> bool {
        false
    }
    /// For a number kind (`tp_as_number`, an mpz): the two operands after
    /// 1.0.1's `nb_coerce`, which this object gives when it is `me`.
    fn coerce(&self, _me: &Value, _other: &Value, _line: u32) -> Option<PyResult<(Value, Value)>> {
        None
    }
    /// A binary operation (`+ - * / % divmod pow << >> & ^ |`) on two
    /// objects of this kind, `me` and `other`.
    fn binary(&self, _op: &str, _other: &Value, _line: u32) -> Option<PyResult<Value>> {
        None
    }
    /// A unary operation: `neg`, `pos`, `abs`, `invert`, `int`, `long`,
    /// `float`, `oct`, `hex`.
    fn unary(&self, _op: &str, _line: u32) -> Option<PyResult<Value>> {
        None
    }
    /// `nb_nonzero`, where the kind has one.
    fn nonzero(&self) -> Option<bool> {
        None
    }
    /// `tp_compare` with another object of this kind.
    fn compare(&self, _other: &Value) -> Option<std::cmp::Ordering> {
        None
    }
    fn as_any(&self) -> &dyn Any;
}

pub type Native = Rc<dyn NativeObj>;

/// The object's address, as `id()` and reprs show it.
pub fn address(n: &Native) -> usize {
    Rc::as_ptr(n) as *const () as usize
}

pub fn repr(n: &Native) -> String {
    n.repr()
        .unwrap_or_else(|| format!("<{} object at {:x}>", n.type_name(), address(n)))
}

/// The object as the kind `T`, for a module function that takes one.
pub fn downcast<T: 'static>(v: &Value) -> Option<&T> {
    match v {
        Value::Native(n) => n.as_any().downcast_ref::<T>(),
        _ => None,
    }
}
