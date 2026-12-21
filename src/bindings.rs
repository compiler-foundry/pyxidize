//! Explicit Rust bindings: Rust functions that Python source may call.
//!
//! A binding declares, by hand, everything the compiler needs: the name the
//! Python program uses, the Rust path to call, parameter and return types,
//! and the crate that provides it. Nothing is discovered automatically.
//! Bindings are registered separately from the source module, so ordinary
//! module semantics are unchanged; a binding acts like a built-in function.
//!
//! ```
//! use pyxidize::bindings::{BindingSet, ExternalCrate};
//! use pyxidize::semantics::ValueType;
//!
//! let mut set = BindingSet::new();
//! set.add_crate(ExternalCrate::path("fixture-math", "/path/to/fixture-math")).unwrap();
//! set.bind("gcd", "fixture_math::gcd", vec![ValueType::Int, ValueType::Int], ValueType::Int)
//!     .unwrap();
//! assert_eq!(set.functions().len(), 1);
//! ```

use serde::{Deserialize, Serialize};

use crate::semantics::ValueType;
use crate::syntax::token::is_keyword;

/// A crate the generated program depends on through a path dependency.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExternalCrate {
    /// The package name in that crate's `Cargo.toml`.
    pub package: String,
    /// Path to the crate's directory, written into the generated
    /// `Cargo.toml` as given. Use an absolute path.
    pub path: String,
}

impl ExternalCrate {
    pub fn path(package: impl Into<String>, path: impl Into<String>) -> Self {
        ExternalCrate {
            package: package.into(),
            path: path.into(),
        }
    }

    /// The name Rust code uses for the crate (`-` becomes `_`).
    pub fn rust_name(&self) -> String {
        self.package.replace('-', "_")
    }
}

/// One Rust function callable from Python source.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Binding {
    /// The name used in Python source.
    pub name: String,
    /// The Rust path, such as `fixture_math::gcd`.
    pub rust_path: String,
    pub params: Vec<ValueType>,
    pub returns: ValueType,
}

impl Binding {
    pub fn signature(&self) -> String {
        let params: Vec<String> = self.params.iter().map(|t| t.rust_param()).collect();
        format!("fn({}) -> {}", params.join(", "), self.returns.rust_type())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BindingError {
    InvalidName(String),
    InvalidRustPath(String),
    UnknownCrate { path: String, crate_name: String },
    Duplicate(String),
    DuplicateCrate(String),
    NoneParameter(String),
}

impl std::fmt::Display for BindingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BindingError::InvalidName(n) => {
                write!(f, "`{n}` is not a valid Python name for a binding")
            }
            BindingError::InvalidRustPath(p) => write!(
                f,
                "`{p}` is not a plain Rust path like `my_crate::module::function`"
            ),
            BindingError::UnknownCrate { path, crate_name } => write!(
                f,
                "`{path}` refers to crate `{crate_name}`, which is not declared"
            ),
            BindingError::Duplicate(n) => write!(f, "binding `{n}` is declared twice"),
            BindingError::DuplicateCrate(n) => write!(f, "crate `{n}` is declared twice"),
            BindingError::NoneParameter(n) => {
                write!(f, "binding `{n}` has a parameter of type None")
            }
        }
    }
}

impl std::error::Error for BindingError {}

/// The bindings available to one compilation.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BindingSet {
    crates: Vec<ExternalCrate>,
    functions: Vec<Binding>,
}

