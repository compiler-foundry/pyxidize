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

use crate::{ErrorKind, List, PyErr, PyResult, Repr};

/// A Python 1.0.1 value.
#[derive(Clone)]
pub enum Value {
    None,
    Int(i64),
    /// A byte string (decision D22: characters 0-255 stand for bytes).
    Str(Rc<str>),
    /// A shared, mutable list.
    List(List<Value>),
    Tuple(Rc<[Value]>),
    /// A shared, mutable dictionary that keeps insertion order (D19).
    Dict(Dict),
}

fn type_error(message: &str, line: u32) -> PyErr {
    PyErr::new(ErrorKind::TypeError, message, line)
}

fn bad_argument(line: u32) -> PyErr {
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

    /// The type's name as 1.0.1 spells it (`tp_name`); different types
    /// compare by these names.
    pub fn type_name(&self) -> &'static str {
        match self {
            Value::None => "None",
            Value::Int(_) => "int",
            Value::Str(_) => "string",
            Value::List(_) => "list",
            Value::Tuple(_) => "tuple",
            Value::Dict(_) => "dictionary",
        }
    }

    /// Truth: `None`, `0` and empty sequences and dictionaries are false.
    pub fn truth(&self) -> bool {
        match self {
            Value::None => false,
            Value::Int(i) => *i != 0,
            Value::Str(s) => !s.is_empty(),
            Value::List(l) => !l.is_empty(),
            Value::Tuple(t) => !t.is_empty(),
            Value::Dict(d) => !d.is_empty(),
        }
    }

    fn is_number(&self) -> bool {
        matches!(self, Value::Int(_))
    }

    fn is_sequence(&self) -> bool {
        matches!(self, Value::Str(_) | Value::List(_) | Value::Tuple(_))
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

pub fn add(a: &Value, b: &Value, line: u32) -> PyResult<Value> {
    match (a, b) {
        (Value::Str(x), Value::Str(y)) => Ok(Value::from(crate::concat(x, y))),
        (Value::List(x), Value::List(y)) => Ok(Value::List(x.concat(y))),
        (Value::Tuple(x), Value::Tuple(y)) => {
            let mut v = x.to_vec();
            v.extend(y.iter().cloned());
            Ok(Value::tuple(v))
        }
        (Value::Str(_) | Value::List(_) | Value::Tuple(_), _) => Err(bad_argument(line)),
        (Value::Int(x), Value::Int(y)) => Ok(Value::Int(crate::add(*x, *y, line)?)),
        (Value::Int(_), _) => Err(coercion_failed(line)),
        _ => Err(type_error("bad operand type(s) for +", line)),
    }
}

fn numeric(
    a: &Value,
    b: &Value,
    symbol: &str,
    line: u32,
    f: fn(i64, i64, u32) -> PyResult<i64>,
) -> PyResult<Value> {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => Ok(Value::Int(f(*x, *y, line)?)),
        (Value::Int(_), _) => Err(coercion_failed(line)),
        _ => Err(type_error(
            &format!("bad operand type(s) for {symbol}"),
            line,
        )),
    }
}

pub fn sub(a: &Value, b: &Value, line: u32) -> PyResult<Value> {
    numeric(a, b, "-", line, crate::sub)
}

pub fn div(a: &Value, b: &Value, line: u32) -> PyResult<Value> {
    numeric(a, b, "/", line, crate::div)
}

pub fn rem(a: &Value, b: &Value, line: u32) -> PyResult<Value> {
    if let Value::Str(_) = a {
        // [profile] `%` string formatting arrives in pyxidize 0.4.0.
        return Err(type_error(
            "string formatting with % is not supported yet (pyxidize 0.4.0)",
            line,
        ));
    }
    numeric(a, b, "%", line, crate::rem)
}

pub fn mul(a: &Value, b: &Value, line: u32) -> PyResult<Value> {
    // number * sequence: 1.0.1 swaps the operands.
    let (seq, count) = if a.is_number() && b.is_sequence() {
        (b, a)
    } else {
        (a, b)
    };
    match (seq, count) {
        (Value::Int(x), Value::Int(y)) => Ok(Value::Int(crate::mul(*x, *y, line)?)),
        (Value::Int(_), _) => Err(coercion_failed(line)),
        (Value::Str(_) | Value::List(_) | Value::Tuple(_), other) => {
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
                _ => unreachable!("matched a sequence"),
            }
        }
        _ => Err(type_error("bad operand type(s) for *", line)),
    }
}

pub fn neg(a: &Value, line: u32) -> PyResult<Value> {
    match a {
        Value::Int(i) => Ok(Value::Int(crate::neg(*i, line)?)),
        _ => Err(type_error("bad operand type(s) for unary -", line)),
    }
}

pub fn pos(a: &Value, line: u32) -> PyResult<Value> {
    match a {
        Value::Int(_) => Ok(a.clone()),
        _ => Err(type_error("bad operand type(s) for unary +", line)),
    }
}

// ---------------------------------------------------------------------------
// Comparison (object.c cmpobject)

