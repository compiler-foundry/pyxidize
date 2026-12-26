//! The command-line modules of 0.7.0, as Python 1.0.1 has them:
//! `posix` (`Modules/posixmodule.c`, the part a script uses), `os`
//! (`Lib/os.py`: posix plus `name`, `curdir`, `pardir`, `sep` and `path`),
//! `os.path` (`Lib/posixpath.py`), `stat` (`Lib/stat.py`), `time`
//! (`Modules/timemodule.c`), `getopt` (`Lib/getopt.py`), `glob`
//! (`Lib/glob.py`) and `fnmatch` (`Lib/fnmatch.py`).
//!
//! [`call`] takes the qualified name with `os.` written as `posix.` and
//! `os.path.` as `posixpath.`; [`canonical`] does that mapping.

use std::cell::RefCell;
use std::fs;
use std::rc::Rc;

use crate::files::{self, io_error, name_of, path_of};
use crate::value::{self, Value};
use crate::{ErrorKind, PyErr, PyResult};

/// `os.x` is `posix.x` and `os.path.x` is `posixpath.x`.
pub fn canonical(name: &str) -> String {
    if let Some(rest) = name.strip_prefix("os.path.") {
        format!("posixpath.{rest}")
    } else if let Some(rest) = name.strip_prefix("os.") {
        match rest {
            "name" | "curdir" | "pardir" | "sep" => name.to_string(),
            _ => format!("posix.{rest}"),
        }
    } else {
        name.to_string()
    }
}

fn bad(line: u32) -> PyErr {
    value::bad_argument(line)
}

fn text(v: &Value, line: u32) -> PyResult<Rc<str>> {
    match v {
        Value::Str(s) => Ok(s.clone()),
        _ => Err(bad(line)),
    }
}

fn int(v: &Value, line: u32) -> PyResult<i64> {
    v.as_int().ok_or_else(|| bad(line))
}

fn float(v: &Value, line: u32) -> PyResult<f64> {
    match v {
        Value::Int(i) => Ok(*i as f64),
        Value::Float(f) => Ok(*f),
        Value::Long(l) => Ok(l.to_f64()),
        _ => Err(bad(line)),
    }
}

fn posix_error(e: &std::io::Error, line: u32) -> PyErr {
    io_error("posix.error", e, line)
}

thread_local! {
    static ENVIRON: RefCell<Option<Value>> = const { RefCell::new(None) };
    static START: std::time::Instant = std::time::Instant::now();
}

/// `posix.environ`: a dictionary made once from the environment; as in
/// 1.0.1, changing it does not change the environment of commands.
pub fn environ() -> Value {
    ENVIRON.with(|e| {
        e.borrow_mut()
            .get_or_insert_with(|| {
                let d = value::Dict::default();
                for (k, v) in std::env::vars_os() {
                    let _ = d.set(name_of(&k), name_of(&v), 0);
                }
                Value::Dict(d)
            })
            .clone()
    })
}

/// A module constant of these modules, by canonical name.
pub fn attr(name: &str) -> Option<Value> {
    let i = |n: i64| Some(Value::Int(n));
    match name {
        "posix.environ" => Some(environ()),
        "posix.error" => Some(Value::str("posix.error")),
        "os.name" => Some(Value::str("posix")),
        "os.curdir" => Some(Value::str(".")),
        "os.pardir" => Some(Value::str("..")),
        "os.sep" => Some(Value::str("/")),
        "getopt.error" => Some(Value::str("getopt error")),
        "time.timezone" => i(zones().0),
        "time.altzone" => i(zones().1),
        "time.daylight" => i((zones().0 != zones().1) as i64),
        "time.tzname" => {
            let (_, _, a, b) = zones();
            Some(Value::tuple(vec![Value::from(a), Value::from(b)]))
        }
        _ => {
            let rest = name.strip_prefix("stat.")?;
            let n = match rest {
                "ST_MODE" => 0,
                "ST_INO" => 1,
                "ST_DEV" => 2,
                "ST_NLINK" => 3,
                "ST_UID" => 4,
                "ST_GID" => 5,
                "ST_SIZE" => 6,
                "ST_ATIME" => 7,
                "ST_MTIME" => 8,
                "ST_CTIME" => 9,
                "S_IFDIR" => 0o040000,
                "S_IFCHR" => 0o020000,
                "S_IFBLK" => 0o060000,
                "S_IFREG" => 0o100000,
                "S_IFIFO" => 0o010000,
                "S_IFLNK" => 0o120000,
                "S_IFSOCK" => 0o140000,
                "S_ISUID" => 0o4000,
                "S_ISGID" | "S_ENFMT" => 0o2000,
                "S_ISVTX" => 0o1000,
                "S_IREAD" | "S_IRUSR" => 0o400,
                "S_IWRITE" | "S_IWUSR" => 0o200,
                "S_IEXEC" | "S_IXUSR" => 0o100,
                "S_IRWXU" => 0o700,
                "S_IRWXG" => 0o070,
                "S_IRGRP" => 0o040,
                "S_IWGRP" => 0o020,
                "S_IXGRP" => 0o010,
                "S_IRWXO" => 0o007,
                "S_IROTH" => 0o004,
                "S_IWOTH" => 0o002,
                "S_IXOTH" => 0o001,
                _ => return None,
            };
            i(n)
        }
    }
}

