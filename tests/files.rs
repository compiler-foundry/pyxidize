//! End to end for 0.7.0: file objects, `open`, `raw_input`, `sys.stdin`,
//! `sys.stdout`, `sys.stderr`, and the modules os, posix, os.path, stat,
//! time, getopt, glob and fnmatch (dynamic mode, D27).
//!
//! - [1.0.1] behaviour read from the Python 1.0.1 sources;
//! - [profile] a choice of pyxidize (docs/src/language/profile.md).

mod common;
use common::*;

fn ok_io(name: &str, src: &str, args: &[&str], stdin: &str) -> String {
    let (r, _) = build_and_run_io(name, src, args, stdin);
    assert_eq!(r.code, Some(0), "stderr: {}", r.stderr);
    r.stdout
}

#[test]
fn writing_reading_and_seeking() {
    // [1.0.1] fileobject.c: read() reads all, read(n) at most n bytes,
    // readline() keeps the newline, readlines() reads the rest, seek/tell
    // move and report the position, and a closed file says so in its repr.
    let out = ok_io(
        "files_rw",
        "f = open('notes.txt', 'w')\n\
         f.write('one\\ntwo\\n')\n\
         f.writelines(['three\\n', 'four'])\n\
         f.close()\n\
         print f\n\
         f = open('notes.txt', 'r')\n\
         print f.readline(), f.read(3), f.readlines(), f.tell()\n\
         f.seek(4)\n\
         print f.readline(), f.read(), f.read()\n\
         f.seek(-4, 2)\n\
         print f.read(), f.isatty()\n\
         f.close()\n\
         f = open('notes.txt', 'a')\n\
         f.write('\\nfive\\n')\n\
         f.close()\n\
         print len(open('notes.txt', 'r').readlines())\n\
         f = open('notes.txt', 'r+')\n\
         f.write('ONE')\n\
         f.seek(0)\n\
         print f.readline()\n",
        &[],
        "",
    );
    let (first, rest) = out.split_once('\n').unwrap();
    assert!(
        first.starts_with("<closed file 'notes.txt', mode 'w' at "),
        "{first}"
    );
    assert_eq!(
        rest,
        "one\ntwo ['\\012', 'three\\012', 'four'] 18\ntwo\nthree\nfour \nfour 0\n5\nONE\n\n"
    );
}

#[test]
fn print_follows_sys_stdout() {
    // [1.0.1] ceval.c PRINT_ITEM writes to sys.stdout, and the soft space
    // belongs to the file: write() clears it.
    let out = ok_io(
        "files_stdout",
        "import sys\n\
         print 'a',\nsys.stdout.write('b')\nprint 'c'\n\
         save = sys.stdout\n\
         sys.stdout = open('log.txt', 'w')\n\
         print 'to', 'the', 'log', 42\n\
         sys.stdout.close()\n\
         sys.stdout = save\n\
         print open('log.txt', 'r').read(),\n\
         sys.stderr.write('warning\\n')\n\
         print sys.stdin, sys.stdout == save\n",
        &[],
        "",
    );
    let (r, _) = build_and_run_io(
        "files_stdout",
        "import sys\nsys.stderr.write('warning\\n')\n",
        &[],
        "",
    );
    assert_eq!(r.stderr, "warning\n");
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines[0], "abc");
    assert_eq!(lines[1], "to the log 42");
    assert!(lines[2].starts_with("<open file '<stdin>', mode 'r' at "));
    assert!(lines[2].ends_with(" 1"));
}

#[test]
fn raw_input_and_standard_input() {
    // [1.0.1] builtin_raw_input writes the prompt and reads a line without
    // its newline; at the end of the input it raises EOFError.
    let out = ok_io(
        "files_stdin",
        "import sys, string\n\
         total = 0\n\
         while 1:\n    try:\n        line = raw_input('n? ')\n    except EOFError:\n        break\n    total = total + string.atoi(line)\n\
         print\nprint 'total', total\n",
        &[],
        "1\n2\n39\n",
    );
    assert_eq!(out, "n? n? n? n? \ntotal 42\n");
    let out = ok_io(
        "files_stdin_lines",
        "import sys\nlines = sys.stdin.readlines()\nprint len(lines), lines[-1]\n",
        &[],
        "a\nb\nlast",
    );
    assert_eq!(out, "3 last\n");
    let (r, _) = build_and_run_io("files_eof", "x = raw_input()\n", &[], "");
    assert_eq!(r.code, Some(1));
    assert!(
        r.stderr.ends_with("EOFError: EOF when reading a line\n"),
        "{}",
        r.stderr
    );
}

