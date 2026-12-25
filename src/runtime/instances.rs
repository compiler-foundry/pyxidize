//! Operator methods of class instances (0.10.0, decision D47), after
//! 1.0.1's `Objects/classobject.c` and the operator functions of
//! `Python/ceval.c`.
//!
//! Each function here takes the place of the plain operation in programs
//! that define classes: when no operand is an instance it does exactly what
//! the plain operation does, and otherwise it calls the instance's method,
//! such as `__add__` or `__cmp__`, through `call`, which the generated code
//! supplies (it can run the program's own functions).

use std::cmp::Ordering;

use crate::func::Call;
use crate::value::{self as pv, Value};
use crate::{ErrorKind, PyErr, PyResult};

fn is_inst(v: &Value) -> bool {
    matches!(v, Value::Instance(_))
}

/// `instance_getattr`: the method bound to the instance, or `None`.
fn method(v: &Value, name: &str) -> Option<Value> {
    if is_inst(v) {
        pv::getattr(v, name, 0).ok()
    } else {
        None
    }
}

/// Calls `v.name(args)`; a missing method is 1.0.1's `AttributeError`.
fn call_method(
    v: &Value,
    name: &str,
    args: Vec<Value>,
    call: &mut Call<'_>,
    line: u32,
) -> PyResult<Value> {
    let m = pv::getattr(v, name, line)?;
    call(&m, args)
}

fn int_result(v: &Value, what: &str, line: u32) -> PyResult<i64> {
    match v {
        Value::Int(i) => Ok(*i),
        _ => Err(PyErr::new(
            ErrorKind::TypeError,
            &format!("{what} should return an int"),
            line,
        )),
    }
}

/// `coerce` in `bltinmodule.c`, for operands where one is an instance:
/// the left operand's `__coerce__`, then the right one's. `None` when
/// neither converts them.
fn coerce(
    a: &Value,
    b: &Value,
    call: &mut Call<'_>,
    line: u32,
) -> PyResult<Option<(Value, Value)>> {
    fn try_one(
        v: &Value,
        w: &Value,
        call: &mut Call<'_>,
        line: u32,
    ) -> PyResult<Option<(Value, Value)>> {
        let Some(f) = method(v, "__coerce__") else {
            return Ok(None);
        };
        let res = call(&f, vec![w.clone()])?;
        match &res {
            Value::None => Ok(None),
            Value::Tuple(t)
                if t.len() == 2
                    && std::mem::discriminant(&t[0]) == std::mem::discriminant(&t[1])
                    && (is_inst(&t[0])
                        || matches!(t[0], Value::Int(_) | Value::Long(_) | Value::Float(_))) =>
            {
                Ok(Some((t[0].clone(), t[1].clone())))
            }
            _ => Err(PyErr::new(
                ErrorKind::TypeError,
                "bad __coerce__ result",
                line,
            )),
        }
    }
    if let Some((x, y)) = try_one(a, b, call, line)? {
        return Ok(Some((x, y)));
    }
    if let Some((y, x)) = try_one(b, a, call, line)? {
        return Ok(Some((x, y)));
    }
    Ok(None)
}

/// The method name of a binary operator.
fn method_name(op: &str) -> &'static str {
    match op {
        "add" => "__add__",
        "sub" => "__sub__",
        "mul" => "__mul__",
        "div" => "__div__",
        "rem" => "__mod__",
        "divmod" => "__divmod__",
        "pow" => "__pow__",
        "&" => "__and__",
        "|" => "__or__",
        "^" => "__xor__",
        "<<" => "__lshift__",
        _ => "__rshift__",
    }
}

fn plain(op: &str, a: &Value, b: &Value, line: u32) -> PyResult<Value> {
    match op {
        "add" => pv::add(a, b, line),
        "sub" => pv::sub(a, b, line),
        "mul" => pv::mul(a, b, line),
        "div" => pv::div(a, b, line),
        "rem" => pv::rem(a, b, line),
        "divmod" => pv::divmod(a, b, line),
        "pow" => pv::pow(a, b, line),
        bit => pv::bitop(bit, a, b, line),
    }
}

