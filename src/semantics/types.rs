//! Value types of the 0.1.0 profile.

use serde::{Deserialize, Serialize};

/// The static type of a value.
///
/// Python 1.0.1 is dynamically typed; the 0.1.0 profile requires every
/// variable, parameter and return to have exactly one of these types,
/// found by inference.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValueType {
    /// A signed 64-bit integer. Also used for truth values (1 and 0), as
    /// in Python 1.0.1.
    Int,
    /// An immutable ASCII string.
    Str,
    /// The result of a procedure: a function that returns no value.
    None,
}

impl ValueType {
    pub fn name(self) -> &'static str {
        match self {
            ValueType::Int => "int",
            ValueType::Str => "str",
            ValueType::None => "None",
        }
    }

    /// The Rust type used to hold the value.
    pub fn rust_type(self) -> &'static str {
        match self {
            ValueType::Int => "i64",
            ValueType::Str => "String",
            ValueType::None => "()",
        }
    }

    /// The Rust type used for a parameter of an external binding.
    pub fn rust_param(self) -> String {
        match self {
            ValueType::Str => "&str".to_string(),
            other => other.rust_type().to_string(),
        }
    }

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
        f.write_str(self.name())
    }
}