#[test]
fn file_errors() {
    // [1.0.1] err_errno: the value of IOError and posix.error is
    // (errno, strerror); a closed file is ValueError.
    let out = ok_io(
        "files_errors",
        "import os\n\
         try:\n    open('missing.txt', 'r')\nexcept IOError, (errno, msg):\n    print 'IOError', errno, msg\n\
         f = open('x.txt', 'w')\nf.close()\n\
         try:\n    f.write('late')\nexcept ValueError, v:\n    print 'ValueError', v\n\
         try:\n    open('x.txt', 'r').write('no')\nexcept IOError, (errno, msg):\n    print 'IOError', errno\n\
         try:\n    os.rmdir('missing')\nexcept os.error, (errno, msg):\n    print 'os.error', errno, msg\n\
         try:\n    open('x.txt', 'q')\nexcept IOError, v:\n    print v\n",
        &[],
        "",
    );
    assert_eq!(
        out,
        "IOError 2 No such file or directory\nValueError I/O operation on closed file\nIOError 9\nos.error 2 No such file or directory\n(22, 'Invalid argument')\n"
    );
    let (r, _) = build_and_run_io("files_traceback", "f = open('missing', 'r')\n", &[], "");
    assert_eq!(r.code, Some(1));
    assert!(
        r.stderr
            .ends_with("IOError: (2, 'No such file or directory')\n"),
        "{}",
        r.stderr
    );
}

#[test]
fn argv_and_getopt() {
    // [1.0.1] Lib/getopt.py: options in order with '' for flags, the rest
    // of the arguments, and getopt.error for an unknown option.
    let out = ok_io(
        "files_getopt",
        "import sys, getopt\n\
         opts, args = getopt.getopt(sys.argv[1:], 'vo:n:')\n\
         print opts\nprint args\n\
         try:\n    getopt.getopt(['-x'], 'v')\nexcept getopt.error, msg:\n    print msg\n\
         try:\n    getopt.getopt(['-o'], 'o:')\nexcept getopt.error, msg:\n    print msg\n",
        &["-v", "-o", "out.txt", "-n3", "a", "-b"],
        "",
    );
    assert_eq!(
        out,
        "[('-v', ''), ('-o', 'out.txt'), ('-n', '3')]\n['a', '-b']\noption -x not recognized\noption -o requires argument\n"
    );
}

#[test]
fn os_path_and_stat() {
    // [1.0.1] Lib/posixpath.py: split strips trailing slashes, splitext
    // splits at the first dot of the last part, normpath folds `.` and `..`.
    let out = ok_io(
        "files_ospath",
        "import os, stat\n\
         print os.path.join('a', 'b'), os.path.join('a/', '/b'), os.path.split('/usr/lib/')\n\
         print os.path.splitext('dir.d/a.tar.gz'), os.path.basename('/x/y.py'), os.path.dirname('/x/y.py')\n\
         print os.path.normpath('a//b/./c/../d'), os.path.normpath(''), os.path.isabs('/x')\n\
         print os.path.commonprefix(['interstate', 'internal', 'intern'])\n\
         print os.name, os.sep, os.curdir, os.pardir\n\
         os.mkdir('sub', 0755)\n\
         open(os.path.join('sub', 'f.txt'), 'w').write('12345')\n\
         st = os.stat('sub/f.txt')\n\
         print st[stat.ST_SIZE], stat.S_ISREG(st[stat.ST_MODE]), stat.S_ISDIR(os.stat('sub')[stat.ST_MODE])\n\
         print os.path.exists('sub'), os.path.isdir('sub'), os.path.isfile('sub/f.txt'), os.path.exists('nope')\n\
         names = os.listdir('sub')\nnames.sort()\nprint names\n\
         os.rename('sub/f.txt', 'sub/g.txt')\n\
         print os.path.exists('sub/g.txt')\n\
         os.unlink('sub/g.txt')\nos.rmdir('sub')\nprint os.path.exists('sub')\n",
        &[],
        "",
    );
    assert_eq!(
        out,
        "a/b /b ('/usr', 'lib')\n('dir.d/a', '.tar.gz') y.py /x\na/b/d  1\ninter\nposix / . ..\n5 1 1\n1 1 1 0\n['.', '..', 'f.txt']\n1\n0\n"
    );
}