/// A binary operator: `add`, `sub`, `mul`, `div`, `rem`, `divmod`, `pow`,
/// `&`, `|`, `^`, `<<` or `>>`.
pub fn binop(op: &str, a: &Value, b: &Value, call: &mut Call<'_>, line: u32) -> PyResult<Value> {
    if !is_inst(a) && !is_inst(b) {
        return plain(op, a, b, line);
    }
    match op {
        // `add` uses the sequence protocol first (`instance_concat`), and
        // `mul` passes an instance's other operand uncoerced: no coercion
        // when the instance is on the left.
        "add" | "mul" if is_inst(a) => {
            return call_method(a, method_name(op), vec![b.clone()], call, line);
        }
        // `n * seq` swaps the operands when the left one is not an
        // instance.
        "mul" if matches!(a, Value::Str(_) | Value::List(_) | Value::Tuple(_)) => {
            return pv::mul(a, b, line);
        }
        "mul" => {
            return call_method(b, "__mul__", vec![a.clone()], call, line);
        }
        "rem" if matches!(a, Value::Str(_)) => return pv::rem(a, b, line),
        _ => {}
    }
    if op == "add" {
        // A sequence on the left concatenates; a number coerces.
        if matches!(a, Value::Str(_) | Value::List(_) | Value::Tuple(_)) {
            return pv::add(a, b, line);
        }
    }
    let Some((x, y)) = coerce(a, b, call, line)? else {
        if !a.is_number_like() {
            return Err(PyErr::new(
                ErrorKind::TypeError,
                &format!("bad operand type(s) for {}", symbol(op)),
                line,
            ));
        }
        return Err(PyErr::new(
            ErrorKind::TypeError,
            "number coercion failed",
            line,
        ));
    };
    if is_inst(&x) {
        call_method(&x, method_name(op), vec![y], call, line)
    } else {
        plain(op, &x, &y, line)
    }
}

fn symbol(op: &str) -> &str {
    match op {
        "add" => "+",
        "sub" => "-",
        "mul" => "*",
        "div" => "/",
        "rem" => "%",
        "divmod" => "divmod()",
        "pow" => "pow()",
        other => other,
    }
}

/// A unary operation: `neg`, `pos`, `abs`, `invert`, `int`, `long`,
/// `float`, `hex` or `oct`.
pub fn unop(op: &str, v: &Value, call: &mut Call<'_>, line: u32) -> PyResult<Value> {
    if !is_inst(v) {
        return match op {
            "neg" => pv::neg(v, line),
            "pos" => pv::pos(v, line),
            "abs" => pv::abs(v, line),
            "invert" => pv::invert(v, line),
            "int" => pv::int(v, line),
            "long" => pv::long(v, line),
            "float" => pv::float(v, line),
            "hex" => pv::hex_oct(v, 16, line),
            _ => pv::hex_oct(v, 8, line),
        };
    }
    let name = format!("__{op}__");
    call_method(v, &name, Vec::new(), call, line)
}

/// `cmpobject`: an instance's `__cmp__` (an error or a result that is
/// not an int counts as equal, as in 1.0.1), otherwise as for any value.
pub fn compare(a: &Value, b: &Value, call: &mut Call<'_>, line: u32) -> PyResult<Ordering> {
    if !is_inst(a) && !is_inst(b) {
        return Ok(pv::compare(a, b));
    }
    if is_inst(a) && is_inst(b) {
        if let Value::Instance(x) = a
            && let Value::Instance(y) = b
            && std::rc::Rc::ptr_eq(x, y)
        {
            return Ok(Ordering::Equal);
        }
        return Ok(instance_compare(a, b, call));
    }
    // An instance and another value: coerce when both are numbers.
    let other = if is_inst(a) { b } else { a };
    if other.is_number_like()
        && let Ok(Some((x, y))) = coerce(a, b, call, line)
    {
        return if is_inst(&x) {
            Ok(instance_compare(&x, &y, call))
        } else {
            Ok(pv::compare(&x, &y))
        };
    }
    Ok(a.type_name().cmp(b.type_name()))
}

fn instance_compare(a: &Value, b: &Value, call: &mut Call<'_>) -> Ordering {
    match method(a, "__cmp__") {
        None => a.address().cmp(&b.address()),
        Some(f) => match call(&f, vec![b.clone()]) {
            Ok(Value::Int(i)) => i.cmp(&0),
            _ => Ordering::Equal,
        },
    }
}

/// `<`, `<=`, `==`, `!=`, `>` or `>=`, by `compare`.
pub fn cmp_op(op: &str, a: &Value, b: &Value, call: &mut Call<'_>, line: u32) -> PyResult<bool> {
    let o = compare(a, b, call, line)?;
    Ok(match op {
        "<" => o == Ordering::Less,
        "<=" => o != Ordering::Greater,
        "==" => o == Ordering::Equal,
        "!=" => o != Ordering::Equal,
        ">" => o == Ordering::Greater,
        _ => o != Ordering::Less,
    })
}

