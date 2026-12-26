//! File objects (0.7.0), as Python 1.0.1's `Objects/fileobject.c` has
//! them: `open(name, mode)`, `sys.stdin`, `sys.stdout`, `sys.stderr` and
//! `posix.popen`, with the methods `close flush fileno isatty read readline
//! readlines seek tell write writelines`.
//!
//! A file is a C `FILE *` in 1.0.1. Here a [`Handle`] buffers like stdio:
//! reads fill a buffer, writes collect in one, a switch between the two
//! flushes or seeks back, and `sys.stderr` writes at once. Strings are byte
//! strings (D22), so bytes become the characters 0-255 and back.
//!
//! `print` writes to whatever `sys.stdout` holds, with the soft space kept
//! on the file object, as in 1.0.1's `writeobject` and `softspace`.

use std::cell::{Cell, RefCell};
use std::fs;
use std::io::{self, IsTerminal, Read, Seek, SeekFrom, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::rc::{Rc, Weak};

use crate::value::{self, Value};
use crate::{ErrorKind, PyErr, PyResult};

/// A file object.
pub struct FileObj {
    pub name: Rc<str>,
    pub mode: Rc<str>,
    handle: RefCell<Option<Handle>>,
    softspace: Cell<bool>,
}

enum Inner {
    Disk(fs::File),
    Stdin,
    Stdout,
    Stderr,
    PipeRead(Child, ChildStdout),
    PipeWrite(Child, ChildStdin),
}

struct Handle {
    inner: Inner,
    readable: bool,
    writable: bool,
    rbuf: Vec<u8>,
    rpos: usize,
    wbuf: Vec<u8>,
}

const BUFSIZ: usize = 8192;

/// 1.0.1's `err_errno(IOError)`: the value is `(errno, strerror)`.
pub fn io_error(exc: &str, e: &io::Error, line: u32) -> PyErr {
    let errno = e.raw_os_error().unwrap_or(22) as i64;
    let mut msg = e.to_string();
    if let Some(i) = msg.find(" (os error ") {
        msg.truncate(i);
    }
    if e.raw_os_error().is_none() && msg.is_empty() {
        msg = "Invalid argument".to_string();
    }
    value::raise(
        &Value::str(exc),
        Some(Value::tuple(vec![Value::Int(errno), Value::from(msg)])),
        line,
    )
}

fn errno_error(exc: &str, errno: i32, line: u32) -> PyErr {
    io_error(exc, &io::Error::from_raw_os_error(errno), line)
}

fn closed(line: u32) -> PyErr {
    PyErr::new(ErrorKind::ValueError, "I/O operation on closed file", line)
}

/// Characters 0-255 as bytes; anything wider (only from a binding) as
/// UTF-8, as `Out` always did.
pub fn to_bytes(s: &str) -> Vec<u8> {
    if s.is_ascii() {
        return s.as_bytes().to_vec();
    }
    let mut bytes = Vec::with_capacity(s.len());
    let mut buf = [0u8; 4];
    for c in s.chars() {
        match u8::try_from(c as u32) {
            Ok(b) => bytes.push(b),
            Err(_) => bytes.extend_from_slice(c.encode_utf8(&mut buf).as_bytes()),
        }
    }
    bytes
}

/// Bytes as a byte string (D22).
pub fn from_bytes(b: &[u8]) -> Value {
    if b.is_ascii() {
        // ASCII bytes are valid UTF-8.
        Value::from(String::from_utf8(b.to_vec()).unwrap_or_default())
    } else {
        Value::from(b.iter().map(|&c| c as char).collect::<String>())
    }
}

/// A path from a byte string.
pub fn path_of(s: &str) -> std::path::PathBuf {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        std::path::PathBuf::from(std::ffi::OsStr::from_bytes(&to_bytes(s)))
    }
    #[cfg(not(unix))]
    {
        std::path::PathBuf::from(s)
    }
}