// ---------------------------------------------------------------------------
// The C library, for what Rust's standard library does not offer.

#[cfg(unix)]
mod c {
    use std::ffi::{c_char, c_int, c_long};

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct Tm {
        pub tm_sec: c_int,
        pub tm_min: c_int,
        pub tm_hour: c_int,
        pub tm_mday: c_int,
        pub tm_mon: c_int,
        pub tm_year: c_int,
        pub tm_wday: c_int,
        pub tm_yday: c_int,
        pub tm_isdst: c_int,
        pub tm_gmtoff: c_long,
        pub tm_zone: *const c_char,
    }

    unsafe extern "C" {
        pub fn localtime_r(t: *const i64, out: *mut Tm) -> *mut Tm;
        pub fn gmtime_r(t: *const i64, out: *mut Tm) -> *mut Tm;
        pub fn mktime(tm: *mut Tm) -> i64;
        pub fn tzset();
        pub fn umask(mask: u32) -> u32;
        pub fn getuid() -> u32;
        pub fn geteuid() -> u32;
        pub fn getgid() -> u32;
        pub fn getegid() -> u32;
        pub fn getpgrp() -> c_int;
        pub fn kill(pid: c_int, sig: c_int) -> c_int;
    }

    pub fn empty() -> Tm {
        Tm {
            tm_sec: 0,
            tm_min: 0,
            tm_hour: 0,
            tm_mday: 0,
            tm_mon: 0,
            tm_year: 0,
            tm_wday: 0,
            tm_yday: 0,
            tm_isdst: 0,
            tm_gmtoff: 0,
            tm_zone: std::ptr::null(),
        }
    }
}

#[cfg(unix)]
fn convert(t: i64, local: bool) -> Option<c::Tm> {
    let mut tm = c::empty();
    // SAFETY: both pointers are valid for the call; the C library fills
    // `tm` or returns null.
    let r = unsafe {
        if local {
            c::tzset();
            c::localtime_r(&t, &mut tm)
        } else {
            c::gmtime_r(&t, &mut tm)
        }
    };
    (!r.is_null()).then_some(tm)
}

/// `time.timezone`, `time.altzone` and the two zone names, from the
/// offsets of January and July of this year (west of UTC is positive).
// `c_long` is `i64` on 64-bit Unix and `i32` on 32-bit Unix.
#[allow(clippy::useless_conversion)]
fn zones() -> (i64, i64, String, String) {
    #[cfg(unix)]
    {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let year_start = |month: i32| -> Option<c::Tm> {
            let tm = convert(now, true)?;
            let mut t = c::empty();
            t.tm_year = tm.tm_year;
            t.tm_mon = month;
            t.tm_mday = 1;
            t.tm_isdst = -1;
            // SAFETY: `t` is a valid, initialised `struct tm`.
            let secs = unsafe { c::mktime(&mut t) };
            convert(secs, true)
        };
        let name = |tm: &c::Tm| {
            if tm.tm_zone.is_null() {
                String::new()
            } else {
                // SAFETY: the C library gives a NUL-terminated zone name.
                unsafe { std::ffi::CStr::from_ptr(tm.tm_zone) }
                    .to_string_lossy()
                    .into_owned()
            }
        };
        match (year_start(0), year_start(6)) {
            (Some(jan), Some(jul)) => {
                let (std_, dst) = if jan.tm_isdst > 0 {
                    (jul, jan)
                } else {
                    (jan, jul)
                };
                (
                    -i64::from(std_.tm_gmtoff),
                    -i64::from(dst.tm_gmtoff),
                    name(&std_),
                    name(&dst),
                )
            }
            _ => (0, 0, "UTC".to_string(), "UTC".to_string()),
        }
    }
    #[cfg(not(unix))]
    {
        (0, 0, "UTC".to_string(), "UTC".to_string())
    }
}

/// `(year, month, day, hour, minute, second, weekday, yearday, isdst)` with
/// Monday as 0 and January 1 as 1, as `time_convert`.
#[cfg(unix)]
fn tm_tuple(tm: &c::Tm) -> Value {
    Value::tuple(
        [
            tm.tm_year as i64 + 1900,
            tm.tm_mon as i64 + 1,
            tm.tm_mday as i64,
            tm.tm_hour as i64,
            tm.tm_min as i64,
            tm.tm_sec as i64,
            (tm.tm_wday as i64 + 6) % 7,
            tm.tm_yday as i64 + 1,
            tm.tm_isdst as i64,
        ]
        .into_iter()
        .map(Value::Int)
        .collect(),
    )
}

