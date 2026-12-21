//! The compilation profile: how dynamic Python 1.0.1 semantics are resolved
//! into Rust representations for this release.
//!
//! A profile is a named, versioned set of decisions. 0.1.0 has exactly one,
//! [`Profile::V0_1`]; it is recorded in every generated program and its
//! decisions are reported as `representation_selected` events. Future
//! releases can add profiles (for example a dynamic-value profile that runs
//! any 1.0.1 script) without changing the front end.

use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Profile {
    pub name: &'static str,
    /// The Python release whose semantics are the baseline.
    pub python: &'static str,
    pub summary: &'static str,
}

impl Profile {
    pub const V0_1: Profile = Profile {
        name: "pyxidize-0.1",
        python: "1.0.1",
        summary: "statically typed subset: int (i64, checked), str (ASCII), None for procedures",
    };
}

impl Default for Profile {
    fn default() -> Self {
        Profile::V0_1
    }
}
