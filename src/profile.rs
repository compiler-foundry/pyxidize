//! The compilation profile: how dynamic Python 1.0.1 semantics are resolved
//! into Rust representations for this release.
//!
//! A profile is a named, versioned set of decisions. Each release has
//! exactly one, [`Profile::CURRENT`]; it is recorded in every generated
//! program and its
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
    /// The profile of 0.1.0: ints, ASCII strings and None.
    pub const V0_1: Profile = Profile {
        name: "pyxidize-0.1",
        python: "1.0.1",
        summary: "statically typed subset: int (i64, checked), str (ASCII), None for procedures",
    };

    /// The profile of 0.2.0: adds lists, `for` loops, indexing and slicing,
    /// and byte strings.
    pub const V0_2: Profile = Profile {
        name: "pyxidize-0.2",
        python: "1.0.1",
        summary: "statically typed subset: int (i64, checked), str (bytes), lists of one type (shared), None for procedures",
    };

    /// The profile of 0.3.0: the 0.2 typed subset, plus dynamic mode where
    /// every value is checked at run time (tuples, dictionaries, None as a
    /// value, names that change type).
    pub const V0_3: Profile = Profile {
        name: "pyxidize-0.3",
        python: "1.0.1",
        summary: "typed mode (int, str, lists of one type) when every name has one type; otherwise dynamic mode with run-time checked values, tuples and dictionaries",
    };

    /// The profile of 0.4.0: 0.3 plus exceptions, floats, long integers
    /// and `%` formatting, all in dynamic mode.
    pub const V0_4: Profile = Profile {
        name: "pyxidize-0.4",
        python: "1.0.1",
        summary: "typed mode (int, str, lists of one type) when every name has one type; otherwise dynamic mode with run-time checked values, tuples, dictionaries, exceptions, floats, long integers and % formatting",
    };

    /// The profile of 0.5.0: 0.4 plus classes, the program's own modules
    /// and the built-in modules string, math and sys.
    pub const V0_5: Profile = Profile {
        name: "pyxidize-0.5",
        python: "1.0.1",
        summary: "typed mode (int, str, lists of one type) when every name has one type; otherwise dynamic mode with run-time checked values, tuples, dictionaries, exceptions, floats, long integers, % formatting, classes and modules",
    };

    /// The profile of 0.6.0: 0.5 plus lambda, map, filter, reduce, apply,
    /// `*args`, tuple parameters, `del` and unpacking.
    pub const V0_6: Profile = Profile {
        name: "pyxidize-0.6",
        python: "1.0.1",
        summary: "typed mode (int, str, lists of one type) when every name has one type; otherwise dynamic mode with run-time checked values, tuples, dictionaries, exceptions, floats, long integers, % formatting, classes, modules, lambda and functions as values",
    };

    /// The profile of 0.7.0: 0.6 plus file objects, `open`, `raw_input`,
    /// `sys.stdin`/`stdout`/`stderr` and the modules os, posix, os.path,
    /// stat, time, getopt, glob and fnmatch.
    pub const V0_7: Profile = Profile {
        name: "pyxidize-0.7",
        python: "1.0.1",
        summary: "typed mode (int, str, lists of one type) when every name has one type; otherwise dynamic mode with run-time checked values, tuples, dictionaries, exceptions, floats, long integers, % formatting, classes, modules, lambda, functions as values, files and the command-line modules",
    };

    /// The profile of 0.8.0: 0.7 plus the modules regex, regsub,
    /// regex_syntax, struct and array.
    pub const V0_8: Profile = Profile {
        name: "pyxidize-0.8",
        python: "1.0.1",
        summary: "typed mode (int, str, lists of one type) when every name has one type; otherwise dynamic mode with run-time checked values, tuples, dictionaries, exceptions, floats, long integers, % formatting, classes, modules, lambda, functions as values, files, the command-line modules, regex, struct and array",
    };

    /// The profile of 0.9.0: 0.8 plus `getattr`, `setattr`, `hasattr`,
    /// `dir`, `__dict__`, bound built-in methods, `eval` and `input`.
    pub const V0_9: Profile = Profile {
        name: "pyxidize-0.9",
        python: "1.0.1",
        summary: "typed mode (int, str, lists of one type) when every name has one type; otherwise dynamic mode with run-time checked values, tuples, dictionaries, exceptions, floats, long integers, % formatting, classes, modules, lambda, functions as values, files, the command-line modules, regex, struct, array, attribute introspection and eval",
    };

    /// The profile of 0.10.0: 0.9 plus `is`, the bitwise operators,
    /// double-quoted strings, modules as values, imports anywhere, built-ins
    /// a program can hide, and `type`, `cmp`, `min`, `max`, `repr`,
    /// `xrange`, `hash`, `id` and `coerce`.
    pub const V0_10: Profile = Profile {
        name: "pyxidize-0.10",
        python: "1.0.1",
        summary: "typed mode (int, str, lists of one type) when every name has one type; otherwise dynamic mode with run-time checked values, tuples, dictionaries, exceptions, floats, long integers, % formatting, classes, modules, lambda, functions as values, files, the command-line modules, regex, struct, array, attribute introspection, eval, identity and bitwise operators",
    };

    /// The profile this release compiles with.
    pub const CURRENT: Profile = Profile::V0_10;
}

impl Default for Profile {
    fn default() -> Self {
        Profile::CURRENT
    }
}