/// The nine-item tuple of `asctime` and `mktime` (`gettmarg`); 1.0.1 takes
/// it as one argument or as nine.
fn tm_arg(args: &[Value], line: u32) -> PyResult<[i64; 9]> {
    let items: Vec<Value> = match args {
        [Value::Tuple(t)] => t.to_vec(),
        _ => args.to_vec(),
    };
    if items.len() != 9 {
        return Err(bad(line));
    }
    let mut out = [0i64; 9];
    for (o, v) in out.iter_mut().zip(items.iter()) {
        *o = int(v, line)?;
    }
    Ok(out)
}

const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// C's `asctime` without its newline: `Sun Sep 16 01:03:52 1973`. `wday`
/// counts from Sunday, `mon` from 0.
fn asctime(year: i64, mon: i64, mday: i64, h: i64, m: i64, s: i64, wday: i64) -> String {
    format!(
        "{} {}{:3} {:02}:{:02}:{:02} {}",
        DAYS[wday.rem_euclid(7) as usize],
        MONTHS[mon.rem_euclid(12) as usize],
        mday,
        h,
        m,
        s,
        year
    )
}

fn now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

fn time_call(name: &str, args: &[Value], line: u32) -> PyResult<Value> {
    let arg = |i: usize| args.get(i).cloned().unwrap_or(Value::None);
    match name {
        "time.time" => Ok(Value::Float(now())),
        "time.sleep" => {
            let s = float(&arg(0), line)?;
            files::flush_stdout();
            if s > 0.0 {
                std::thread::sleep(std::time::Duration::from_secs_f64(s));
            }
            Ok(Value::None)
        }
        "time.millisleep" => {
            let ms = int(&arg(0), line)?;
            files::flush_stdout();
            if ms > 0 {
                std::thread::sleep(std::time::Duration::from_millis(ms as u64));
            }
            Ok(Value::None)
        }
        "time.millitimer" => Ok(Value::Int(START.with(|s| s.elapsed().as_millis() as i64))),
        #[cfg(unix)]
        "time.gmtime" | "time.localtime" => {
            let t = float(&arg(0), line)? as i64;
            match convert(t, name == "time.localtime") {
                Some(tm) => Ok(tm_tuple(&tm)),
                None => Err(PyErr::new(ErrorKind::ValueError, "time out of range", line)),
            }
        }
        #[cfg(unix)]
        "time.ctime" => {
            let t = float(&arg(0), line)? as i64;
            match convert(t, true) {
                Some(tm) => Ok(Value::from(asctime(
                    tm.tm_year as i64 + 1900,
                    tm.tm_mon as i64,
                    tm.tm_mday as i64,
                    tm.tm_hour as i64,
                    tm.tm_min as i64,
                    tm.tm_sec as i64,
                    tm.tm_wday as i64,
                ))),
                None => Err(PyErr::new(ErrorKind::ValueError, "time out of range", line)),
            }
        }
        "time.asctime" => {
            let t = tm_arg(args, line)?;
            let year = if t[0] >= 1900 { t[0] } else { t[0] + 1900 };
            Ok(Value::from(asctime(
                year,
                t[1] - 1,
                t[2],
                t[3],
                t[4],
                t[5],
                (t[6] + 1) % 7,
            )))
        }
        #[cfg(unix)]
        "time.mktime" => {
            let t = tm_arg(args, line)?;
            let mut tm = c::empty();
            tm.tm_year = (if t[0] >= 1900 { t[0] - 1900 } else { t[0] }) as i32;
            tm.tm_mon = (t[1] - 1) as i32;
            tm.tm_mday = t[2] as i32;
            tm.tm_hour = t[3] as i32;
            tm.tm_min = t[4] as i32;
            tm.tm_sec = t[5] as i32;
            tm.tm_wday = ((t[6] + 1) % 7) as i32;
            tm.tm_yday = (t[7] - 1) as i32;
            tm.tm_isdst = t[8] as i32;
            // SAFETY: `tm` is a valid, initialised `struct tm`.
            Ok(Value::Int(unsafe { c::mktime(&mut tm) }))
        }
        _ => Err(bad(line)),
    }
}

// ---------------------------------------------------------------------------
// posix

/// `(mode, ino, dev, nlink, uid, gid, size, atime, mtime, ctime)`.
/// The process's umask, which reading changes, so it is set back.
#[cfg(unix)]
pub(crate) fn current_umask() -> u32 {
    // SAFETY: `umask` takes a plain number and cannot fail.
    unsafe {
        let m = c::umask(0o022);
        c::umask(m);
        m
    }
}

