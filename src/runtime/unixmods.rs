//! 1.0.1's Unix C modules (0.15.0): `pwd` and `grp`
//! (`Modules/pwdmodule.c`), `select` (`Modules/selectmodule.c`), `fcntl`
//! (`Modules/fcntlmodule.c`) and `socket` (`Modules/socketmodule.c`),
//! written in Rust over the C library the program already links.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::io;
use std::rc::Rc;

use crate::files;
use crate::native::{Native, NativeObj};
use crate::value::{self as pv, Value};
use crate::{ErrorKind, PyErr, PyResult};

// ----- the C library ---------------------------------------------------------

#[repr(C)]
struct Group {
    gr_name: *const c_char,
    gr_passwd: *const c_char,
    gr_gid: u32,
    gr_mem: *const *const c_char,
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[repr(C)]
struct Passwd {
    pw_name: *const c_char,
    pw_passwd: *const c_char,
    pw_uid: u32,
    pw_gid: u32,
    pw_gecos: *const c_char,
    pw_dir: *const c_char,
    pw_shell: *const c_char,
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
#[repr(C)]
struct Passwd {
    pw_name: *const c_char,
    pw_passwd: *const c_char,
    pw_uid: u32,
    pw_gid: u32,
    pw_change: i64,
    pw_class: *const c_char,
    pw_gecos: *const c_char,
    pw_dir: *const c_char,
    pw_shell: *const c_char,
    pw_expire: i64,
}

#[repr(C)]
struct PollFd {
    fd: c_int,
    events: i16,
    revents: i16,
}

const POLLIN: i16 = 1;
const POLLPRI: i16 = 2;
const POLLOUT: i16 = 4;
const POLLERR: i16 = 8;
const POLLHUP: i16 = 16;

unsafe extern "C" {
    fn getpwuid(uid: u32) -> *const Passwd;
    fn getpwnam(name: *const c_char) -> *const Passwd;
    fn setpwent();
    fn getpwent() -> *const Passwd;
    fn endpwent();
    fn getgrgid(gid: u32) -> *const Group;
    fn getgrnam(name: *const c_char) -> *const Group;
    fn setgrent();
    fn getgrent() -> *const Group;
    fn endgrent();
    fn poll(fds: *mut PollFd, n: u64, timeout: c_int) -> c_int;
    fn fcntl(fd: c_int, cmd: c_int, ...) -> c_int;
    fn ioctl(fd: c_int, request: u64, ...) -> c_int;
    fn socket(domain: c_int, kind: c_int, proto: c_int) -> c_int;
    fn bind(fd: c_int, addr: *const u8, len: u32) -> c_int;
    fn connect(fd: c_int, addr: *const u8, len: u32) -> c_int;
    fn listen(fd: c_int, backlog: c_int) -> c_int;
    fn accept(fd: c_int, addr: *mut u8, len: *mut u32) -> c_int;
    fn getsockname(fd: c_int, addr: *mut u8, len: *mut u32) -> c_int;
    fn getpeername(fd: c_int, addr: *mut u8, len: *mut u32) -> c_int;
    fn send(fd: c_int, buf: *const u8, len: usize, flags: c_int) -> isize;
    fn sendto(fd: c_int, buf: *const u8, len: usize, flags: c_int, addr: *const u8, alen: u32) -> isize;
    fn recv(fd: c_int, buf: *mut u8, len: usize, flags: c_int) -> isize;
    fn recvfrom(fd: c_int, buf: *mut u8, len: usize, flags: c_int, addr: *mut u8, alen: *mut u32) -> isize;
    fn setsockopt(fd: c_int, level: c_int, name: c_int, val: *const c_void, len: u32) -> c_int;
    fn getsockopt(fd: c_int, level: c_int, name: c_int, val: *mut c_void, len: *mut u32) -> c_int;
    fn shutdown(fd: c_int, how: c_int) -> c_int;
    fn close(fd: c_int) -> c_int;
    fn dup(fd: c_int) -> c_int;
    fn gethostname(buf: *mut c_char, len: usize) -> c_int;
    fn signal(sig: c_int, handler: usize) -> usize;
}

fn cstr(p: *const c_char) -> Value {
    if p.is_null() {
        return Value::str("");
    }
    // SAFETY: the C library gives NUL-terminated strings.
    files::from_bytes(unsafe { CStr::from_ptr(p) }.to_bytes())
}

fn c_string(s: &str) -> CString {
    CString::new(files::to_bytes(s)).unwrap_or_default()
}

fn raise(exc: &str, value: Value, line: u32) -> PyErr {
    pv::raise(&Value::str(exc), Some(value), line)
}

fn key_error(message: &str, line: u32) -> PyErr {
    PyErr::new(ErrorKind::KeyError, message, line)
}

fn int_arg(v: &Value, format: &str, line: u32) -> PyResult<i64> {
    v.as_int().ok_or_else(|| pv::bad_format(format, line))
}

fn str_arg(v: &Value, format: &str, line: u32) -> PyResult<Rc<str>> {
    match v {
        Value::Str(s) => Ok(s.clone()),
        _ => Err(pv::bad_format(format, line)),
    }
}

fn no_args(args: &[Value], line: u32) -> PyResult<()> {
    if args.is_empty() {
        Ok(())
    } else {
        Err(PyErr::new(ErrorKind::TypeError, "no arguments needed", line))
    }
}

/// The module constants.
pub fn attr(name: &str) -> Option<Value> {
    Some(match name {
        "select.error" => Value::str("select.error"),
        "socket.error" => Value::str("socket.error"),
        "socket.AF_UNIX" => Value::Int(1),
        "socket.AF_INET" => Value::Int(2),
        "socket.SOCK_STREAM" => Value::Int(1),
        "socket.SOCK_DGRAM" => Value::Int(2),
        "socket.SOCK_RAW" => Value::Int(3),
        "socket.SOCK_RDM" => Value::Int(4),
        "socket.SOCK_SEQPACKET" => Value::Int(5),
        _ => return None,
    })
}

/// Calls `pwd.f`, `grp.f`, `fcntl.f` or `socket.f`. `select.select`
/// takes a caller for `fileno` methods: see [`select`].
pub fn call(name: &str, args: &[Value], line: u32) -> PyResult<Value> {
    match name {
        "pwd.getpwuid" => {
            let [a] = args else { return Err(pv::bad_format("i", line)) };
            let uid = int_arg(a, "i", line)?;
            // SAFETY: a C library call; the result is read at once.
            let p = unsafe { getpwuid(uid as u32) };
            if p.is_null() {
                return Err(key_error("getpwuid(): uid not found", line));
            }
            Ok(pwent(p))
        }
        "pwd.getpwnam" => {
            let [a] = args else { return Err(pv::bad_format("s", line)) };
            let n = c_string(&str_arg(a, "s", line)?);
            // SAFETY: as above.
            let p = unsafe { getpwnam(n.as_ptr()) };
            if p.is_null() {
                return Err(key_error("getpwnam(): name not found", line));
            }
            Ok(pwent(p))
        }
        "pwd.getpwall" => {
            no_args(args, line)?;
            let mut out = Vec::new();
            // SAFETY: the standard getpwent loop.
            unsafe {
                setpwent();
                loop {
                    let p = getpwent();
                    if p.is_null() {
                        break;
                    }
                    out.push(pwent(p));
                }
                endpwent();
            }
            Ok(Value::list(out))
        }
        "grp.getgrgid" => {
            let [a] = args else { return Err(pv::bad_format("i", line)) };
            let gid = int_arg(a, "i", line)?;
            // SAFETY: as above.
            let g = unsafe { getgrgid(gid as u32) };
            if g.is_null() {
                return Err(key_error("getgrgid(): gid not found", line));
            }
            Ok(grent(g))
        }
        "grp.getgrnam" => {
            let [a] = args else { return Err(pv::bad_format("s", line)) };
            let n = c_string(&str_arg(a, "s", line)?);
            // SAFETY: as above.
            let g = unsafe { getgrnam(n.as_ptr()) };
            if g.is_null() {
                return Err(key_error("getgrnam(): name not found", line));
            }
            Ok(grent(g))
        }
        "grp.getgrall" => {
            no_args(args, line)?;
            let mut out = Vec::new();
            // SAFETY: the standard getgrent loop.
            unsafe {
                setgrent();
                loop {
                    let g = getgrent();
                    if g.is_null() {
                        break;
                    }
                    out.push(grent(g));
                }
                endgrent();
            }
            Ok(Value::list(out))
        }
        "fcntl.fcntl" | "fcntl.ioctl" => fcntl_call(name == "fcntl.ioctl", args, line),
        "socket.socket" | "socket.fromfd" => {
            let fromfd = name == "socket.fromfd";
            let want = if fromfd { 3 } else { 2 };
            let format = if fromfd { "(iiii)" } else { "(iii)" };
            if args.len() != want && args.len() != want + 1 {
                return Err(pv::bad_format(format, line));
            }
            let ints = args
                .iter()
                .map(|a| int_arg(a, format, line))
                .collect::<PyResult<Vec<i64>>>()?;
            let (fd, rest) = if fromfd {
                // SAFETY: dup of a descriptor number the program gave.
                (unsafe { dup(ints[0] as c_int) }, &ints[1..])
            } else {
                // SAFETY: a plain socket() call.
                (unsafe { socket(ints[0] as c_int, ints[1] as c_int, ints.get(2).copied().unwrap_or(0) as c_int) }, &ints[..])
            };
            if fd < 0 {
                return Err(socket_error(line));
            }
            // [1.0.1] From now on, ignore SIGPIPE and let the error
            // checking do the work.
            // SAFETY: SIGPIPE (13) to SIG_IGN (1).
            unsafe {
                signal(13, 1);
            }
            Ok(new_socket(fd, rest[0] as i32, rest[1] as i32, rest.get(2).copied().unwrap_or(0) as i32))
        }
        "socket.gethostname" => {
            no_args(args, line)?;
            let mut buf = vec![0 as c_char; 1024];
            // SAFETY: the buffer is 1024 bytes and stays NUL-terminated.
            if unsafe { gethostname(buf.as_mut_ptr(), 1023) } < 0 {
                return Err(socket_error(line));
            }
            Ok(cstr(buf.as_ptr()))
        }
        "socket.gethostbyname" => {
            let [a] = args else { return Err(pv::bad_format("s", line)) };
            let ip = setipaddr(&str_arg(a, "s", line)?, line)?;
            Ok(Value::from(format!("{}.{}.{}.{}", ip[0], ip[1], ip[2], ip[3])))
        }
        "socket.getservbyname" => {
            let [n, p] = args else { return Err(pv::bad_format("(ss)", line)) };
            let (n, p) = (str_arg(n, "(ss)", line)?, str_arg(p, "(ss)", line)?);
            getservbyname(&n, &p)
                .map(Value::Int)
                .ok_or_else(|| raise("socket.error", Value::str("service/proto not found"), line))
        }
        _ => Err(PyErr::new(ErrorKind::AttributeError, name, line)),
    }
}

fn pwent(p: *const Passwd) -> Value {
    // SAFETY: a non-null entry from the C library.
    let p = unsafe { &*p };
    Value::tuple(vec![
        cstr(p.pw_name),
        cstr(p.pw_passwd),
        Value::Int(p.pw_uid as i64),
        Value::Int(p.pw_gid as i64),
        cstr(p.pw_gecos),
        cstr(p.pw_dir),
        cstr(p.pw_shell),
    ])
}

fn grent(g: *const Group) -> Value {
    // SAFETY: a non-null entry; gr_mem ends with a null pointer.
    let g = unsafe { &*g };
    let mut members = Vec::new();
    let mut m = g.gr_mem;
    unsafe {
        while !m.is_null() && !(*m).is_null() {
            members.push(cstr(*m));
            m = m.add(1);
        }
    }
    Value::tuple(vec![
        cstr(g.gr_name),
        cstr(g.gr_passwd),
        Value::Int(g.gr_gid as i64),
        Value::list(members),
    ])
}

// ----- fcntl -----------------------------------------------------------------

/// [1.0.1] fcntl_fcntl and fcntl_ioctl: an int or a buffer argument.
fn fcntl_call(ioctl_call: bool, args: &[Value], line: u32) -> PyResult<Value> {
    let what = if ioctl_call { "ioctl" } else { "fcntl" };
    let bad = || pv::bad_format("(iii)", line);
    let fd = args.first().and_then(Value::as_int).ok_or_else(bad)? as c_int;
    let code = args.get(1).and_then(Value::as_int).ok_or_else(bad)?;
    match args.get(2) {
        Some(Value::Str(s)) if args.len() == 3 => {
            let mut buf = files::to_bytes(s);
            if buf.len() > 1024 {
                return Err(PyErr::new(ErrorKind::ValueError, &format!("{what} string arg too long"), line));
            }
            buf.resize(buf.len().max(1024), 0);
            let len = files::to_bytes(s).len();
            // SAFETY: the buffer has room for 1024 bytes, as 1.0.1's.
            let r = unsafe {
                if ioctl_call {
                    ioctl(fd, code as u64, buf.as_mut_ptr())
                } else {
                    fcntl(fd, code as c_int, buf.as_mut_ptr())
                }
            };
            if r < 0 {
                return Err(files::io_error("IOError", &io::Error::last_os_error(), line));
            }
            Ok(files::from_bytes(&buf[..len]))
        }
        other => {
            let arg = match other {
                None if args.len() == 2 => 0,
                Some(v) if args.len() == 3 => v.as_int().ok_or_else(bad)?,
                _ => return Err(bad()),
            };
            // SAFETY: an integer third argument.
            let r = unsafe {
                if ioctl_call {
                    ioctl(fd, code as u64, arg as c_int)
                } else {
                    fcntl(fd, code as c_int, arg as c_int)
                }
            };
            if r < 0 {
                return Err(files::io_error("IOError", &io::Error::last_os_error(), line));
            }
            Ok(Value::Int(r as i64))
        }
    }
}

// ----- select ----------------------------------------------------------------

/// [1.0.1] select_select: the three lists of what is ready, each in order
/// of descriptor. `call` calls an object's `fileno` method.
pub fn select(
    args: &[Value],
    call: &mut dyn FnMut(&Value, Vec<Value>) -> PyResult<Value>,
    line: u32,
) -> PyResult<Value> {
    let timeout_ms: c_int = match args {
        [_, _, _] => -1,
        [_, _, _, Value::None] => -1,
        [_, _, _, t] => match t {
            Value::Int(i) => (*i as f64 * 1000.0) as c_int,
            Value::Float(x) => (x * 1000.0) as c_int,
            _ => return Err(PyErr::new(ErrorKind::TypeError, "timeout must be float or None", line)),
        },
        _ => return Err(pv::bad_format("(OOO)", line)),
    };
    let mut lists = Vec::new();
    for l in &args[..3] {
        match l {
            Value::List(l) => lists.push(l.to_vec()),
            _ => return Err(pv::bad_argument(line)),
        }
    }
    // [1.0.1] fd2obj: the object last given for each descriptor.
    let mut objs: std::collections::BTreeMap<i64, Value> = std::collections::BTreeMap::new();
    let mut fds: Vec<Vec<i64>> = Vec::new();
    for l in &lists {
        let mut these = Vec::new();
        for o in l {
            let fd = fileno(o, call, line)?;
            if fd >= 1024 {
                return Err(pv::raise(&Value::str("SystemError"), Some(Value::str("FD_SETSIZE too low in select()")), line));
            }
            objs.insert(fd, o.clone());
            these.push(fd);
        }
        fds.push(these);
    }
    let mut polls: Vec<PollFd> = Vec::new();
    for fd in objs.keys() {
        let mut events = 0;
        if fds[0].contains(fd) {
            events |= POLLIN;
        }
        if fds[1].contains(fd) {
            events |= POLLOUT;
        }
        if fds[2].contains(fd) {
            events |= POLLPRI;
        }
        polls.push(PollFd { fd: *fd as c_int, events, revents: 0 });
    }
    crate::files::flush_stdout();
    // SAFETY: the array lives across the call.
    let n = unsafe { poll(polls.as_mut_ptr(), polls.len() as u64, timeout_ms) };
    if n < 0 {
        return Err(files::io_error("select.error", &io::Error::last_os_error(), line));
    }
    let mut out = vec![Vec::new(), Vec::new(), Vec::new()];
    for p in &polls {
        let fd = p.fd as i64;
        let obj = &objs[&fd];
        let r = p.revents;
        if fds[0].contains(&fd) && r & (POLLIN | POLLHUP | POLLERR) != 0 {
            out[0].push(obj.clone());
        }
        if fds[1].contains(&fd) && r & (POLLOUT | POLLERR) != 0 {
            out[1].push(obj.clone());
        }
        if fds[2].contains(&fd) && r & POLLPRI != 0 {
            out[2].push(obj.clone());
        }
    }
    Ok(Value::tuple(out.into_iter().map(Value::list).collect()))
}

/// An int, or what the object's `fileno()` gives.
fn fileno(
    o: &Value,
    call: &mut dyn FnMut(&Value, Vec<Value>) -> PyResult<Value>,
    line: u32,
) -> PyResult<i64> {
    if let Value::Int(i) = o {
        return Ok(*i);
    }
    let r = match o {
        Value::File(_) | Value::Native(_) => pv::call_method(o, "fileno", &[], line),
        _ => match pv::getattr(o, "fileno", line) {
            Ok(m) => call(&m, Vec::new()),
            Err(_) => return Err(pv::bad_argument(line)),
        },
    };
    match r {
        Ok(Value::Int(i)) => Ok(i),
        Ok(_) => Err(pv::bad_argument(line)),
        Err(e) if e.name.as_ref() == "AttributeError" => Err(pv::bad_argument(line)),
        Err(e) => Err(e),
    }
}

// ----- socket ----------------------------------------------------------------

fn socket_error(line: u32) -> PyErr {
    files::io_error("socket.error", &io::Error::last_os_error(), line)
}

/// [1.0.1] setipaddr: "" is any address, "<broadcast>" the broadcast
/// address, dotted numbers themselves, anything else a host name.
fn setipaddr(name: &str, line: u32) -> PyResult<[u8; 4]> {
    if name.is_empty() {
        return Ok([0, 0, 0, 0]);
    }
    if name == "<broadcast>" {
        return Ok([255, 255, 255, 255]);
    }
    let parts: Vec<&str> = name.split('.').collect();
    if parts.len() == 4
        && let Ok(nums) = parts.iter().map(|p| p.trim_start().parse::<i64>()).collect::<Result<Vec<_>, _>>()
        && nums.iter().all(|n| (0..=255).contains(n))
    {
        return Ok([nums[0] as u8, nums[1] as u8, nums[2] as u8, nums[3] as u8]);
    }
    use std::net::ToSocketAddrs;
    match (name, 0).to_socket_addrs() {
        Ok(addrs) => {
            for a in addrs {
                if let std::net::SocketAddr::V4(v4) = a {
                    return Ok(v4.ip().octets());
                }
            }
            Err(raise("socket.error", Value::str("host not found"), line))
        }
        Err(_) => Err(raise("socket.error", Value::str("host not found"), line)),
    }
}

/// `/etc/services`, read as getservbyname does.
fn getservbyname(name: &str, proto: &str) -> Option<i64> {
    let text = std::fs::read_to_string("/etc/services").ok()?;
    for l in text.lines() {
        let l = l.split('#').next().unwrap_or("");
        let mut words = l.split_whitespace();
        let (Some(n), Some(pp)) = (words.next(), words.next()) else {
            continue;
        };
        let Some((port, p)) = pp.split_once('/') else {
            continue;
        };
        if p == proto && (n == name || words.any(|a| a == name)) {
            return port.parse().ok();
        }
    }
    None
}

#[cfg(any(target_os = "linux", target_os = "android"))]
const SOL_SOCKET: c_int = 1;
#[cfg(any(target_os = "linux", target_os = "android"))]
const SO_BROADCAST: c_int = 6;
#[cfg(not(any(target_os = "linux", target_os = "android")))]
const SOL_SOCKET: c_int = 0xffff;
#[cfg(not(any(target_os = "linux", target_os = "android")))]
const SO_BROADCAST: c_int = 0x20;

/// A `sockaddr_in` or `sockaddr_un` in the platform's layout: BSDs
/// start with a length byte and a one-byte family, Linux with a
/// two-byte family.
fn sockaddr_family(family: u8, len: usize) -> Vec<u8> {
    if cfg!(any(target_os = "linux", target_os = "android")) {
        vec![family, 0]
    } else {
        vec![len as u8, family]
    }
}

fn family_of(buf: &[u8]) -> u8 {
    if cfg!(any(target_os = "linux", target_os = "android")) {
        buf[0]
    } else {
        buf[1]
    }
}

/// A socket object (`sockobject`).
struct SockObj {
    fd: std::cell::Cell<c_int>,
    family: i32,
    kind: i32,
    proto: i32,
}

impl Drop for SockObj {
    fn drop(&mut self) {
        // [1.0.1] sock_dealloc closes the descriptor.
        let fd = self.fd.get();
        if fd >= 0 {
            // SAFETY: the object owns its descriptor.
            unsafe {
                close(fd);
            }
        }
    }
}

fn new_socket(fd: c_int, family: i32, kind: i32, proto: i32) -> Value {
    Value::Native(Rc::new(SockObj { fd: std::cell::Cell::new(fd), family, kind, proto }))
}

impl SockObj {
    /// [1.0.1] getsockaddrarg.
    fn addr_arg(&self, a: &Value, line: u32) -> PyResult<Vec<u8>> {
        match self.family {
            1 => {
                let Value::Str(p) = a else { return Err(pv::bad_format("s#", line)) };
                let path = files::to_bytes(p);
                let room = if cfg!(any(target_os = "linux", target_os = "android")) { 108 } else { 104 };
                if path.len() > room {
                    return Err(raise("socket.error", Value::str("AF_UNIX path too long"), line));
                }
                let mut b = sockaddr_family(1, 2 + path.len());
                b.extend_from_slice(&path);
                Ok(b)
            }
            2 => {
                let Value::Tuple(t) = a else { return Err(pv::bad_format("(si)", line)) };
                let (Some(Value::Str(host)), Some(Value::Int(port)), 2) = (t.first(), t.get(1), t.len()) else {
                    return Err(pv::bad_format("(si)", line));
                };
                let ip = setipaddr(host, line)?;
                let mut b = sockaddr_family(2, 16);
                b.extend_from_slice(&(*port as u16).to_be_bytes());
                b.extend_from_slice(&ip);
                b.extend_from_slice(&[0; 8]);
                Ok(b)
            }
            _ => Err(raise("socket.error", Value::str("getsockaddrarg: bad family"), line)),
        }
    }