/// 1.0.1's `cmpobject`: values of one type compare by value; values of
/// different types compare by their type names.
pub fn compare(a: &Value, b: &Value) -> Ordering {
    match (a, b) {
        (Value::None, Value::None) => Ordering::Equal,
        (Value::Int(x), Value::Int(y)) => x.cmp(y),
        (Value::Str(x), Value::Str(y)) => x.cmp(y),
        (Value::List(x), Value::List(y)) => compare_items(&x.to_vec(), &y.to_vec()),
        (Value::Tuple(x), Value::Tuple(y)) => compare_items(x, y),
        (Value::Dict(x), Value::Dict(y)) => x.compare(y),
        _ => a.type_name().cmp(b.type_name()),
    }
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
pub fn lt(a: &Value, b: &Value) -> bool {
    compare(a, b) == Ordering::Less
}

pub fn le(a: &Value, b: &Value) -> bool {
    compare(a, b) != Ordering::Greater
}

pub fn eq(a: &Value, b: &Value) -> bool {
    compare(a, b) == Ordering::Equal
}

pub fn ne(a: &Value, b: &Value) -> bool {
    compare(a, b) != Ordering::Equal
}

pub fn gt(a: &Value, b: &Value) -> bool {
    compare(a, b) == Ordering::Greater
}

pub fn ge(a: &Value, b: &Value) -> bool {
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
pub fn getitem(v: &Value, key: &Value, line: u32) -> PyResult<Value> {
    if let Value::Dict(d) = v {
        return d.get(key, line);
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
        _ => unreachable!("matched a sequence"),
    }
}

/// `v[key] = value` (ceval.c assign_subscript).
pub fn setitem(v: &Value, key: &Value, value: Value, line: u32) -> PyResult<()> {
    match v {
        Value::Dict(d) => d.set(key.clone(), value, line),
        Value::List(l) => match key.as_int() {
            Some(i) => l.set(i, value, line),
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
        _ => unreachable!("matched a sequence"),
    })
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
        _ => Err(type_error("loop over non-sequence", line)),
    }
}

// ---------------------------------------------------------------------------
// Dictionaries (Objects/mappingobject.c)

/// A hashable key: ints, strings, None, and tuples of hashable values.
#[derive(Clone, PartialEq, Eq, Hash)]
enum Key {
    None,
    Int(i64),
    Str(Rc<str>),
    Tuple(Vec<Key>),
}

fn key_of(v: &Value, line: u32) -> PyResult<Key> {
    Ok(match v {
        Value::None => Key::None,
        Value::Int(i) => Key::Int(*i),
        Value::Str(s) => Key::Str(s.clone()),
        Value::Tuple(t) => Key::Tuple(
            t.iter()
                .map(|x| key_of(x, line))
                .collect::<PyResult<Vec<Key>>>()?,
        ),
        Value::List(_) | Value::Dict(_) => return Err(type_error("unhashable type", line)),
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

    fn sorted_entries(&self) -> Vec<(Value, Value)> {
        let mut v = self.0.borrow().entries.clone();
        v.sort_by(|a, b| compare(&a.0, &b.0));
        v
    }

    /// 1.0.1's `mapping_compare`: an empty dictionary is smallest; otherwise
    /// keys are compared in sorted order, then their values, then sizes.
    fn compare(&self, other: &Dict) -> Ordering {
        if Rc::ptr_eq(&self.0, &other.0) {
            return Ordering::Equal;
        }
        match (self.is_empty(), other.is_empty()) {
            (true, true) => return Ordering::Equal,
            (true, false) => return Ordering::Less,
            (false, true) => return Ordering::Greater,
            _ => {}
        }
        let (a, b) = (self.sorted_entries(), other.sorted_entries());
        for ((ka, va), (kb, vb)) in a.iter().zip(b.iter()) {
            let c = compare(ka, kb);
            if c != Ordering::Equal {
                return c;
            }
            let c = compare(va, vb);
            if c != Ordering::Equal {
                return c;
            }
        }
        a.len().cmp(&b.len())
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
    match recv {
        Value::List(l) => {
            let arg = |i: usize| args.get(i).cloned().unwrap_or(Value::None);
            match name {
                "append" => l.append(arg(0)),
                "insert" => match arg(0).as_int() {
                    Some(i) => l.insert(i, arg(1)),
                    None => return Err(bad_argument(line)),
                },
                "remove" => l.remove(&arg(0), line)?,
                "index" => return Ok(Value::Int(l.index(&arg(0), line)?)),
                "count" => return Ok(Value::Int(l.count(&arg(0)))),
                "reverse" => l.reverse(),
                "sort" => l.sort(),
                _ => return Err(attr_error()),
            }
            Ok(Value::None)
        }
        Value::Dict(d) => match name {
            "keys" => Ok(d.keys()),
            "values" => Ok(d.values()),
            "items" => Ok(d.items()),
            "has_key" => {
                let k = args.first().cloned().unwrap_or(Value::None);
                Ok(Value::from(d.has_key(&k, line)?))
            }
            _ => Err(attr_error()),
        },
        _ => Err(type_error("attribute-less object", line)),
    }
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
        _ => Err(type_error("bad operand type for abs()", line)),
    }
}

pub fn ord(v: &Value, line: u32) -> PyResult<Value> {
    match v {
        Value::Str(s) => Ok(Value::Int(crate::ord(s, line)?)),
        _ => Err(bad_argument(line)),
    }
}

pub fn chr(v: &Value, line: u32) -> PyResult<Value> {
    match v {
        Value::Int(i) => Ok(Value::from(crate::chr(*i, line)?)),
        _ => Err(bad_argument(line)),
    }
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
            other => self.item_repr(other),
        }
    }

    /// An expression statement: prints the value unless it is None.
    pub fn expr_value(&mut self, v: &Value) {
        match v {
            Value::None => {}
            Value::Str(s) => self.expr_str(s),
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