/// `testbool`: `__nonzero__`, then `__len__`, else true.
pub fn truth(v: &Value, call: &mut Call<'_>, line: u32) -> PyResult<bool> {
    if !is_inst(v) {
        return Ok(v.truth());
    }
    let (f, what) = match method(v, "__nonzero__") {
        Some(f) => (f, "__nonzero__"),
        None => match method(v, "__len__") {
            Some(f) => (f, "__len__()"),
            None => return Ok(true),
        },
    };
    let r = call(&f, Vec::new())?;
    let n = int_result(&r, what, line)?;
    if n < 0 {
        return Err(PyErr::new(
            ErrorKind::ValueError,
            &format!("{what} should return >= 0"),
            line,
        ));
    }
    Ok(n > 0)
}

/// `instance_length`: `__len__`, an int of at least 0.
fn length(v: &Value, call: &mut Call<'_>, line: u32) -> PyResult<i64> {
    let r = call_method(v, "__len__", Vec::new(), call, line)?;
    let n = int_result(&r, "__len__()", line)?;
    if n < 0 {
        return Err(PyErr::new(
            ErrorKind::ValueError,
            "__len__() should return >= 0",
            line,
        ));
    }
    Ok(n)
}

/// `len(v)`.
pub fn len(v: &Value, call: &mut Call<'_>, line: u32) -> PyResult<Value> {
    if !is_inst(v) {
        return pv::len(v, line);
    }
    Ok(Value::Int(length(v, call, line)?))
}

/// `v[key]`: `__getitem__`.
pub fn getitem(v: &Value, key: &Value, call: &mut Call<'_>, line: u32) -> PyResult<Value> {
    if !is_inst(v) {
        return pv::getitem(v, key, line);
    }
    call_method(v, "__getitem__", vec![key.clone()], call, line)
}

/// `v[key] = value`: `__setitem__`.
pub fn setitem(
    v: &Value,
    key: &Value,
    value: Value,
    call: &mut Call<'_>,
    line: u32,
) -> PyResult<()> {
    if !is_inst(v) {
        return pv::setitem(v, key, value, line);
    }
    call_method(v, "__setitem__", vec![key.clone(), value], call, line).map(|_| ())
}

/// `del v[key]`: `__delitem__`.
pub fn delitem(v: &Value, key: &Value, call: &mut Call<'_>, line: u32) -> PyResult<()> {
    if !is_inst(v) {
        return pv::delitem(v, key, line);
    }
    call_method(v, "__delitem__", vec![key.clone()], call, line).map(|_| ())
}

/// The bounds of `v[lo:hi]` on an instance (`apply_slice`,
/// `slice_index`): missing ones are 0 and `len(v)`; a negative one has
/// `len(v)` added.
fn bounds(
    v: &Value,
    lo: Option<&Value>,
    hi: Option<&Value>,
    call: &mut Call<'_>,
    line: u32,
) -> PyResult<(Value, Value)> {
    let n = length(v, call, line)?;
    let index = |b: Option<&Value>, default: i64| -> PyResult<i64> {
        match b {
            None => Ok(default),
            Some(Value::Int(i)) => Ok(if *i < 0 { i + n } else { *i }),
            Some(_) => Err(PyErr::new(
                ErrorKind::TypeError,
                "slice index must be int",
                line,
            )),
        }
    };
    Ok((Value::Int(index(lo, 0)?), Value::Int(index(hi, n)?)))
}

/// `v[lo:hi]`: `__getslice__(lo, hi)`.
pub fn getslice(
    v: &Value,
    lo: Option<&Value>,
    hi: Option<&Value>,
    call: &mut Call<'_>,
    line: u32,
) -> PyResult<Value> {
    if !is_inst(v) {
        return pv::getslice(v, lo, hi, line);
    }
    let (i, j) = bounds(v, lo, hi, call, line)?;
    call_method(v, "__getslice__", vec![i, j], call, line)
}

/// `v[lo:hi] = value`: `__setslice__(lo, hi, value)`.
pub fn setslice(
    v: &Value,
    lo: Option<&Value>,
    hi: Option<&Value>,
    value: &Value,
    call: &mut Call<'_>,
    line: u32,
) -> PyResult<()> {
    if !is_inst(v) {
        return pv::setslice(v, lo, hi, value, line);
    }
    let (i, j) = bounds(v, lo, hi, call, line)?;
    call_method(v, "__setslice__", vec![i, j, value.clone()], call, line).map(|_| ())
}