pub(crate) fn stat_tuple(m: &fs::Metadata) -> Value {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Value::tuple(
            [
                m.mode() as i64,
                m.ino() as i64,
                m.dev() as i64,
                m.nlink() as i64,
                m.uid() as i64,
                m.gid() as i64,
                m.size() as i64,
                m.atime(),
                m.mtime(),
                m.ctime(),
            ]
            .into_iter()
            .map(Value::Int)
            .collect(),
        )
    }
    #[cfg(not(unix))]
    {
        let mode = if m.is_dir() { 0o040755 } else { 0o100644 };
        Value::tuple(vec![
            Value::Int(mode),
            Value::Int(0),
            Value::Int(0),
            Value::Int(1),
            Value::Int(0),
            Value::Int(0),
            Value::Int(m.len() as i64),
            Value::Int(0),
            Value::Int(0),
            Value::Int(0),
        ])
    }
}

/// `posix.system`: runs the command in `/bin/sh` and returns its wait
/// status.
fn system(cmd: &str, line: u32) -> PyResult<Value> {
    files::flush_all();
    std::process::Command::new("/bin/sh")
        .arg("-c")
        .arg(path_of(cmd).into_os_string())
        .status()
        .map(|s| Value::Int(files::wait_status(s)))
        .map_err(|e| posix_error(&e, line))
}

fn listdir(p: &str, line: u32) -> PyResult<Vec<Value>> {
    let rd = fs::read_dir(path_of(p)).map_err(|e| posix_error(&e, line))?;
    // readdir gives `.` and `..` too.
    let mut names = vec![Value::str("."), Value::str("..")];
    for entry in rd {
        let entry = entry.map_err(|e| posix_error(&e, line))?;
        names.push(name_of(&entry.file_name()));
    }
    Ok(names)
}

fn posix_call(name: &str, args: &[Value], line: u32) -> PyResult<Value> {
    let arg = |i: usize| args.get(i).cloned().unwrap_or(Value::None);
    let s = |i: usize| text(&arg(i), line);
    let err = |e: std::io::Error| posix_error(&e, line);
    let none = |r: std::io::Result<()>| r.map(|_| Value::None).map_err(|e| posix_error(&e, line));
    match &name["posix.".len()..] {
        "getcwd" => std::env::current_dir()
            .map(|p| name_of(p.as_os_str()))
            .map_err(err),
        "chdir" => none(std::env::set_current_dir(path_of(&s(0)?))),
        "listdir" => Ok(Value::list(listdir(&s(0)?, line)?)),
        "mkdir" => {
            let p = path_of(&s(0)?);
            let mode = int(&arg(1), line)?;
            let mut b = fs::DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                b.mode(mode as u32);
            }
            let _ = mode;
            none(b.create(p))
        }
        "rmdir" => none(fs::remove_dir(path_of(&s(0)?))),
        "unlink" => none(fs::remove_file(path_of(&s(0)?))),
        "rename" => none(fs::rename(path_of(&s(0)?), path_of(&s(1)?))),
        "link" => none(fs::hard_link(path_of(&s(0)?), path_of(&s(1)?))),
        #[cfg(unix)]
        "symlink" => none(std::os::unix::fs::symlink(path_of(&s(0)?), path_of(&s(1)?))),
        "readlink" => fs::read_link(path_of(&s(0)?))
            .map(|p| name_of(p.as_os_str()))
            .map_err(err),
        "stat" => fs::metadata(path_of(&s(0)?))
            .map(|m| stat_tuple(&m))
            .map_err(err),
        "lstat" => fs::symlink_metadata(path_of(&s(0)?))
            .map(|m| stat_tuple(&m))
            .map_err(err),
        #[cfg(unix)]
        "chmod" => {
            use std::os::unix::fs::PermissionsExt;
            let mode = int(&arg(1), line)?;
            none(fs::set_permissions(
                path_of(&s(0)?),
                fs::Permissions::from_mode(mode as u32),
            ))
        }
        "utime" => {
            let (a, m) = match &arg(1) {
                Value::Tuple(t) if t.len() == 2 => (int(&t[0], line)?, int(&t[1], line)?),
                _ => return Err(bad(line)),
            };
            let at =
                |t: i64| std::time::UNIX_EPOCH + std::time::Duration::from_secs(t.max(0) as u64);
            let f = fs::File::options()
                .write(true)
                .open(path_of(&s(0)?))
                .or_else(|_| fs::File::open(path_of(&s(0).unwrap_or_default())))
                .map_err(err)?;
            none(f.set_times(fs::FileTimes::new().set_accessed(at(a)).set_modified(at(m))))
        }
        "system" => system(&s(0)?, line),
        "popen" => files::popen(&s(0)?, &s(1)?, line),
        "getpid" => Ok(Value::Int(std::process::id() as i64)),
        #[cfg(unix)]
        "getppid" => Ok(Value::Int(std::os::unix::process::parent_id() as i64)),
        // SAFETY: these C functions take no pointers and cannot fail.
        #[cfg(unix)]
        "getuid" => Ok(Value::Int(unsafe { c::getuid() } as i64)),
        #[cfg(unix)]
        "geteuid" => Ok(Value::Int(unsafe { c::geteuid() } as i64)),
        #[cfg(unix)]
        "getgid" => Ok(Value::Int(unsafe { c::getgid() } as i64)),
        #[cfg(unix)]
        "getegid" => Ok(Value::Int(unsafe { c::getegid() } as i64)),
        #[cfg(unix)]
        "getpgrp" => Ok(Value::Int(unsafe { c::getpgrp() } as i64)),
        #[cfg(unix)]
        "umask" => {
            let m = int(&arg(0), line)?;
            // SAFETY: `umask` takes a plain number and cannot fail.
            Ok(Value::Int(unsafe { c::umask(m as u32) } as i64))
        }
        #[cfg(unix)]
        "kill" => {
            let (pid, sig) = (int(&arg(0), line)?, int(&arg(1), line)?);
            // SAFETY: `kill` takes plain numbers.
            if unsafe { c::kill(pid as i32, sig as i32) } != 0 {
                return Err(err(std::io::Error::last_os_error()));
            }
            Ok(Value::None)
        }
        #[cfg(unix)]
        "_exit" => {
            let n = int(&arg(0), line)?;
            crate::unixmods::exit_now(n)
        }
        #[cfg(not(unix))]
        "_exit" => {
            let n = int(&arg(0), line)?;
            std::process::exit(n as i32)
        }
        #[cfg(unix)]
        other if crate::unixmods::POSIX_EXTRA.contains(&other) => {
            crate::unixmods::posix_call(other, args, line).unwrap_or_else(|| Err(bad(line)))
        }
        _ => Err(PyErr::new(
            ErrorKind::AttributeError,
            &name["posix.".len()..],
            line,
        )),
    }
}