    fn addr_len(&self, line: u32) -> PyResult<u32> {
        match self.family {
            1 => Ok(110),
            2 => Ok(16),
            _ => Err(raise("socket.error", Value::str("getsockaddrarg: bad family"), line)),
        }
    }
}

/// [1.0.1] makesockaddr.
fn make_sockaddr(buf: &[u8], len: u32, line: u32) -> PyResult<Value> {
    if len == 0 {
        return Ok(Value::None);
    }
    match family_of(buf) {
        2 => {
            let port = u16::from_be_bytes([buf[2], buf[3]]);
            Ok(Value::tuple(vec![
                Value::from(format!("{}.{}.{}.{}", buf[4], buf[5], buf[6], buf[7])),
                Value::Int(port as i64),
            ]))
        }
        1 => {
            let path = &buf[2..(len as usize).min(buf.len())];
            let end = path.iter().position(|&b| b == 0).unwrap_or(path.len());
            Ok(files::from_bytes(&path[..end]))
        }
        _ => Err(raise("socket.error", Value::str("return unknown socket address type"), line)),
    }
}

/// `(i)` or `(ii)`: a count or flag and optional flags.
fn int_and_flags(args: &[Value], line: u32) -> PyResult<(i64, c_int)> {
    match args {
        [Value::Int(n)] => Ok((*n, 0)),
        [Value::Int(n), Value::Int(f)] => Ok((*n, *f as c_int)),
        _ => Err(pv::bad_format("(ii)", line)),
    }
}

impl NativeObj for SockObj {
    fn type_name(&self) -> &'static str {
        "socket"
    }
    fn methods(&self) -> &'static [&'static str] {
        &[
            "accept", "avail", "allowbroadcast", "setsockopt", "getsockopt", "bind", "close",
            "connect", "fileno", "getsockname", "getpeername", "listen", "makefile", "recv",
            "recvfrom", "send", "sendto", "shutdown",
        ]
    }
    fn call_method(&self, _me: &Native, name: &str, args: &[Value], line: u32) -> PyResult<Value> {
        let fd = self.fd.get();
        let ok = |r: c_int| if r < 0 { Err(socket_error(line)) } else { Ok(Value::None) };
        match name {
            "accept" => {
                no_args(args, line)?;
                let mut buf = [0u8; 256];
                let mut len = self.addr_len(line)?;
                crate::files::flush_stdout();
                // SAFETY: a 256-byte address buffer.
                let newfd = unsafe { accept(fd, buf.as_mut_ptr(), &mut len) };
                if newfd < 0 {
                    return Err(socket_error(line));
                }
                let sock = new_socket(newfd, self.family, self.kind, self.proto);
                Ok(Value::tuple(vec![sock, make_sockaddr(&buf, len, line)?]))
            }
            "avail" => {
                no_args(args, line)?;
                let mut p = PollFd { fd, events: POLLIN, revents: 0 };
                // SAFETY: one entry, no wait.
                let n = unsafe { poll(&mut p, 1, 0) };
                if n < 0 {
                    return Err(socket_error(line));
                }
                Ok(Value::Int((n != 0) as i64))
            }
            "allowbroadcast" => {
                let [Value::Int(flag)] = args else { return Err(pv::bad_format("i", line)) };
                let flag = *flag as c_int;
                // SAFETY: an int option.
                ok(unsafe { setsockopt(fd, SOL_SOCKET, SO_BROADCAST, &flag as *const c_int as *const c_void, 4) })
            }
            "setsockopt" => match args {
                [Value::Int(l), Value::Int(n), Value::Int(flag)] => {
                    let flag = *flag as c_int;
                    // SAFETY: an int option.
                    ok(unsafe { setsockopt(fd, *l as c_int, *n as c_int, &flag as *const c_int as *const c_void, 4) })
                }
                [Value::Int(l), Value::Int(n), Value::Str(s)] => {
                    let b = files::to_bytes(s);
                    // SAFETY: a buffer option.
                    ok(unsafe { setsockopt(fd, *l as c_int, *n as c_int, b.as_ptr() as *const c_void, b.len() as u32) })
                }
                _ => Err(pv::bad_format("(iis#)", line)),
            },
            "getsockopt" => match args {
                [Value::Int(l), Value::Int(n)] => {
                    let mut flag: c_int = 0;
                    let mut size = 4u32;
                    // SAFETY: an int option.
                    if unsafe { getsockopt(fd, *l as c_int, *n as c_int, &mut flag as *mut c_int as *mut c_void, &mut size) } < 0 {
                        return Err(socket_error(line));
                    }
                    Ok(Value::Int(flag as i64))
                }
                [Value::Int(l), Value::Int(n), Value::Int(len)] => {
                    if *len <= 0 || *len > 1024 {
                        return Err(raise("socket.error", Value::str("getsockopt buflen out of range"), line));
                    }
                    let mut buf = vec![0u8; *len as usize];
                    let mut size = *len as u32;
                    // SAFETY: a buffer of `len` bytes.
                    if unsafe { getsockopt(fd, *l as c_int, *n as c_int, buf.as_mut_ptr() as *mut c_void, &mut size) } < 0 {
                        return Err(socket_error(line));
                    }
                    buf.truncate(size as usize);
                    Ok(files::from_bytes(&buf))
                }
                _ => Err(pv::bad_format("(iii)", line)),
            },
            "bind" | "connect" => {
                let a = match args {
                    [a] => a.clone(),
                    _ => Value::tuple(args.to_vec()),
                };
                let addr = self.addr_arg(&a, line)?;
                // SAFETY: the address buffer lives across the call.
                ok(unsafe {
                    if name == "bind" {
                        bind(fd, addr.as_ptr(), addr.len() as u32)
                    } else {
                        connect(fd, addr.as_ptr(), addr.len() as u32)
                    }
                })
            }
            "close" => {
                no_args(args, line)?;
                // SAFETY: closes the object's own descriptor once.
                unsafe {
                    close(fd);
                }
                self.fd.set(-1);
                Ok(Value::None)
            }
            "fileno" => {
                no_args(args, line)?;
                Ok(Value::Int(fd as i64))
            }
            "getsockname" | "getpeername" => {
                no_args(args, line)?;
                let mut buf = [0u8; 256];
                let mut len = self.addr_len(line)?;
                // SAFETY: a 256-byte address buffer.
                let r = unsafe {
                    if name == "getsockname" {
                        getsockname(fd, buf.as_mut_ptr(), &mut len)
                    } else {
                        getpeername(fd, buf.as_mut_ptr(), &mut len)
                    }
                };
                if r < 0 {
                    return Err(socket_error(line));
                }
                make_sockaddr(&buf, len, line)
            }
            "listen" | "shutdown" => {
                let [Value::Int(n)] = args else { return Err(pv::bad_format("i", line)) };
                // SAFETY: plain calls on the descriptor.
                ok(unsafe {
                    if name == "listen" {
                        listen(fd, *n as c_int)
                    } else {
                        shutdown(fd, *n as c_int)
                    }
                })
            }
            "makefile" => {
                let [Value::Str(mode)] = args else { return Err(pv::bad_format("s", line)) };
                // SAFETY: the file object takes the duplicate.
                let d = unsafe { dup(fd) };
                if d < 0 {
                    return Err(socket_error(line));
                }
                Ok(files::from_fd(d, "<socket>", mode))
            }
            "recv" | "recvfrom" => {
                let (n, flags) = int_and_flags(args, line)?;
                let mut buf = vec![0u8; n.max(0) as usize];
                let mut addr = [0u8; 256];
                let mut alen = if name == "recvfrom" { self.addr_len(line)? } else { 0 };
                crate::files::flush_stdout();
                // SAFETY: buffers of the given sizes.
                let got = unsafe {
                    if name == "recv" {
                        recv(fd, buf.as_mut_ptr(), buf.len(), flags)
                    } else {
                        recvfrom(fd, buf.as_mut_ptr(), buf.len(), flags, addr.as_mut_ptr(), &mut alen)
                    }
                };
                if got < 0 {
                    return Err(socket_error(line));
                }
                buf.truncate(got as usize);
                let data = files::from_bytes(&buf);
                if name == "recv" {
                    Ok(data)
                } else {
                    Ok(Value::tuple(vec![data, make_sockaddr(&addr, alen, line)?]))
                }
            }
            "send" => {
                let (data, flags) = match args {
                    [Value::Str(s)] => (s.clone(), 0),
                    [Value::Str(s), Value::Int(f)] => (s.clone(), *f as c_int),
                    _ => return Err(pv::bad_format("(s#i)", line)),
                };
                let b = files::to_bytes(&data);
                // SAFETY: the buffer lives across the call.
                if unsafe { send(fd, b.as_ptr(), b.len(), flags) } < 0 {
                    return Err(socket_error(line));
                }
                Ok(Value::None)
            }
            "sendto" => {
                let (data, flags, a) = match args {
                    [Value::Str(s), a] => (s.clone(), 0, a),
                    [Value::Str(s), Value::Int(f), a] => (s.clone(), *f as c_int, a),
                    _ => return Err(pv::bad_format("(s#iO)", line)),
                };
                let addr = self.addr_arg(a, line)?;
                let b = files::to_bytes(&data);
                // SAFETY: both buffers live across the call.
                if unsafe { sendto(fd, b.as_ptr(), b.len(), flags, addr.as_ptr(), addr.len() as u32) } < 0 {
                    return Err(socket_error(line));
                }
                Ok(Value::None)
            }
            _ => Err(PyErr::new(ErrorKind::AttributeError, name, line)),
        }
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

// ----- posix: descriptors and processes ----------------------------------------

unsafe extern "C" {
    fn nice(inc: c_int) -> c_int;
    fn uname(buf: *mut u8) -> c_int;
    fn times(buf: *mut i64) -> i64;
    fn sysconf(name: c_int) -> i64;
    fn execv(path: *const c_char, argv: *const *const c_char) -> c_int;
    fn execve(path: *const c_char, argv: *const *const c_char, envp: *const *const c_char) -> c_int;
    fn fork() -> c_int;
    fn setuid(uid: u32) -> c_int;
    fn setgid(gid: u32) -> c_int;
    fn setpgid(pid: c_int, pgid: c_int) -> c_int;
    fn setsid() -> c_int;
    fn tcgetpgrp(fd: c_int) -> c_int;
    fn tcsetpgrp(fd: c_int, pgid: c_int) -> c_int;
    fn waitpid(pid: c_int, status: *mut c_int, options: c_int) -> c_int;
    fn open(path: *const c_char, flags: c_int, ...) -> c_int;
    fn lseek(fd: c_int, pos: i64, how: c_int) -> i64;
    fn read(fd: c_int, buf: *mut u8, n: usize) -> isize;
    fn write(fd: c_int, buf: *const u8, n: usize) -> isize;
    fn pipe(fds: *mut c_int) -> c_int;
    #[link_name = "_exit"]
    fn c_exit(status: c_int) -> !;
}

/// [1.0.1] posix._exit: ends the process at once; output that stdio
/// still holds is lost, as in C (0.15.0).
pub fn exit_now(status: i64) -> ! {
    // SAFETY: `_exit` takes a plain number and does not return.
    unsafe { c_exit(status as c_int) }
}

#[cfg(any(target_os = "linux", target_os = "android"))]
const UTS_FIELD: usize = 65;
#[cfg(not(any(target_os = "linux", target_os = "android")))]
const UTS_FIELD: usize = 256;
#[cfg(any(target_os = "linux", target_os = "android"))]
const SC_CLK_TCK: c_int = 2;
#[cfg(not(any(target_os = "linux", target_os = "android")))]
const SC_CLK_TCK: c_int = 3;

fn posix_error(line: u32) -> PyErr {
    files::io_error("posix.error", &io::Error::last_os_error(), line)
}

/// `argv` as C strings ending with a null pointer.
fn c_list(items: &[Value], format: &str, line: u32) -> PyResult<(Vec<CString>, Vec<*const c_char>)> {
    let strings = items
        .iter()
        .map(|v| str_arg(v, format, line).map(|s| c_string(&s)))
        .collect::<PyResult<Vec<CString>>>()?;
    let mut ptrs: Vec<*const c_char> = strings.iter().map(|s| s.as_ptr()).collect();
    ptrs.push(std::ptr::null());
    Ok((strings, ptrs))
}

fn seq_items(v: &Value) -> Option<Vec<Value>> {
    match v {
        Value::List(l) => Some(l.to_vec()),
        Value::Tuple(t) => Some(t.to_vec()),
        _ => None,
    }
}

/// The `posix` functions on descriptors and processes (0.15.0), or `None`
/// for a name that is not one of them.
pub fn posix_call(name: &str, args: &[Value], line: u32) -> Option<PyResult<Value>> {
    let ints = |format: &str| -> PyResult<Vec<i64>> {
        args.iter().map(|a| int_arg(a, format, line)).collect()
    };
    let none = |r: c_int| if r < 0 { Err(posix_error(line)) } else { Ok(Value::None) };
    let int = |r: i64| if r < 0 { Err(posix_error(line)) } else { Ok(Value::Int(r)) };
    Some((|| -> PyResult<Value> {
        match name {
            "nice" => {
                let [Value::Int(inc)] = args else { return Err(pv::bad_format("i", line)) };
                // SAFETY: plain C calls.
                int(unsafe { nice(*inc as c_int) } as i64)
            }
            "uname" => {
                no_args(args, line)?;
                let mut buf = vec![0u8; UTS_FIELD * 6];
                // SAFETY: the buffer is at least one utsname.
                if unsafe { uname(buf.as_mut_ptr()) } < 0 {
                    return Err(posix_error(line));
                }
                let field = |i: usize| cstr(buf[i * UTS_FIELD..].as_ptr() as *const c_char);
                Ok(Value::tuple((0..5).map(field).collect()))
            }
            "times" => {
                no_args(args, line)?;
                let mut t = [0i64; 4];
                // SAFETY: struct tms is four clock_t.
                unsafe {
                    times(t.as_mut_ptr());
                }
                let hz = unsafe { sysconf(SC_CLK_TCK) }.max(1) as f64;
                Ok(Value::tuple(t.iter().map(|&x| Value::Float(x as f64 / hz)).collect()))
            }
            "execv" | "execve" => {
                let want = if name == "execv" { 2 } else { 3 };
                let format = if name == "execv" { "(sO)" } else { "(sOO)" };
                if args.len() != want {
                    return Err(pv::bad_format(format, line));
                }
                let path = c_string(&str_arg(&args[0], format, line)?);
                // [1.0.1] posix_execv: err_badarg; posix_execve names it.
                let Some(items) = seq_items(&args[1]) else {
                    if name == "execv" {
                        return Err(pv::bad_argument(line));
                    }
                    return Err(PyErr::new(ErrorKind::TypeError, "argv must be tuple or list", line));
                };
                // [1.0.1] No flush: what the program printed and stdio
                // still holds is lost, as with exec in C.
                let (_keep, argv) = c_list(&items, "s", line)?;
                if name == "execv" {
                    // SAFETY: NUL-terminated strings and a null-ended list.
                    unsafe {
                        execv(path.as_ptr(), argv.as_ptr());
                    }
                } else {
                    let Value::Dict(env) = &args[2] else {
                        return Err(PyErr::new(ErrorKind::TypeError, "env must be dictionary", line));
                    };
                    let mut pairs = Vec::new();
                    for (k, v) in env.items_vec() {
                        let k = str_arg(&k, "s;non-string key in env", line)
                            .map_err(|_| PyErr::new(ErrorKind::TypeError, "non-string key in env", line))?;
                        let v = str_arg(&v, "s;non-string value in env", line)
                            .map_err(|_| PyErr::new(ErrorKind::TypeError, "non-string value in env", line))?;
                        pairs.push(Value::from(format!("{k}={v}")));
                    }
                    let (_keep_env, envp) = c_list(&pairs, "s", line)?;
                    // SAFETY: as above.
                    unsafe {
                        execve(path.as_ptr(), argv.as_ptr(), envp.as_ptr());
                    }
                }
                Err(posix_error(line))
            }
            "fork" => {
                no_args(args, line)?;
                // [1.0.1] No flush: the child gets a copy of what stdio
                // holds, as with fork in C.
                // SAFETY: the runtime has one thread.
                int(unsafe { fork() } as i64)
            }
            "setuid" | "setgid" => {
                let [Value::Int(id)] = args else { return Err(pv::bad_format("i", line)) };
                // SAFETY: plain C calls.
                none(unsafe { if name == "setuid" { setuid(*id as u32) } else { setgid(*id as u32) } })
            }
            "setpgrp" => {
                no_args(args, line)?;
                // SAFETY: plain C call.
                none(unsafe { setpgid(0, 0) })
            }
            "setsid" => {
                no_args(args, line)?;
                // SAFETY: plain C call.
                none(unsafe { setsid() })
            }
            "setpgid" | "tcsetpgrp" => {
                let v = ints("(ii)")?;
                if v.len() != 2 {
                    return Err(pv::bad_format("(ii)", line));
                }
                // SAFETY: plain C calls.
                none(unsafe {
                    if name == "setpgid" {
                        setpgid(v[0] as c_int, v[1] as c_int)
                    } else {
                        tcsetpgrp(v[0] as c_int, v[1] as c_int)
                    }
                })
            }
            "tcgetpgrp" => {
                let [Value::Int(fd)] = args else { return Err(pv::bad_format("i", line)) };
                // SAFETY: plain C call.
                int(unsafe { tcgetpgrp(*fd as c_int) } as i64)
            }
            "wait" | "waitpid" => {
                let (pid, options) = if name == "wait" {
                    no_args(args, line)?;
                    (-1, 0)
                } else {
                    let v = ints("(ii)")?;
                    if v.len() != 2 {
                        return Err(pv::bad_format("(ii)", line));
                    }
                    (v[0] as c_int, v[1] as c_int)
                };
                let mut status: c_int = 0;
                // SAFETY: `status` lives across the call.
                let r = unsafe { waitpid(pid, &mut status, options) };
                if r < 0 {
                    return Err(posix_error(line));
                }
                Ok(Value::tuple(vec![Value::Int(r as i64), Value::Int(status as i64)]))
            }
            "open" => {
                let (path, flag, mode) = match args {
                    [Value::Str(p), Value::Int(f)] => (p, *f, 0o777),
                    [Value::Str(p), Value::Int(f), Value::Int(m)] => (p, *f, *m),
                    _ => return Err(pv::bad_format("(sii)", line)),
                };
                let p = c_string(path);
                // SAFETY: a NUL-terminated path.
                int(unsafe { open(p.as_ptr(), flag as c_int, mode as c_int) } as i64)
            }
            "close" => {
                let [Value::Int(fd)] = args else { return Err(pv::bad_format("i", line)) };
                // SAFETY: plain C call.
                none(unsafe { close(*fd as c_int) })
            }
            "dup" => {
                let [Value::Int(fd)] = args else { return Err(pv::bad_format("i", line)) };
                // SAFETY: plain C call.
                int(unsafe { dup(*fd as c_int) } as i64)
            }
            "lseek" => {
                let v = ints("(ili)")?;
                if v.len() != 3 {
                    return Err(pv::bad_format("(ili)", line));
                }
                // SAFETY: plain C call.
                int(unsafe { lseek(v[0] as c_int, v[1], v[2] as c_int) })
            }
            "read" => {
                let v = ints("(ii)")?;
                if v.len() != 2 {
                    return Err(pv::bad_format("(ii)", line));
                }
                let mut buf = vec![0u8; v[1].max(0) as usize];
                // SAFETY: the buffer holds `size` bytes.
                let n = unsafe { read(v[0] as c_int, buf.as_mut_ptr(), buf.len()) };
                if n < 0 {
                    return Err(posix_error(line));
                }
                buf.truncate(n as usize);
                Ok(files::from_bytes(&buf))
            }
            "write" => {
                let [Value::Int(fd), Value::Str(s)] = args else { return Err(pv::bad_format("(is#)", line)) };
                let b = files::to_bytes(s);
                // SAFETY: the buffer lives across the call.
                int(unsafe { write(*fd as c_int, b.as_ptr(), b.len()) } as i64)
            }
            "fstat" => {
                use std::os::unix::io::FromRawFd;
                let [Value::Int(fd)] = args else { return Err(pv::bad_format("i", line)) };
                // SAFETY: the File is never dropped, so the descriptor stays open.
                let f = std::mem::ManuallyDrop::new(unsafe { std::fs::File::from_raw_fd(*fd as c_int) });
                f.metadata()
                    .map(|m| crate::os::stat_tuple(&m))
                    .map_err(|e| files::io_error("posix.error", &e, line))
            }
            "fdopen" => {
                let [Value::Int(fd), Value::Str(mode)] = args else { return Err(pv::bad_format("(is)", line)) };
                Ok(files::from_fd(*fd as c_int, "(fdopen)", mode))
            }
            "pipe" => {
                if !args.is_empty() {
                    return Err(pv::bad_format("", line));
                }
                let mut fds = [0 as c_int; 2];
                // SAFETY: room for two descriptors.
                if unsafe { pipe(fds.as_mut_ptr()) } < 0 {
                    return Err(posix_error(line));
                }
                Ok(Value::tuple(vec![Value::Int(fds[0] as i64), Value::Int(fds[1] as i64)]))
            }
            _ => Err(PyErr::new(ErrorKind::AttributeError, name, line)),
        }
    })())
    .filter(|r| !matches!(r, Err(e) if e.name.as_ref() == "AttributeError" && !POSIX_EXTRA.contains(&name)))
}

/// The `posix` functions [`posix_call`] adds.
pub const POSIX_EXTRA: &[&str] = &[
    "nice", "uname", "times", "execv", "execve", "fork", "setuid", "setgid", "setpgrp", "setsid",
    "setpgid", "tcgetpgrp", "tcsetpgrp", "wait", "waitpid", "open", "close", "dup", "lseek",
    "read", "write", "fstat", "fdopen", "pipe",
];
