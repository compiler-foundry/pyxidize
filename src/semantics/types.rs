//! Value types of the typed profile.

use serde::{Deserialize, Serialize};

/// The static type of a value.
///
/// Python 1.0.1 is dynamically typed; the typed profile requires every
/// variable, parameter and return to have exactly one of these types,
/// found by inference.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValueType {
    /// A signed 64-bit integer. Also used for truth values (1 and 0), as
    /// in Python 1.0.1.
    Int,
    /// An immutable byte string (see decision D22).
    Str,
    /// The result of a procedure: a function that returns no value.
    None,
    /// A mutable list whose items all have one type. Lists are shared, as
    /// in Python 1.0.1: assigning a list does not copy it.
    List(Box<ValueType>),
    /// Any value, checked at run time: every value of a program compiled in
    /// dynamic mode (decision D27).
    Value,
}

impl ValueType {
    /// A list of `item`.
    pub fn list(item: ValueType) -> ValueType {
        ValueType::List(Box::new(item))
    }

    /// How the type reads in diagnostics and events: `int`, `list of str`.
    pub fn name(&self) -> String {
        match self {
            ValueType::Int => "int".to_string(),
            ValueType::Str => "str".to_string(),
            ValueType::None => "None".to_string(),
            ValueType::List(item) => format!("list of {}", item.name()),
            ValueType::Value => "value".to_string(),
        }
    }

    /// The Rust type used to hold the value.
    pub fn rust_type(&self) -> String {
        match self {
            ValueType::Int => "i64".to_string(),
            ValueType::Str => "String".to_string(),
            ValueType::None => "()".to_string(),
            ValueType::List(item) => format!("pyxidize_rt::List<{}>", item.rust_type()),
            ValueType::Value => "pyxidize_rt::value::Value".to_string(),
        }
    }

    /// Whether reading a variable of this type copies a handle (`clone()`),
    /// rather than the bits of a `Copy` value.
    pub fn is_cloned(&self) -> bool {
        matches!(self, ValueType::Str | ValueType::List(_) | ValueType::Value)
    }

    /// The Rust type used for a parameter of an external binding.
    pub fn rust_param(&self) -> String {
        match self {
            ValueType::Str => "&str".to_string(),
            other => other.rust_type(),
        }
    }

    /// Parses a binding type name. Bindings take and return scalars only.
    pub fn parse(text: &str) -> Option<ValueType> {
        match text {
            "int" => Some(ValueType::Int),
            "str" => Some(ValueType::Str),
            "none" | "None" => Some(ValueType::None),
            _ => None,
        }
    }
}

impl std::fmt::Display for ValueType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.name())
    }
}