// ---------------------------------------------------------------------------
// posixpath

fn split(p: &str) -> (String, String) {
    let mut p = p.to_string();
    let all_slashes = |s: &str| !s.is_empty() && s.chars().all(|c| c == '/');
    if p.ends_with('/') && !all_slashes(&p) {
        while p.ends_with('/') {
            p.pop();
        }
    }
    let (mut head, tail) = match p.rfind('/') {
        Some(i) => (p[..=i].to_string(), p[i + 1..].to_string()),
        None => (String::new(), p),
    };
    if head.ends_with('/') && !all_slashes(&head) {
        while head.ends_with('/') {
            head.pop();
        }
    }
    (head, tail)
}

fn join(a: &str, b: &str) -> String {
    if b.starts_with('/') {
        b.to_string()
    } else if a.is_empty() || a.ends_with('/') {
        format!("{a}{b}")
    } else {
        format!("{a}/{b}")
    }
}

fn normpath(path: &str) -> String {
    let slashes = path.len() - path.trim_start_matches('/').len();
    let rest = &path[slashes..];
    let mut comps: Vec<&str> = rest.split('/').collect();
    let mut i = 0;
    while i < comps.len() {
        if comps[i] == "." {
            comps.remove(i);
        } else if comps[i] == ".." && i > 0 && !["", ".."].contains(&comps[i - 1]) {
            comps.drain(i - 1..=i);
            i -= 1;
        } else if comps[i].is_empty() && i > 0 && !comps[i - 1].is_empty() {
            comps.remove(i);
        } else {
            i += 1;
        }
    }
    if comps.is_empty() && slashes == 0 {
        comps.push(".");
    }
    format!("{}{}", "/".repeat(slashes), comps.join("/"))
}

fn expanduser(path: &str) -> String {
    if !path.starts_with('~') {
        return path.to_string();
    }
    let i = path.find('/').unwrap_or(path.len());
    if i != 1 {
        // [profile] `~user` needs the password database (`pwd`), which
        // comes later; the path is returned unchanged, as 1.0.1 does for
        // an unknown user.
        return path.to_string();
    }
    match environ() {
        Value::Dict(d) => match d.get(&Value::str("HOME"), 0) {
            Ok(Value::Str(home)) => format!("{home}{}", &path[i..]),
            _ => path.to_string(),
        },
        _ => path.to_string(),
    }
}

