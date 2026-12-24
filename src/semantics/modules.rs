//! The built-in modules the compiler knows: `string`, `math` and `sys`
//! (0.5.0), and `os`, `posix`, `posixpath` (also `os.path`), `stat`,
//! `time`, `getopt`, `glob` and `fnmatch` (0.7.0). The runtime implements
//! them in `src/runtime/modules.rs` and `src/runtime/os.rs`; a test keeps
//! the lists in step.

/// What `module.name` is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Member {
    /// A function and its least and greatest numbers of arguments.
    Func(usize, usize),
    /// A constant (`string.digits`, `math.pi`, `sys.argv`).
    Const,
}

/// The built-in modules.
pub const MODULES: &[&str] = &[
    "string",
    "math",
    "sys",
    "os",
    "posix",
    "posixpath",
    "stat",
    "time",
    "getopt",
    "glob",
    "fnmatch",
];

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
    ("sys.stdin", Member::Const),
    ("sys.stdout", Member::Const),
    ("sys.stderr", Member::Const),
    ("posix.getcwd", Member::Func(0, 0)),
    ("posix.chdir", Member::Func(1, 1)),
    ("posix.listdir", Member::Func(1, 1)),
    ("posix.mkdir", Member::Func(2, 2)),
    ("posix.rmdir", Member::Func(1, 1)),
    ("posix.unlink", Member::Func(1, 1)),
    ("posix.rename", Member::Func(2, 2)),
    ("posix.link", Member::Func(2, 2)),
    ("posix.symlink", Member::Func(2, 2)),
    ("posix.readlink", Member::Func(1, 1)),
    ("posix.stat", Member::Func(1, 1)),
    ("posix.lstat", Member::Func(1, 1)),
    ("posix.chmod", Member::Func(2, 2)),
    ("posix.utime", Member::Func(2, 2)),
    ("posix.system", Member::Func(1, 1)),
    ("posix.popen", Member::Func(2, 2)),
    ("posix.getpid", Member::Func(0, 0)),
    ("posix.getppid", Member::Func(0, 0)),
    ("posix.getuid", Member::Func(0, 0)),
    ("posix.geteuid", Member::Func(0, 0)),
    ("posix.getgid", Member::Func(0, 0)),
    ("posix.getegid", Member::Func(0, 0)),
    ("posix.getpgrp", Member::Func(0, 0)),
    ("posix.umask", Member::Func(1, 1)),
    ("posix.kill", Member::Func(2, 2)),
    ("posix._exit", Member::Func(1, 1)),
    ("posix.environ", Member::Const),
    ("posix.error", Member::Const),
    ("os.getcwd", Member::Func(0, 0)),
    ("os.chdir", Member::Func(1, 1)),
    ("os.listdir", Member::Func(1, 1)),
    ("os.mkdir", Member::Func(2, 2)),
    ("os.rmdir", Member::Func(1, 1)),
    ("os.unlink", Member::Func(1, 1)),
    ("os.rename", Member::Func(2, 2)),
    ("os.link", Member::Func(2, 2)),
    ("os.symlink", Member::Func(2, 2)),
    ("os.readlink", Member::Func(1, 1)),
    ("os.stat", Member::Func(1, 1)),
    ("os.lstat", Member::Func(1, 1)),
    ("os.chmod", Member::Func(2, 2)),
    ("os.utime", Member::Func(2, 2)),
    ("os.system", Member::Func(1, 1)),
    ("os.popen", Member::Func(2, 2)),
    ("os.getpid", Member::Func(0, 0)),
    ("os.getppid", Member::Func(0, 0)),
    ("os.getuid", Member::Func(0, 0)),
    ("os.geteuid", Member::Func(0, 0)),
    ("os.getgid", Member::Func(0, 0)),
    ("os.getegid", Member::Func(0, 0)),
    ("os.getpgrp", Member::Func(0, 0)),
    ("os.umask", Member::Func(1, 1)),
    ("os.kill", Member::Func(2, 2)),
    ("os._exit", Member::Func(1, 1)),
    ("os.environ", Member::Const),
    ("os.error", Member::Const),
    ("os.name", Member::Const),
    ("os.curdir", Member::Const),
    ("os.pardir", Member::Const),
    ("os.sep", Member::Const),
    ("posixpath.normcase", Member::Func(1, 1)),
    ("posixpath.isabs", Member::Func(1, 1)),
    ("posixpath.join", Member::Func(2, 2)),
    ("posixpath.split", Member::Func(1, 1)),
    ("posixpath.splitext", Member::Func(1, 1)),
    ("posixpath.basename", Member::Func(1, 1)),
    ("posixpath.dirname", Member::Func(1, 1)),
    ("posixpath.commonprefix", Member::Func(1, 1)),
    ("posixpath.exists", Member::Func(1, 1)),
    ("posixpath.isdir", Member::Func(1, 1)),
    ("posixpath.isfile", Member::Func(1, 1)),
    ("posixpath.islink", Member::Func(1, 1)),
    ("posixpath.samefile", Member::Func(2, 2)),
    ("posixpath.ismount", Member::Func(1, 1)),
    ("posixpath.walk", Member::Func(3, 3)),
    ("posixpath.expanduser", Member::Func(1, 1)),
    ("posixpath.expandvars", Member::Func(1, 1)),
    ("posixpath.normpath", Member::Func(1, 1)),
    ("os.path.normcase", Member::Func(1, 1)),
    ("os.path.isabs", Member::Func(1, 1)),
    ("os.path.join", Member::Func(2, 2)),
    ("os.path.split", Member::Func(1, 1)),
    ("os.path.splitext", Member::Func(1, 1)),
    ("os.path.basename", Member::Func(1, 1)),
    ("os.path.dirname", Member::Func(1, 1)),
    ("os.path.commonprefix", Member::Func(1, 1)),
    ("os.path.exists", Member::Func(1, 1)),
    ("os.path.isdir", Member::Func(1, 1)),
    ("os.path.isfile", Member::Func(1, 1)),
    ("os.path.islink", Member::Func(1, 1)),
    ("os.path.samefile", Member::Func(2, 2)),
    ("os.path.ismount", Member::Func(1, 1)),
    ("os.path.walk", Member::Func(3, 3)),
    ("os.path.expanduser", Member::Func(1, 1)),
    ("os.path.expandvars", Member::Func(1, 1)),
    ("os.path.normpath", Member::Func(1, 1)),
    ("stat.ST_MODE", Member::Const),
    ("stat.ST_INO", Member::Const),
    ("stat.ST_DEV", Member::Const),
    ("stat.ST_NLINK", Member::Const),
    ("stat.ST_UID", Member::Const),
    ("stat.ST_GID", Member::Const),
    ("stat.ST_SIZE", Member::Const),
    ("stat.ST_ATIME", Member::Const),
    ("stat.ST_MTIME", Member::Const),
    ("stat.ST_CTIME", Member::Const),
    ("stat.S_IFDIR", Member::Const),
    ("stat.S_IFCHR", Member::Const),
    ("stat.S_IFBLK", Member::Const),
    ("stat.S_IFREG", Member::Const),
    ("stat.S_IFIFO", Member::Const),
    ("stat.S_IFLNK", Member::Const),
    ("stat.S_IFSOCK", Member::Const),
    ("stat.S_ISUID", Member::Const),
    ("stat.S_ISGID", Member::Const),
    ("stat.S_ENFMT", Member::Const),
    ("stat.S_ISVTX", Member::Const),
    ("stat.S_IREAD", Member::Const),
    ("stat.S_IWRITE", Member::Const),
    ("stat.S_IEXEC", Member::Const),
    ("stat.S_IRWXU", Member::Const),
    ("stat.S_IRUSR", Member::Const),
    ("stat.S_IWUSR", Member::Const),
    ("stat.S_IXUSR", Member::Const),
    ("stat.S_IRWXG", Member::Const),
    ("stat.S_IRGRP", Member::Const),
    ("stat.S_IWGRP", Member::Const),
    ("stat.S_IXGRP", Member::Const),
    ("stat.S_IRWXO", Member::Const),
    ("stat.S_IROTH", Member::Const),
    ("stat.S_IWOTH", Member::Const),
    ("stat.S_IXOTH", Member::Const),
    ("stat.S_IMODE", Member::Func(1, 1)),
    ("stat.S_IFMT", Member::Func(1, 1)),
    ("stat.S_ISDIR", Member::Func(1, 1)),
    ("stat.S_ISCHR", Member::Func(1, 1)),
    ("stat.S_ISBLK", Member::Func(1, 1)),
    ("stat.S_ISREG", Member::Func(1, 1)),
    ("stat.S_ISFIFO", Member::Func(1, 1)),
    ("stat.S_ISLNK", Member::Func(1, 1)),
    ("stat.S_ISSOCK", Member::Func(1, 1)),
    ("time.time", Member::Func(0, 0)),
    ("time.sleep", Member::Func(1, 1)),
    ("time.millisleep", Member::Func(1, 1)),
    ("time.millitimer", Member::Func(0, 0)),
    ("time.gmtime", Member::Func(1, 1)),
    ("time.localtime", Member::Func(1, 1)),
    ("time.asctime", Member::Func(1, 9)),
    ("time.ctime", Member::Func(1, 1)),
    ("time.mktime", Member::Func(1, 9)),
    ("time.timezone", Member::Const),
    ("time.altzone", Member::Const),
    ("time.daylight", Member::Const),
    ("time.tzname", Member::Const),
    ("getopt.getopt", Member::Func(2, 2)),
    ("getopt.error", Member::Const),
    ("glob.glob", Member::Func(1, 1)),
    ("fnmatch.fnmatch", Member::Func(2, 2)),
];

/// The module attributes a program can assign: `sys.stdout = f`.
pub fn is_assignable(qualified: &str) -> bool {
    matches!(qualified, "sys.stdin" | "sys.stdout" | "sys.stderr")
}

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
        let runtime = concat!(
            include_str!("../runtime/modules.rs"),
            include_str!("../runtime/os.rs")
        );
        for (name, _) in MEMBERS {
            // `os.x` is `posix.x`, `os.path.x` is `posixpath.x`.
            let canonical = if let Some(rest) = name.strip_prefix("os.path.") {
                format!("posixpath.{rest}")
            } else if let Some(rest) = name.strip_prefix("os.") {
                match rest {
                    "name" | "curdir" | "pardir" | "sep" => name.to_string(),
                    _ => format!("posix.{rest}"),
                }
            } else {
                name.to_string()
            };
            let (module, member) = canonical.rsplit_once('.').unwrap();
            assert!(
                runtime.contains(&format!("\"{canonical}\""))
                    || (runtime.contains(&format!("\"{module}."))
                        && runtime.contains(&format!("\"{member}\""))),
                "{name} missing from the runtime"
            );
        }
    }
}