fn is_identifier(s: &str) -> bool {
    let mut chars = s.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

impl BindingSet {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn crates(&self) -> &[ExternalCrate] {
        &self.crates
    }

    pub fn functions(&self) -> &[Binding] {
        &self.functions
    }

    pub fn get(&self, name: &str) -> Option<&Binding> {
        self.functions.iter().find(|b| b.name == name)
    }

    pub fn add_crate(&mut self, krate: ExternalCrate) -> Result<(), BindingError> {
        if !krate
            .package
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
            || krate.package.is_empty()
        {
            return Err(BindingError::InvalidName(krate.package));
        }
        if self
            .crates
            .iter()
            .any(|c| c.rust_name() == krate.rust_name())
        {
            return Err(BindingError::DuplicateCrate(krate.package));
        }
        self.crates.push(krate);
        Ok(())
    }

    /// Declares a function. The first segment of `rust_path` must name a
    /// crate added with [`BindingSet::add_crate`].
    pub fn bind(
        &mut self,
        name: impl Into<String>,
        rust_path: impl Into<String>,
        params: Vec<ValueType>,
        returns: ValueType,
    ) -> Result<(), BindingError> {
        let name = name.into();
        let rust_path = rust_path.into();
        if !is_identifier(&name) || is_keyword(&name) || name == "None" {
            return Err(BindingError::InvalidName(name));
        }
        let segments: Vec<&str> = rust_path.split("::").collect();
        if segments.len() < 2 || !segments.iter().all(|s| is_identifier(s)) {
            return Err(BindingError::InvalidRustPath(rust_path));
        }
        if !self.crates.iter().any(|c| c.rust_name() == segments[0]) {
            return Err(BindingError::UnknownCrate {
                crate_name: segments[0].to_string(),
                path: rust_path,
            });
        }
        if params.contains(&ValueType::None) {
            return Err(BindingError::NoneParameter(name));
        }
        if self.get(&name).is_some() {
            return Err(BindingError::Duplicate(name));
        }
        self.functions.push(Binding {
            name,
            rust_path,
            params,
            returns,
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set() -> BindingSet {
        let mut s = BindingSet::new();
        s.add_crate(ExternalCrate::path("fixture-math", "/x"))
            .unwrap();
        s
    }

    #[test]
    fn rejects_unknown_crate() {
        let mut s = set();
        let e = s.bind("f", "other::f", vec![], ValueType::Int).unwrap_err();
        assert!(matches!(e, BindingError::UnknownCrate { .. }));
    }

    #[test]
    fn rejects_keyword_names_and_bad_paths() {
        let mut s = set();
        assert!(
            s.bind("print", "fixture_math::p", vec![], ValueType::Int)
                .is_err()
        );
        assert!(s.bind("f", "fixture_math", vec![], ValueType::Int).is_err());
        assert!(
            s.bind("f", "fixture_math::f()", vec![], ValueType::Int)
                .is_err()
        );
    }

    #[test]
    fn rejects_duplicates() {
        let mut s = set();
        s.bind("f", "fixture_math::f", vec![], ValueType::Int)
            .unwrap();
        assert!(
            s.bind("f", "fixture_math::g", vec![], ValueType::Int)
                .is_err()
        );
    }
}

/// The JSON form of a binding set, as read by the CLI's `--bindings`
/// option (schema: `schemas/bindings.jtd.json`).
///
/// ```json
/// {
///   "crates": [{ "package": "fixture-math", "path": "fixtures/fixture-math" }],
///   "functions": [{ "name": "gcd", "rust_path": "fixture_math::gcd",
///                   "params": ["int", "int"], "returns": "int" }]
/// }
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BindingManifest {
    #[serde(default)]
    pub crates: Vec<ExternalCrate>,
    #[serde(default)]
    pub functions: Vec<Binding>,
}

impl BindingManifest {
    pub fn from_json(text: &str) -> Result<Self, String> {
        serde_json::from_str(text).map_err(|e| e.to_string())
    }

    /// Validates the manifest into a [`BindingSet`]. `resolve_path` turns
    /// each crate path into the path written to the generated `Cargo.toml`
    /// (the CLI makes relative paths absolute against the manifest file).
    pub fn into_set(
        self,
        resolve_path: impl Fn(&str) -> String,
    ) -> Result<BindingSet, BindingError> {
        let mut set = BindingSet::new();
        for c in self.crates {
            let path = resolve_path(&c.path);
            set.add_crate(ExternalCrate::path(c.package, path))?;
        }
        for f in self.functions {
            set.bind(f.name, f.rust_path, f.params, f.returns)?;
        }
        Ok(set)
    }
}