/// A file name from the system as a byte string.
pub fn name_of(p: &std::ffi::OsStr) -> Value {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        from_bytes(p.as_bytes())
    }
    #[cfg(not(unix))]
    {
        Value::from(p.to_string_lossy().into_owned())
    }
}

impl Handle {
    fn new(inner: Inner, readable: bool, writable: bool) -> Self {
        Handle {
            inner,
            readable,
            writable,
            rbuf: Vec::new(),
            rpos: 0,
            wbuf: Vec::new(),
        }
    }

    fn unread(&self) -> usize {
        self.rbuf.len() - self.rpos
    }

    fn flush(&mut self) -> io::Result<()> {
        if self.wbuf.is_empty() {
            return Ok(());
        }
        let data = std::mem::take(&mut self.wbuf);
        let r = match &mut self.inner {
            Inner::Disk(f) => f.write_all(&data).and_then(|_| f.flush()),
            Inner::Stdout => {
                let mut o = io::stdout().lock();
                o.write_all(&data).and_then(|_| o.flush())
            }
            Inner::Stderr => io::stderr().lock().write_all(&data),
            Inner::PipeWrite(_, w) => w.write_all(&data).and_then(|_| w.flush()),
            Inner::Stdin | Inner::PipeRead(..) => Err(io::Error::from_raw_os_error(9)),
        };
        match &self.inner {
            // A closed standard output is not an error the program can
            // observe, as before 0.7.0.
            Inner::Stdout | Inner::Stderr => Ok(()),
            _ => r,
        }
    }

    /// Fills the read buffer; false at the end of the file or on an error
    /// (1.0.1 does not check read errors).
    fn fill(&mut self) -> bool {
        if self.rpos < self.rbuf.len() {
            return true;
        }
        if !self.readable || self.flush().is_err() {
            return false;
        }
        self.rbuf.resize(BUFSIZ, 0);
        self.rpos = 0;
        let n = match &mut self.inner {
            Inner::Disk(f) => f.read(&mut self.rbuf),
            Inner::Stdin => {
                flush_stdout();
                io::stdin().lock().read(&mut self.rbuf)
            }
            Inner::PipeRead(_, r) => r.read(&mut self.rbuf),
            _ => Ok(0),
        }
        .unwrap_or(0);
        self.rbuf.truncate(n);
        n > 0
    }

    fn read(&mut self, n: Option<usize>) -> Vec<u8> {
        let mut out = Vec::new();
        loop {
            if let Some(n) = n
                && out.len() >= n
            {
                break;
            }
            if !self.fill() {
                break;
            }
            let avail = &self.rbuf[self.rpos..];
            let take = match n {
                Some(n) => avail.len().min(n - out.len()),
                None => avail.len(),
            };
            out.extend_from_slice(&avail[..take]);
            self.rpos += take;
        }
        out
    }

    /// One line, with its newline; at most `max` bytes when given.
    fn read_line(&mut self, max: Option<usize>) -> Vec<u8> {
        let mut out = Vec::new();
        loop {
            if let Some(m) = max
                && out.len() >= m
            {
                break;
            }
            if !self.fill() {
                break;
            }
            let avail = &self.rbuf[self.rpos..];
            let room = max.map_or(avail.len(), |m| avail.len().min(m - out.len()));
            match avail[..room].iter().position(|&b| b == b'\n') {
                Some(i) => {
                    out.extend_from_slice(&avail[..=i]);
                    self.rpos += i + 1;
                    break;
                }
                None => {
                    out.extend_from_slice(&avail[..room]);
                    self.rpos += room;
                }
            }
        }
        out
    }

    fn write(&mut self, data: &[u8]) -> io::Result<()> {
        if !self.writable {
            return Err(io::Error::from_raw_os_error(9));
        }
        if self.unread() > 0 {
            let back = self.unread() as i64;
            if let Inner::Disk(f) = &mut self.inner {
                f.seek(SeekFrom::Current(-back))?;
            }
            self.rbuf.clear();
            self.rpos = 0;
        }
        self.wbuf.extend_from_slice(data);
        if matches!(self.inner, Inner::Stderr) || self.wbuf.len() >= BUFSIZ {
            self.flush()?;
        }
        Ok(())
    }