/// `expandvars` the way 1.0.1 does it: through the shell.
fn expandvars(path: &str, line: u32) -> PyResult<Value> {
    if !path.contains('$') {
        return Ok(Value::str(path));
    }
    let mut q = String::new();
    for c in path.chars() {
        if matches!(c, '\\' | '"' | '\'' | '`') {
            q.push('\\');
        }
        q.push(c);
    }
    let d = if q == "!" { "+" } else { "!" };
    let f = files::popen(&format!("cat <<{d}\n{q}\n{d}\n"), "r", line)?;
    let Value::File(f) = f else { unreachable!() };
    let res = files::call_method(&f, "read", &[], line)?;
    files::call_method(&f, "close", &[], line)?;
    let mut s = value::to_str(&res).to_string();
    if s.ends_with('\n') {
        s.pop();
    }
    Ok(Value::from(s))
}

fn st_mode(p: &str, follow: bool) -> Option<i64> {
    let m = if follow {
        fs::metadata(path_of(p))
    } else {
        fs::symlink_metadata(path_of(p))
    }
    .ok()?;
    match stat_tuple(&m) {
        Value::Tuple(t) => t[0].as_int(),
        _ => None,
    }
}

fn ifmt(mode: i64) -> i64 {
    mode & 0o170000
}

fn posixpath_call(name: &str, args: &[Value], line: u32) -> PyResult<Value> {
    let arg = |i: usize| args.get(i).cloned().unwrap_or(Value::None);
    let s = |i: usize| text(&arg(i), line);
    let pair = |(a, b): (String, String)| Value::tuple(vec![Value::from(a), Value::from(b)]);
    let flag = |b: bool| Value::Int(b as i64);
    match &name["posixpath.".len()..] {
        "normcase" => Ok(Value::Str(s(0)?)),
        "isabs" => Ok(flag(s(0)?.starts_with('/'))),
        "join" => Ok(Value::from(join(&s(0)?, &s(1)?))),
        "split" => Ok(pair(split(&s(0)?))),
        "splitext" => {
            // The extension starts at the first dot of the last component.
            let (mut root, mut ext) = (String::new(), String::new());
            for c in s(0)?.chars() {
                if c == '/' {
                    root.push_str(&ext);
                    root.push(c);
                    ext.clear();
                } else if c == '.' || !ext.is_empty() {
                    ext.push(c);
                } else {
                    root.push(c);
                }
            }
            Ok(pair((root, ext)))
        }
        "basename" => Ok(Value::from(split(&s(0)?).1)),
        "dirname" => Ok(Value::from(split(&s(0)?).0)),
        "commonprefix" => {
            let items: Vec<Value> = match arg(0) {
                Value::List(l) => l.to_vec(),
                Value::Tuple(t) => t.to_vec(),
                _ => return Err(bad(line)),
            };
            let Some(first) = items.first() else {
                return Ok(Value::str(""));
            };
            let mut prefix: Vec<char> = text(first, line)?.chars().collect();
            for item in &items {
                let item: Vec<char> = text(item, line)?.chars().collect();
                let n = prefix
                    .iter()
                    .zip(item.iter())
                    .take_while(|(a, b)| a == b)
                    .count();
                prefix.truncate(n);
            }
            Ok(Value::from(prefix.into_iter().collect::<String>()))
        }
        "exists" => Ok(flag(fs::metadata(path_of(&s(0)?)).is_ok())),
        "isdir" => Ok(flag(st_mode(&s(0)?, true).map(ifmt) == Some(0o040000))),
        "isfile" => Ok(flag(st_mode(&s(0)?, true).map(ifmt) == Some(0o100000))),
        "islink" => Ok(flag(st_mode(&s(0)?, false).map(ifmt) == Some(0o120000))),
        "samefile" => {
            let a = posix_call("posix.stat", &[arg(0)], line)?;
            let b = posix_call("posix.stat", &[arg(1)], line)?;
            match (a, b) {
                (Value::Tuple(a), Value::Tuple(b)) => {
                    Ok(flag(value::eq(&a[1], &b[1]) && value::eq(&a[2], &b[2])))
                }
                _ => Ok(flag(false)),
            }
        }
        "ismount" => {
            let p = s(0)?;
            let (Ok(a), Ok(b)) = (
                posix_call("posix.stat", &[Value::Str(p.clone())], line),
                posix_call("posix.stat", &[Value::from(join(&p, ".."))], line),
            ) else {
                return Ok(flag(false));
            };
            match (a, b) {
                (Value::Tuple(a), Value::Tuple(b)) => {
                    Ok(flag(!value::eq(&a[2], &b[2]) || value::eq(&a[1], &b[1])))
                }
                _ => Ok(flag(false)),
            }
        }
        "expanduser" => Ok(Value::from(expanduser(&s(0)?))),
        "expandvars" => expandvars(&s(0)?, line),
        "normpath" => Ok(Value::from(normpath(&s(0)?))),
        // "posixpath.walk" calls a function, so generated code calls
        // [`walk`] with a way to call it; as a value it cannot be called.
        "walk" => Err(PyErr::new(
            ErrorKind::TypeError,
            "os.path.walk can only be called directly",
            line,
        )),
        _ => Err(bad(line)),
    }
}

