//! The built-in modules the compiler knows (0.5.0): `string`, `math` and
//! `sys`. The runtime implements them in `src/runtime/modules.rs`; a test
//! keeps the two lists in step.

/// What `module.name` is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Member {
    /// A function and its least and greatest numbers of arguments.
    Func(usize, usize),
    /// A constant (`string.digits`, `math.pi`, `sys.argv`).
    Const,
}

/// The built-in modules.
pub const MODULES: &[&str] = &["string", "math", "sys"];

/// Every member, by qualified name.
pub const MEMBERS: &[(&str, Member)] = &[
    ("string.lower", Member::Func(1, 1)),
    ("string.upper", Member::Func(1, 1)),
    ("string.swapcase", Member::Func(1, 1)),
    ("string.strip", Member::Func(1, 1)),
    ("string.split", Member::Func(1, 1)),
    ("string.join", Member::Func(1, 1)),
    ("string.atoi", Member::Func(1, 1)),
    ("string.atof", Member::Func(1, 1)),
    ("string.atol", Member::Func(1, 1)),
    ("string.splitfields", Member::Func(2, 2)),
    ("string.joinfields", Member::Func(2, 2)),
    ("string.ljust", Member::Func(2, 2)),
    ("string.rjust", Member::Func(2, 2)),
    ("string.center", Member::Func(2, 2)),
    ("string.zfill", Member::Func(2, 2)),
    ("string.expandtabs", Member::Func(2, 2)),
    ("string.index", Member::Func(2, 3)),
    ("string.rindex", Member::Func(2, 3)),
    ("string.find", Member::Func(2, 3)),
    ("string.rfind", Member::Func(2, 3)),
    ("string.whitespace", Member::Const),
    ("string.lowercase", Member::Const),
    ("string.uppercase", Member::Const),
    ("string.letters", Member::Const),
    ("string.digits", Member::Const),
    ("string.hexdigits", Member::Const),
    ("string.octdigits", Member::Const),
    ("string.atoi_error", Member::Const),
    ("string.atof_error", Member::Const),
    ("string.atol_error", Member::Const),
    ("string.index_error", Member::Const),
    ("math.acos", Member::Func(1, 1)),
    ("math.asin", Member::Func(1, 1)),
    ("math.atan", Member::Func(1, 1)),
    ("math.ceil", Member::Func(1, 1)),
    ("math.cos", Member::Func(1, 1)),
    ("math.cosh", Member::Func(1, 1)),
    ("math.exp", Member::Func(1, 1)),
    ("math.fabs", Member::Func(1, 1)),
    ("math.floor", Member::Func(1, 1)),
    ("math.frexp", Member::Func(1, 1)),
    ("math.log", Member::Func(1, 1)),
    ("math.log10", Member::Func(1, 1)),
    ("math.modf", Member::Func(1, 1)),
    ("math.sin", Member::Func(1, 1)),
    ("math.sinh", Member::Func(1, 1)),
    ("math.sqrt", Member::Func(1, 1)),
    ("math.tan", Member::Func(1, 1)),
    ("math.tanh", Member::Func(1, 1)),
    ("math.atan2", Member::Func(2, 2)),
    ("math.fmod", Member::Func(2, 2)),
    ("math.ldexp", Member::Func(2, 2)),
    ("math.pow", Member::Func(2, 2)),
    ("math.pi", Member::Const),
    ("math.e", Member::Const),
    ("sys.exit", Member::Func(0, 1)),
    ("sys.argv", Member::Const),
];

pub fn member(qualified: &str) -> Option<Member> {
    MEMBERS
        .iter()
        .find(|(n, _)| *n == qualified)
        .map(|(_, m)| *m)
}

pub fn is_builtin_module(name: &str) -> bool {
    MODULES.contains(&name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_implements_every_member() {
        let runtime = include_str!("../runtime/modules.rs");
        for (name, _) in MEMBERS {
            assert!(
                runtime.contains(&format!("\"{name}\"")),
                "{name} missing from the runtime"
            );
        }
    }
}