    fn seek(&mut self, offset: i64, whence: i64) -> io::Result<()> {
        self.flush()?;
        let unread = self.unread() as i64;
        let Inner::Disk(f) = &mut self.inner else {
            return Err(io::Error::from_raw_os_error(29));
        };
        let pos = match whence {
            0 if offset >= 0 => SeekFrom::Start(offset as u64),
            1 => SeekFrom::Current(offset - unread),
            2 => SeekFrom::End(offset),
            _ => return Err(io::Error::from_raw_os_error(22)),
        };
        f.seek(pos)?;
        self.rbuf.clear();
        self.rpos = 0;
        Ok(())
    }

    fn tell(&mut self) -> io::Result<i64> {
        let unread = self.unread() as i64;
        let pending = self.wbuf.len() as i64;
        match &mut self.inner {
            Inner::Disk(f) => Ok(f.stream_position()? as i64 - unread + pending),
            _ => Err(io::Error::from_raw_os_error(29)),
        }
    }

    /// Closes the stream; the wait status of a pipe's command.
    fn close(mut self) -> io::Result<i64> {
        let flushed = self.flush();
        let status = match self.inner {
            Inner::PipeRead(mut child, out) => {
                drop(out);
                wait_status(child.wait()?)
            }
            Inner::PipeWrite(mut child, input) => {
                drop(input);
                wait_status(child.wait()?)
            }
            _ => 0,
        };
        flushed?;
        Ok(status)
    }

    fn fileno(&self) -> i64 {
        #[cfg(unix)]
        {
            use std::os::unix::io::AsRawFd;
            match &self.inner {
                Inner::Disk(f) => f.as_raw_fd() as i64,
                Inner::Stdin => 0,
                Inner::Stdout => 1,
                Inner::Stderr => 2,
                Inner::PipeRead(_, r) => r.as_raw_fd() as i64,
                Inner::PipeWrite(_, w) => w.as_raw_fd() as i64,
            }
        }
        #[cfg(not(unix))]
        {
            match &self.inner {
                Inner::Stdin => 0,
                Inner::Stdout => 1,
                Inner::Stderr => 2,
                _ => -1,
            }
        }
    }

    fn isatty(&self) -> bool {
        match &self.inner {
            Inner::Disk(f) => f.is_terminal(),
            Inner::Stdin => io::stdin().is_terminal(),
            Inner::Stdout => io::stdout().is_terminal(),
            Inner::Stderr => io::stderr().is_terminal(),
            _ => false,
        }
    }
}

/// A wait status as C's `wait` gives it: the exit code times 256, or the
/// signal number.
pub fn wait_status(s: std::process::ExitStatus) -> i64 {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        s.into_raw() as i64
    }
    #[cfg(not(unix))]
    {
        (s.code().unwrap_or(1) as i64) << 8
    }
}

thread_local! {
    static STD: std::cell::OnceCell<[Rc<FileObj>; 3]> = const { std::cell::OnceCell::new() };
    /// What the program assigned to `sys.stdin`, `sys.stdout`, `sys.stderr`.
    static SYS: RefCell<[Option<Value>; 3]> = const { RefCell::new([None, None, None]) };
    static OPEN: RefCell<Vec<Weak<FileObj>>> = const { RefCell::new(Vec::new()) };
}

fn new_file(name: &str, mode: &str, h: Handle) -> Rc<FileObj> {
    let f = Rc::new(FileObj {
        name: Rc::from(name),
        mode: Rc::from(mode),
        handle: RefCell::new(Some(h)),
        softspace: Cell::new(false),
    });
    OPEN.with(|o| {
        let mut o = o.borrow_mut();
        o.retain(|w| w.strong_count() > 0);
        o.push(Rc::downgrade(&f));
    });
    f
}

