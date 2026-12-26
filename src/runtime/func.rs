//! Built-ins that call functions (0.6.0): `map`, `filter`, `reduce` and
//! `apply` (`Python/bltinmodule.c`), and calls of built-in functions used as
//! values (`call_builtin` in `Python/ceval.c`).
//!
//! Calling a function value needs the generated program (its functions are
//! dispatched by index), so each of these takes a `call` closure from the
//! generated code.

use crate::value::{self, Value};
use crate::{ErrorKind, PyErr, PyResult};

/// How generated code calls a function value with an argument list.
pub type Call<'a> = dyn FnMut(&Value, Vec<Value>) -> PyResult<Value> + 'a;

fn type_error(message: &str, line: u32) -> PyErr {
    PyErr::new(ErrorKind::TypeError, message, line)
}

/// The length and items of a sequence (list, tuple or string), or `None`
/// for anything else.
fn items(v: &Value) -> Option<Vec<Value>> {
    match v {
        Value::List(l) => Some(l.to_vec()),
        Value::Tuple(t) => Some(t.to_vec()),
        Value::Str(s) => Some(crate::str_items(s).map(Value::from).collect()),
        Value::XRange(_) | Value::Array(_) => {
            let mut out = Vec::new();
            let mut i = 0;
            while let Ok(Some(x)) = value::loop_item(v, i, 0) {
                out.push(x);
                i += 1;
            }
            Some(out)
        }
        _ => None,
    }
}

/// `map(f, s1, ..., sn)`: a list as long as the longest sequence; shorter
/// ones give None. With `f` None, the items themselves (a tuple of them for
/// two sequences or more).
pub fn map(args: &[Value], call: &mut Call<'_>, line: u32) -> PyResult<Value> {
    if args.len() < 2 {
        return Err(type_error("map() requires at least two args", line));
    }
    let f = &args[0];
    let mut seqs = Vec::new();
    for (i, a) in args[1..].iter().enumerate() {
        match items(a) {
            Some(v) => seqs.push(v),
            None => {
                return Err(type_error(
                    &format!("argument {} to map() must be a sequence object", i + 2),
                    line,
                ));
            }
        }
    }
    let len = seqs.iter().map(Vec::len).max().unwrap_or(0);
    let mut out = Vec::with_capacity(len);
    for i in 0..len {
        let mut arglist: Vec<Value> = seqs
            .iter()
            .map(|s| s.get(i).cloned().unwrap_or(Value::None))
            .collect();
        let item = match f {
            Value::None if arglist.len() == 1 => arglist.pop().expect("one item"),
            Value::None => Value::tuple(arglist),
            _ => call(f, arglist)?,
        };
        out.push(item);
    }
    Ok(Value::list(out))
}

/// `filter(f, s)`: the items for which `f(item)` is true (the item itself
/// with `f` None), as a string for a string, a tuple for a tuple, and a
/// list otherwise.
pub fn filter(f: &Value, seq: &Value, call: &mut Call<'_>, line: u32) -> PyResult<Value> {
    let Some(all) = items(seq) else {
        return Err(type_error(
            "argument 2 to filter() must be a sequence type",
            line,
        ));
    };
    let mut kept = Vec::new();
    for item in all {
        let good = match f {
            Value::None => item.truth(),
            _ => call(f, vec![item.clone()])?.truth(),
        };
        if good {
            kept.push(item);
        }
    }
    Ok(match seq {
        Value::Str(_) => {
            let mut s = String::new();
            for k in &kept {
                if let Value::Str(c) = k {
                    s.push_str(c);
                }
            }
            Value::from(s)
        }
        Value::Tuple(_) => Value::tuple(kept),
        _ => Value::list(kept),
    })
}

/// `reduce(f, s)` or `reduce(f, s, initial)`.
pub fn reduce(args: &[Value], call: &mut Call<'_>, line: u32) -> PyResult<Value> {
    if !(2..=3).contains(&args.len()) {
        return Err(type_error("reduce() requires 2 or 3 args", line));
    }
    let f = &args[0];
    let Some(all) = items(&args[1]) else {
        return Err(type_error(
            "2nd argument to reduce() must be a sequence object",
            line,
        ));
    };
    let mut rest = all.into_iter();
    let mut result = match args.get(2) {
        Some(initial) => initial.clone(),
        None => match rest.next() {
            Some(first) => first,
            None => {
                return Err(type_error(
                    "reduce of empty sequence with no initial value",
                    line,
                ));
            }
        },
    };
    for item in rest {
        result = call(f, vec![result, item])?;
    }
    Ok(result)
}

/// `apply(f, args)`: calls `f` with the items of the tuple `args`.
pub fn apply(f: &Value, args: &Value, call: &mut Call<'_>, line: u32) -> PyResult<Value> {
    match args {
        Value::Tuple(t) => call(f, t.to_vec()),
        _ => match f {
            // A built-in gets the argument as it is (`call_builtin`).
            Value::Builtin(_) => call(f, vec![args.clone()]),
            _ => Err(value::bad_argument_list(line)),
        },
    }
}