#[test]
fn glob_walk_and_processes() {
    // [1.0.1] Lib/glob.py skips names that start with a dot unless the
    // pattern does; os.path.walk calls func(arg, dirname, names).
    let out = ok_io(
        "files_glob",
        "import os, glob, fnmatch, string\n\
         os.mkdir('d', 0755)\nos.mkdir('d/e', 0755)\n\
         for n in ['a.py', 'b.py', 'c.txt', '.h.py', 'e/x.py']:\n    open('d/' + n, 'w').close()\n\
         g = glob.glob('d/*.py')\ng.sort()\nprint g\n\
         g = glob.glob('d/[ab].*')\ng.sort()\nprint g, glob.glob('d/*/x.py'), glob.glob('d/none')\n\
         print fnmatch.fnmatch('a.py', '*.py'), fnmatch.fnmatch('a.py', '[!a]*'), fnmatch.fnmatch('x', '?')\n\
         def visit(seen, dirname, names):\n    seen.append(dirname)\n\
         seen = []\nos.path.walk('d', visit, seen)\nseen.sort()\nprint seen\n\
         print os.system('exit 3') / 256\n\
         p = os.popen('echo hello; echo world', 'r')\nprint p.readlines(), p.close()\n\
         p = os.popen('cat > piped.txt', 'w')\np.write('through a pipe\\n')\nprint p.close()\n\
         print open('piped.txt', 'r').read(),\n\
         print os.getpid() > 0, os.environ.has_key('PATH'), os.path.expandvars('$TZ')\n",
        &[],
        "",
    );
    assert_eq!(
        out,
        "['d/a.py', 'd/b.py']\n['d/a.py', 'd/b.py'] ['d/e/x.py'] []\n1 0 1\n['d', 'd/e']\n3\n['hello\\012', 'world\\012'] None\nNone\nthrough a pipe\n1 1 UTC\n"
    );
}

#[test]
fn the_time_module() {
    // [1.0.1] timemodule.c: tuples count months from 1 and weekdays from
    // Monday; asctime is C's without the newline.
    let out = ok_io(
        "files_time",
        "import time\n\
         print time.gmtime(0), time.localtime(86400 * 365)[:3]\n\
         print time.asctime((1973, 9, 16, 1, 3, 52, 6, 259, 0)), time.ctime(0)\n\
         print time.mktime(time.localtime(1000000)), time.timezone, time.tzname[0]\n\
         t = time.time()\ntime.sleep(0.01)\nprint time.time() > t, time.millitimer() >= 0\n",
        &[],
        "",
    );
    assert_eq!(
        out,
        "(1970, 1, 1, 0, 0, 0, 3, 1, 0) (1971, 1, 1)\nSun Sep 16 01:03:52 1973 Thu Jan  1 00:00:00 1970\n1000000 0 UTC\n1 1\n"
    );
}

#[test]
fn checked_at_compile_time() {
    // [1.0.1] open needs a mode; [profile] only the standard files of sys
    // can be assigned; files need dynamic mode.
    assert_code("f = open('x')\n", "E406");
    // Any module attribute can be assigned since 0.12.0 (dynamic mode).
    assert_code("import sys\nsys.argv = []\n", "E410");
    assert_code("f = open('x', 'r')\n", "E410");
    assert!(check_auto("import os\nprint os.path.join('a', 'b')\n").is_ok());
    assert_code("import os\nprint os.path.nothere('a')\n", "E529");
}

#[test]
fn the_wc_example() {
    // examples/cli/wc.py: getopt, files, standard input, sys.exit.
    let src = std::fs::read_to_string(repo_root().join("examples/cli/wc.py")).unwrap();
    let (r, work) = build_and_run_io("example-wc", &src, &[], "hello world\nsecond line here\n");
    assert_eq!(r.stdout, "       2       5      29\n");
    std::fs::write(work.join("a.txt"), "one two\nthree\n").unwrap();
    let out = std::process::Command::new(
        std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join("e2e/example-wc/target/debug/example-wc"),
    )
    .args(["-lw", "a.txt", "missing.txt", "a.txt"])
    .current_dir(&work)
    .output()
    .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "       2       3 a.txt\n       2       3 a.txt\n       4       6 total\n"
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        "wc: missing.txt: No such file or directory\n"
    );
    assert_eq!(out.status.code(), Some(1));
}