fn with_standard<R>(i: usize, op: impl FnOnce(&Rc<FileObj>) -> R) -> R {
    STD.with(|s| {
        op(&s.get_or_init(|| {
            [
                new_file("<stdin>", "r", Handle::new(Inner::Stdin, true, false)),
                new_file("<stdout>", "w", Handle::new(Inner::Stdout, false, true)),
                new_file("<stderr>", "w", Handle::new(Inner::Stderr, false, true)),
            ]
        })[i])
    })
}

fn standard(i: usize) -> Rc<FileObj> {
    with_standard(i, |f| f.clone())
}

/// Runs `op` on the file `sys.stdout` holds, without cloning it (`print`
/// calls this for every item).
pub fn with_stdout<R>(op: impl FnOnce(&FileObj) -> R) -> R {
    SYS.with(|s| match &s.borrow()[1] {
        Some(Value::File(f)) => op(f),
        _ => with_standard(1, |f| op(f)),
    })
}

/// `sys.stdin`, `sys.stdout` or `sys.stderr` (0, 1, 2).
pub fn sys_file(i: usize) -> Value {
    SYS.with(|s| s.borrow()[i].clone())
        .unwrap_or_else(|| Value::File(standard(i)))
}

/// `sys.stdout = f`. [profile] Only file objects can stand in for the
/// standard files (1.0.1 also takes any object with a `write` method).
pub fn set_sys_file(i: usize, v: Value, line: u32) -> PyResult<()> {
    if !matches!(v, Value::File(_)) {
        return Err(PyErr::new(
            ErrorKind::TypeError,
            "sys.stdin, sys.stdout and sys.stderr must be file objects",
            line,
        ));
    }
    SYS.with(|s| s.borrow_mut()[i] = Some(v));
    Ok(())
}

/// Flushes the real standard output (before reading the terminal, and
/// before a traceback).
pub fn flush_stdout() {
    let f = standard(1);
    if let Ok(mut h) = f.handle.try_borrow_mut()
        && let Some(h) = h.as_mut()
    {
        let _ = h.flush();
    }
}

/// Flushes every open file, as C's `exit` does. Called when the program
/// ends.
pub fn flush_all() {
    let files: Vec<Rc<FileObj>> =
        OPEN.with(|o| o.borrow().iter().filter_map(|w| w.upgrade()).collect());
    for f in files {
        if let Ok(mut h) = f.handle.try_borrow_mut()
            && let Some(h) = h.as_mut()
        {
            let _ = h.flush();
        }
    }
}

/// `open(name, mode)`, as C's `fopen`.
pub fn open(name: &str, mode: &str, line: u32) -> PyResult<Value> {
    let m = mode.replace('b', "");
    let mut o = fs::OpenOptions::new();
    let (readable, writable) = match m.as_str() {
        "r" => (true, false),
        "w" => (false, true),
        "a" => (false, true),
        "r+" => (true, true),
        "w+" => (true, true),
        "a+" => (true, true),
        _ => return Err(errno_error("IOError", 22, line)),
    };
    match m.as_str() {
        "r" => o.read(true),
        "w" => o.write(true).create(true).truncate(true),
        "a" => o.append(true).create(true),
        "r+" => o.read(true).write(true),
        "w+" => o.read(true).write(true).create(true).truncate(true),
        _ => o.read(true).append(true).create(true),
    };
    match o.open(path_of(name)) {
        Ok(f) => {
            if f.metadata().map(|m| m.is_dir()).unwrap_or(false) && writable {
                return Err(errno_error("IOError", 21, line));
            }
            Ok(Value::File(new_file(
                name,
                mode,
                Handle::new(Inner::Disk(f), readable, writable),
            )))
        }
        Err(e) => Err(io_error("IOError", &e, line)),
    }
}