/// Calls a built-in function used as a value. As in 1.0.1's
/// `call_builtin`, a built-in that takes one argument gets the argument
/// list itself when there is more than one, so `map(len, a, b)` measures
/// the pairs.
pub fn call_builtin(name: &str, args: Vec<Value>, line: u32) -> PyResult<Value> {
    // `__builtin__.len` is `len` (0.12.0).
    let name = name.strip_prefix("__builtin__.").unwrap_or(name);
    // A code object (0.14.0), made by the runtime's parser.
    if name == "compile" {
        return crate::interp::compile(&args, line);
    }
    if name.contains('.') {
        return crate::modules::call(name, &args, line);
    }
    match name {
        "range" => return value::range(&args, line),
        "xrange" => return value::xrange(&args, line),
        "round" => return value::round(&args, line),
        "divmod" | "pow" => {
            if args.len() != 2 {
                return Err(value::bad_format("(OO)", line));
            }
            return if name == "divmod" {
                value::divmod(&args[0], &args[1], line)
            } else {
                value::pow(&args[0], &args[1], line)
            };
        }
        "open" => {
            return match args.as_slice() {
                [n, m] => crate::os::open(n, m, line),
                _ => Err(value::bad_argument(line)),
            };
        }
        "getattr" => return value::builtin_getattr(&args, line),
        "hasattr" => return value::builtin_hasattr(&args, line),
        "setattr" => return value::builtin_setattr(&args, line),
        "dir" if args.is_empty() => {
            return Err(type_error(
                "dir() without an argument must be called directly",
                line,
            ));
        }
        "raw_input" => {
            return match args.as_slice() {
                [] => crate::os::raw_input(None, line),
                [p] => crate::os::raw_input(Some(p), line),
                _ => crate::os::raw_input(Some(&Value::tuple(args.clone())), line),
            };
        }
        _ => {}
    }
    // [1.0.1] a built-in gets one object: no argument (C's NULL), the one
    // argument, or a tuple of several. Each built-in has its own message
    // for no argument.
    let arg = match args.len() {
        0 => {
            return Err(match name {
                "chr" => value::bad_format("l", line),
                "ord" => value::bad_format("s#", line),
                "hash" | "id" => value::bad_format("O", line),
                "cmp" | "coerce" => value::bad_format("(OO)", line),
                "len" => type_error("len() without argument", line),
                "type" => type_error("type() requires an argument", line),
                "min" | "max" => type_error("min() or max() without argument", line),
                "abs" => type_error("abs() requires numeric argument", line),
                "float" | "int" | "long" | "hex" | "oct" => type_error(
                    &format!("{name}() argument can't be converted to {name}"),
                    line,
                ),
                _ => value::bad_argument(line),
            });
        }
        1 => args.into_iter().next().expect("one argument"),
        _ => Value::tuple(args),
    };
    match name {
        "len" => value::len(&arg, line),
        "abs" => value::abs(&arg, line),
        "str" => Ok(value::str_value(&arg)),
        "ord" => value::ord(&arg, line),
        "chr" => value::chr(&arg, line),
        "float" => value::float(&arg, line),
        "int" => value::int(&arg, line),
        "long" => value::long(&arg, line),
        "hex" => value::hex_oct(&arg, 16, line),
        "oct" => value::hex_oct(&arg, 8, line),
        "dir" => value::dir(&arg, line),
        "type" => Ok(value::type_of(&arg)),
        "min" => value::min_max(&arg, -1, line),
        "max" => value::min_max(&arg, 1, line),
        "repr" => Ok(Value::from(crate::Repr::repr(&arg))),
        "hash" => value::hash(&arg, line),
        "id" => value::id(&arg, line),
        "cmp" | "coerce" => match &arg {
            Value::Tuple(t) if t.len() == 2 => {
                if name == "cmp" {
                    Ok(value::cmp(&t[0], &t[1]))
                } else {
                    value::coerce_pair(&t[0], &t[1], line)
                }
            }
            _ => Err(value::bad_format("(OO)", line)),
        },
        _ => Err(type_error("call of non-function", line)),
    }
}

/// `list.sort(f)`: sorts in place with a comparison function that returns
/// a negative int, zero or a positive int (`listsort` and `cmp` in
/// `Objects/listobject.c`). The first error stops the sort.
pub fn sort(list: &crate::List<Value>, f: &Value, call: &mut Call<'_>, line: u32) -> PyResult<()> {
    let items = list.to_vec();
    if items.len() <= 1 {
        return Ok(());
    }
    let mut compare = |a: &Value, b: &Value| -> PyResult<i64> {
        match call(f, vec![a.clone(), b.clone()])? {
            Value::Int(i) => Ok(i.signum()),
            _ => Err(type_error("comparison function should return int", line)),
        }
    };
    let sorted = merge_sort(items, &mut compare)?;
    list.replace_all(sorted);
    Ok(())
}

/// A stable merge sort whose comparison can fail.
fn merge_sort(
    mut v: Vec<Value>,
    compare: &mut dyn FnMut(&Value, &Value) -> PyResult<i64>,
) -> PyResult<Vec<Value>> {
    if v.len() <= 1 {
        return Ok(v);
    }
    let right = v.split_off(v.len() / 2);
    let left = merge_sort(v, compare)?;
    let right = merge_sort(right, compare)?;
    let mut out = Vec::with_capacity(left.len() + right.len());
    let mut l = left.into_iter().peekable();
    let mut r = right.into_iter().peekable();
    loop {
        match (l.peek(), r.peek()) {
            (Some(a), Some(b)) => {
                if compare(b, a)? < 0 {
                    out.push(r.next().expect("peeked"));
                } else {
                    out.push(l.next().expect("peeked"));
                }
            }
            (Some(_), None) => out.extend(l.by_ref()),
            (None, Some(_)) => out.extend(r.by_ref()),
            (None, None) => break,
        }
    }
    Ok(out)
}