/// `os.path.walk(top, func, arg)`: calls `func(arg, dirname, names)` for
/// each directory, top first; `func` may change `names` to prune the walk.
pub fn walk(
    top: &Value,
    func: &Value,
    arg: &Value,
    call: &mut dyn FnMut(&Value, Vec<Value>) -> PyResult<Value>,
    line: u32,
) -> PyResult<Value> {
    let top_s = text(top, line)?;
    let Ok(names) = listdir(&top_s, line) else {
        return Ok(Value::None);
    };
    let names = Value::list(names);
    call(func, vec![arg.clone(), top.clone(), names.clone()])?;
    let Value::List(l) = names else {
        unreachable!()
    };
    for name in l.to_vec() {
        let Value::Str(n) = &name else { continue };
        if &**n == "." || &**n == ".." {
            continue;
        }
        let full = join(&top_s, n);
        if st_mode(&full, true).map(ifmt) == Some(0o040000) {
            walk(&Value::from(full), func, arg, call, line)?;
        }
    }
    Ok(Value::None)
}

// ---------------------------------------------------------------------------
// getopt, glob, fnmatch

fn getopt(args: &Value, options: &str, line: u32) -> PyResult<Value> {
    let error = |m: String| value::raise(&Value::str("getopt error"), Some(Value::from(m)), line);
    let mut args: Vec<Value> = match args {
        Value::List(l) => l.to_vec(),
        Value::Tuple(t) => t.to_vec(),
        _ => return Err(bad(line)),
    };
    let opts: Vec<char> = options.chars().collect();
    let mut list = Vec::new();
    while let Some(first) = args.first() {
        let a = text(first, line)?;
        if !a.starts_with('-') || &*a == "-" {
            break;
        }
        if &*a == "--" {
            args.remove(0);
            break;
        }
        args.remove(0);
        let mut optstring: Vec<char> = a.chars().skip(1).collect();
        while !optstring.is_empty() {
            let opt = optstring.remove(0);
            let Some(i) = opts.iter().position(|&c| c == opt && c != ':') else {
                return Err(error(format!("option -{opt} not recognized")));
            };
            let optarg = if opts.get(i + 1) == Some(&':') {
                if optstring.is_empty() {
                    if args.is_empty() {
                        return Err(error(format!("option -{opt} requires argument")));
                    }
                    let next = text(&args.remove(0), line)?;
                    optstring = next.chars().collect();
                }
                std::mem::take(&mut optstring)
                    .into_iter()
                    .collect::<String>()
            } else {
                String::new()
            };
            list.push(Value::tuple(vec![
                Value::from(format!("-{opt}")),
                Value::from(optarg),
            ]));
        }
    }
    Ok(Value::tuple(vec![Value::list(list), Value::list(args)]))
}

enum Pat {
    Any,
    One,
    Lit(char),
    Class(bool, Vec<(char, char)>),
}

/// A shell pattern, as `fnmatch.translate` makes it a regular expression.
fn compile(pat: &str) -> Vec<Pat> {
    let p: Vec<char> = pat.chars().collect();
    let n = p.len();
    let mut out = Vec::new();
    let mut i = 0;
    while i < n {
        let c = p[i];
        i += 1;
        match c {
            '*' => out.push(Pat::Any),
            '?' => out.push(Pat::One),
            '[' => {
                let mut j = i;
                if j < n && p[j] == '!' {
                    j += 1;
                }
                if j < n && p[j] == ']' {
                    j += 1;
                }
                while j < n && p[j] != ']' {
                    j += 1;
                }
                if j >= n {
                    out.push(Pat::Lit('['));
                    continue;
                }
                let mut stuff: Vec<char> = p[i..j].to_vec();
                i = j + 1;
                let negate = stuff.first() == Some(&'!');
                if negate {
                    stuff.remove(0);
                } else if stuff.iter().all(|&c| c == '^') {
                    out.push(Pat::Lit('^'));
                    continue;
                } else {
                    while stuff.first() == Some(&'^') {
                        stuff.rotate_left(1);
                    }
                }
                let mut ranges = Vec::new();
                let mut k = 0;
                while k < stuff.len() {
                    if k + 2 < stuff.len() && stuff[k + 1] == '-' {
                        ranges.push((stuff[k], stuff[k + 2]));
                        k += 3;
                    } else {
                        ranges.push((stuff[k], stuff[k]));
                        k += 1;
                    }
                }
                out.push(Pat::Class(negate, ranges));
            }
            c => out.push(Pat::Lit(c)),
        }
    }
    out
}