/// A file object over an open descriptor (0.15.0): `fdopen`, as
/// `socket.makefile` uses it. The file takes the descriptor.
pub fn from_fd(fd: i32, name: &str, mode: &str) -> Value {
    use std::os::unix::io::FromRawFd;
    let m = mode.replace('b', "");
    let readable = m.starts_with('r') || m.contains('+');
    let writable = !m.starts_with('r') || m.contains('+');
    // SAFETY: the caller hands over a descriptor it owns (a dup).
    let f = unsafe { fs::File::from_raw_fd(fd) };
    Value::File(new_file(name, mode, Handle::new(Inner::Disk(f), readable, writable)))
}

/// `posix.popen(command, mode)`: the command runs in `/bin/sh`.
pub fn popen(cmd: &str, mode: &str, line: u32) -> PyResult<Value> {
    let mut c = Command::new("/bin/sh");
    c.arg("-c").arg(cmd_arg(cmd));
    flush_all();
    let r = match mode {
        "r" => c.stdout(Stdio::piped()).spawn().map(|mut child| {
            let out = child.stdout.take().expect("piped stdout");
            Handle::new(Inner::PipeRead(child, out), true, false)
        }),
        "w" => c.stdin(Stdio::piped()).spawn().map(|mut child| {
            let input = child.stdin.take().expect("piped stdin");
            Handle::new(Inner::PipeWrite(child, input), false, true)
        }),
        _ => return Err(errno_error("posix.error", 22, line)),
    };
    match r {
        Ok(h) => Ok(Value::File(new_file(cmd, mode, h))),
        Err(e) => Err(io_error("posix.error", &e, line)),
    }
}

fn cmd_arg(cmd: &str) -> std::ffi::OsString {
    path_of(cmd).into_os_string()
}

impl FileObj {
    pub fn is_open(&self) -> bool {
        self.handle.borrow().is_some()
    }

    /// The soft space of `print`, which belongs to the file.
    pub fn softspace(&self) -> bool {
        self.softspace.get()
    }

    pub fn set_softspace(&self, v: bool) {
        self.softspace.set(v)
    }

    /// Writes text for `print`; a closed file is 1.0.1's ValueError.
    pub fn write_text(&self, s: &str, line: u32) -> PyResult<()> {
        let mut h = self.handle.borrow_mut();
        let Some(h) = h.as_mut() else {
            return Err(closed(line));
        };
        let r = if s.is_ascii() {
            h.write(s.as_bytes())
        } else {
            h.write(&to_bytes(s))
        };
        r.map_err(|e| io_error("IOError", &e, line))
    }

    /// `raw_input`'s line: without its newline; EOFError at the end.
    pub fn input_line(&self, line: u32) -> PyResult<Value> {
        let mut h = self.handle.borrow_mut();
        let Some(h) = h.as_mut() else {
            return Err(closed(line));
        };
        let mut l = h.read_line(None);
        if l.is_empty() {
            return Err(PyErr::new(
                ErrorKind::EOFError,
                "EOF when reading a line",
                line,
            ));
        }
        if l.last() == Some(&b'\n') {
            l.pop();
        }
        Ok(from_bytes(&l))
    }
}

fn int_arg(v: &Value, line: u32) -> PyResult<i64> {
    v.as_int().ok_or_else(|| value::bad_argument(line))
}

/// A file method.
/// `file_methods`, in its table's order.
pub const METHODS: &[&str] = &[
    "close",
    "flush",
    "fileno",
    "isatty",
    "read",
    "readline",
    "readlines",
    "seek",
    "tell",
    "write",
    "writelines",
];