/// `del v[lo:hi]`: `__delslice__(lo, hi)`.
pub fn delslice(
    v: &Value,
    lo: Option<&Value>,
    hi: Option<&Value>,
    call: &mut Call<'_>,
    line: u32,
) -> PyResult<()> {
    if !is_inst(v) {
        return pv::delslice(v, lo, hi, line);
    }
    let (i, j) = bounds(v, lo, hi, call, line)?;
    call_method(v, "__delslice__", vec![i, j], call, line).map(|_| ())
}

/// The item a `for` loop reads at index `i` (`loop_subscript`): for an
/// instance, `__len__` decides the end and `__getitem__(i)` gives the item.
pub fn loop_item(v: &Value, i: usize, call: &mut Call<'_>, line: u32) -> PyResult<Option<Value>> {
    if !is_inst(v) {
        return pv::loop_item(v, i, line);
    }
    if i as i64 >= length(v, call, line)? {
        return Ok(None);
    }
    call_method(v, "__getitem__", vec![Value::Int(i as i64)], call, line).map(Some)
}

/// `item in seq` (`cmp_member`), comparing with `compare`.
pub fn contains(item: &Value, seq: &Value, call: &mut Call<'_>, line: u32) -> PyResult<bool> {
    if !is_inst(item) && !is_inst(seq) {
        return pv::contains(item, seq, line);
    }
    if is_inst(seq) {
        let n = length(seq, call, line)?;
        for i in 0..n {
            let x = call_method(seq, "__getitem__", vec![Value::Int(i)], call, line)?;
            if compare(item, &x, call, line)? == Ordering::Equal {
                return Ok(true);
            }
        }
        return Ok(false);
    }
    if matches!(seq, Value::Str(_)) {
        return pv::contains(item, seq, line);
    }
    let mut i = 0;
    while let Some(x) = pv::loop_item(seq, i, line)? {
        if compare(item, &x, call, line)? == Ordering::Equal {
            return Ok(true);
        }
        i += 1;
    }
    Ok(false)
}

/// `hash(v)` (`instance_hash`): `__hash__`; a class with `__cmp__` but no
/// `__hash__` is unhashable; otherwise the address.
pub fn hash(v: &Value, call: &mut Call<'_>, line: u32) -> PyResult<Value> {
    if !is_inst(v) {
        return pv::hash(v, line);
    }
    match method(v, "__hash__") {
        Some(f) => {
            let r = call(&f, Vec::new())?;
            let h = int_result(&r, "__hash__()", line)?;
            Ok(Value::Int(if h == -1 { -2 } else { h }))
        }
        None if method(v, "__cmp__").is_some() => Err(PyErr::new(
            ErrorKind::TypeError,
            "unhashable instance",
            line,
        )),
        None => pv::hash(v, line),
    }
}

/// `list.sort()` with no comparison function, comparing with `compare`
/// so that instances' `__cmp__` decides their order.
pub fn sort(list: &crate::List<Value>, call: &mut Call<'_>, line: u32) -> PyResult<Value> {
    let mut items = list.to_vec();
    items.sort_by(|a, b| compare(a, b, call, line).unwrap_or(Ordering::Equal));
    list.set_slice(None, None, &crate::List::from_vec(items));
    Ok(Value::None)
}

/// `cmp(a, b)`.
pub fn cmp(a: &Value, b: &Value, call: &mut Call<'_>, line: u32) -> PyResult<Value> {
    Ok(Value::Int(match compare(a, b, call, line)? {
        Ordering::Less => -1,
        Ordering::Equal => 0,
        Ordering::Greater => 1,
    }))
}

/// `min` and `max` (`min_max`), comparing with `compare`.
pub fn min_max(arg: &Value, sign: i32, call: &mut Call<'_>, line: u32) -> PyResult<Value> {
    let mut items = Vec::new();
    if is_inst(arg) {
        let n = length(arg, call, line)?;
        for i in 0..n {
            items.push(call_method(
                arg,
                "__getitem__",
                vec![Value::Int(i)],
                call,
                line,
            )?);
        }
    } else {
        if !arg.is_sequence_like() {
            return Err(PyErr::new(
                ErrorKind::TypeError,
                "min() or max() of non-sequence",
                line,
            ));
        }
        let mut i = 0;
        while let Some(x) = pv::loop_item(arg, i, line)? {
            items.push(x);
            i += 1;
        }
    }
    let mut it = items.into_iter();
    let Some(mut w) = it.next() else {
        return Err(PyErr::new(
            ErrorKind::ValueError,
            "min() or max() of empty sequence",
            line,
        ));
    };
    for x in it {
        let o = compare(&x, &w, call, line)?;
        let c = match o {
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