fn matches(p: &[Pat], s: &[char]) -> bool {
    match p.split_first() {
        None => s.is_empty(),
        Some((Pat::Any, rest)) => (0..=s.len()).any(|k| matches(rest, &s[k..])),
        Some((first, rest)) => {
            let Some((&c, tail)) = s.split_first() else {
                return false;
            };
            let ok = match first {
                Pat::One => true,
                Pat::Lit(l) => *l == c,
                Pat::Class(neg, ranges) => ranges.iter().any(|&(a, b)| a <= c && c <= b) != *neg,
                Pat::Any => unreachable!(),
            };
            ok && matches(rest, tail)
        }
    }
}

pub fn fnmatch(name: &str, pat: &str) -> bool {
    let n: Vec<char> = name.chars().collect();
    matches(&compile(pat), &n)
}

fn has_magic(s: &str) -> bool {
    s.contains(['*', '?', '['])
}

fn glob(pathname: &str, line: u32) -> Vec<String> {
    let exists = |p: &str| fs::metadata(path_of(p)).is_ok();
    if !has_magic(pathname) {
        return if exists(pathname) {
            vec![pathname.to_string()]
        } else {
            Vec::new()
        };
    }
    let (dirname, basename) = split(pathname);
    let dirs = if has_magic(&dirname) {
        glob(&dirname, line)
    } else {
        vec![dirname]
    };
    let mut result = Vec::new();
    for d in dirs {
        if !has_magic(&basename) {
            let isdir = st_mode(&d, true).map(ifmt) == Some(0o040000);
            if !basename.is_empty() || isdir {
                let name = join(&d, &basename);
                if exists(&name) {
                    result.push(name);
                }
            }
        } else {
            let dir = if d.is_empty() { "." } else { &d };
            let Ok(names) = listdir(dir, line) else {
                continue;
            };
            for n in names {
                let Value::Str(n) = n else { continue };
                if (!n.starts_with('.') || basename.starts_with('.')) && fnmatch(&n, &basename) {
                    result.push(join(&d, &n));
                }
            }
        }
    }
    result
}

/// A function of these modules, by canonical name.
pub fn call(name: &str, args: &[Value], line: u32) -> PyResult<Value> {
    let arg = |i: usize| args.get(i).cloned().unwrap_or(Value::None);
    if name.starts_with("posix.") {
        return posix_call(name, args, line);
    }
    if name.starts_with("posixpath.") {
        return posixpath_call(name, args, line);
    }
    if name.starts_with("time.") {
        return time_call(name, args, line);
    }
    if let Some(rest) = name.strip_prefix("stat.") {
        let m = int(&arg(0), line)?;
        let is = |t: i64| Ok(Value::Int((ifmt(m) == t) as i64));
        return match rest {
            "S_IMODE" => Ok(Value::Int(m & 0o7777)),
            "S_IFMT" => Ok(Value::Int(ifmt(m))),
            "S_ISDIR" => is(0o040000),
            "S_ISCHR" => is(0o020000),
            "S_ISBLK" => is(0o060000),
            "S_ISREG" => is(0o100000),
            "S_ISFIFO" => is(0o010000),
            "S_ISLNK" => is(0o120000),
            "S_ISSOCK" => is(0o140000),
            _ => Err(bad(line)),
        };
    }
    match name {
        "getopt.getopt" => getopt(&arg(0), &text(&arg(1), line)?, line),
        "glob.glob" => Ok(Value::list(
            glob(&text(&arg(0), line)?, line)
                .into_iter()
                .map(Value::from)
                .collect(),
        )),
        "fnmatch.fnmatch" => Ok(Value::Int(
            fnmatch(&text(&arg(0), line)?, &text(&arg(1), line)?) as i64,
        )),
        _ => Err(bad(line)),
    }
}

/// `raw_input([prompt])`: ends an open `print` line, writes the prompt to
/// `sys.stdout`, and reads a line from `sys.stdin` without its newline.
pub fn raw_input(prompt: Option<&Value>, line: u32) -> PyResult<Value> {
    let out = crate::files::sys_file(1);
    let Value::File(out) = out else {
        unreachable!()
    };
    if out.softspace() {
        out.write_text("\n", line)?;
        out.set_softspace(false);
    }
    if let Some(p) = prompt {
        out.write_text(&value::to_str(p), line)?;
    }
    let _ = files::call_method(&out, "flush", &[], line);
    match files::sys_file(0) {
        Value::File(f) => f.input_line(line),
        _ => unreachable!(),
    }
}

/// `open(name, mode)`: 1.0.1 needs both arguments, as strings.
pub fn open(name: &Value, mode: &Value, line: u32) -> PyResult<Value> {
    files::open(&text(name, line)?, &text(mode, line)?, line)
}