pub fn call_method(f: &FileObj, name: &str, args: &[Value], line: u32) -> PyResult<Value> {
    let attr_error = || PyErr::new(ErrorKind::AttributeError, name, line);
    let no_args = || {
        if args.is_empty() {
            Ok(())
        } else {
            Err(value::bad_argument(line))
        }
    };
    if !matches!(
        name,
        "close"
            | "flush"
            | "fileno"
            | "isatty"
            | "read"
            | "readline"
            | "readlines"
            | "seek"
            | "tell"
            | "write"
            | "writelines"
    ) {
        return Err(attr_error());
    }
    if name == "close" {
        no_args()?;
        let h = f.handle.borrow_mut().take();
        return match h {
            None => Ok(Value::None),
            Some(h) => match h.close() {
                Ok(0) => Ok(Value::None),
                Ok(s) => Ok(Value::Int(s)),
                Err(e) => Err(io_error("IOError", &e, line)),
            },
        };
    }
    let mut guard = f.handle.borrow_mut();
    let Some(h) = guard.as_mut() else {
        return Err(closed(line));
    };
    let io = |e: io::Error| io_error("IOError", &e, line);
    match name {
        "flush" => {
            no_args()?;
            h.flush().map_err(io)?;
            Ok(Value::None)
        }
        "fileno" => {
            no_args()?;
            Ok(Value::Int(h.fileno()))
        }
        "isatty" => {
            no_args()?;
            Ok(Value::Int(h.isatty() as i64))
        }
        "read" => {
            let n = match args {
                [] => None,
                [n] => {
                    let n = int_arg(n, line)?;
                    if n < 0 {
                        return Err(PyErr::new(
                            ErrorKind::ValueError,
                            "negative read count",
                            line,
                        ));
                    }
                    if n == 0 { None } else { Some(n as usize) }
                }
                _ => return Err(value::bad_argument(line)),
            };
            Ok(from_bytes(&h.read(n)))
        }
        "readline" => {
            let n = match args {
                [] => None,
                [n] => {
                    let n = int_arg(n, line)?;
                    if n < 0 {
                        return Err(PyErr::new(
                            ErrorKind::ValueError,
                            "negative readline count",
                            line,
                        ));
                    }
                    if n == 0 { None } else { Some(n as usize) }
                }
                _ => return Err(value::bad_argument(line)),
            };
            Ok(from_bytes(&h.read_line(n)))
        }
        "readlines" => {
            no_args()?;
            let mut lines = Vec::new();
            loop {
                let l = h.read_line(None);
                if l.is_empty() {
                    break;
                }
                lines.push(from_bytes(&l));
            }
            Ok(Value::list(lines))
        }
        "seek" => {
            let (off, whence) = match args {
                [o] => (int_arg(o, line)?, 0),
                [o, w] => (int_arg(o, line)?, int_arg(w, line)?),
                _ => return Err(value::bad_argument(line)),
            };
            h.seek(off, whence).map_err(io)?;
            Ok(Value::None)
        }
        "tell" => {
            no_args()?;
            Ok(Value::Int(h.tell().map_err(io)?))
        }
        "write" => {
            let [Value::Str(s)] = args else {
                return Err(value::bad_argument(line));
            };
            f.softspace.set(false);
            h.write(&to_bytes(s)).map_err(io)?;
            Ok(Value::None)
        }
        _ => {
            // writelines
            let msg = "writelines() requires list of strings";
            let [Value::List(l)] = args else {
                return Err(PyErr::new(ErrorKind::TypeError, msg, line));
            };
            f.softspace.set(false);
            for item in l.to_vec() {
                let Value::Str(s) = item else {
                    return Err(PyErr::new(ErrorKind::TypeError, msg, line));
                };
                h.write(&to_bytes(&s)).map_err(io)?;
            }
            Ok(Value::None)
        }
    }
}

/// A file that is no longer used is closed, as in 1.0.1's `file_dealloc`:
/// its data is written and a pipe's command is waited for.
impl Drop for FileObj {
    fn drop(&mut self) {
        if let Some(h) = self.handle.get_mut().take() {
            let _ = h.close();
        }
    }
}

/// `<open file 'name', mode 'r' at 7f...>`.
pub fn repr(f: &Rc<FileObj>) -> String {
    format!(
        "<{} file '{}', mode '{}' at {:x}>",
        if f.is_open() { "open" } else { "closed" },
        f.name,
        f.mode,
        Rc::as_ptr(f) as usize
    )
}
