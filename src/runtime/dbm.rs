//! `dbm` (`Modules/dbmmodule.c`, 0.15.0): 1.0.1's interface to the
//! system's ndbm, over the `redb` crate instead (D56). A database `name`
//! is the single file `name.db`, as with the ndbm that BSD systems build
//! on Berkeley DB; ndbm's own `name.dir` and `name.pag` files are not
//! read. Keys come back sorted, where ndbm gives its hash order.

use std::rc::Rc;

use redb::{Database, ReadableDatabase, ReadableTable, ReadableTableMetadata, TableDefinition};

use crate::files;
use crate::native::{Native, NativeObj};
use crate::value::{self as pv, Value};
use crate::{ErrorKind, PyErr, PyResult};

const TABLE: TableDefinition<&[u8], &[u8]> = TableDefinition::new("dbm");

fn dbm_error(message: &str, line: u32) -> PyErr {
    pv::raise(&Value::str("dbm.error"), Some(Value::str(message)), line)
}

fn db_err(e: impl std::fmt::Display, line: u32) -> PyErr {
    dbm_error(&e.to_string(), line)
}

/// The module's constants.
pub fn attr(name: &str) -> Option<Value> {
    (name == "dbm.error").then(|| Value::str("dbm.error"))
}

/// `dbm.open(name, flags, mode)`.
pub fn call(name: &str, args: &[Value], line: u32) -> PyResult<Value> {
    if name != "dbm.open" {
        return Err(PyErr::new(ErrorKind::AttributeError, name, line));
    }
    let [Value::Str(file), Value::Str(flags), Value::Int(mode)] = args else {
        return Err(pv::bad_format("(ssi)", line));
    };
    let writable = match &**flags {
        "r" => false,
        "w" | "rw" => true,
        _ => return Err(dbm_error("Flags should be one of 'r', 'w' or 'rw'", line)),
    };
    let path = files::path_of(&format!("{file}.db"));
    let existed = path.exists();
    let db = if existed {
        Database::open(&path)
    } else if writable {
        Database::create(&path)
    } else {
        return Err(files::io_error("dbm.error", &std::io::Error::from_raw_os_error(2), line));
    }
    .map_err(|e| db_err(e, line))?;
    if !existed {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mask = crate::os::current_umask();
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode((*mode as u32) & !mask));
        }
        // An empty table, so that reading a new database works.
        let w = db.begin_write().map_err(|e| db_err(e, line))?;
        w.open_table(TABLE).map_err(|e| db_err(e, line))?;
        w.commit().map_err(|e| db_err(e, line))?;
    }
    Ok(Value::Native(Rc::new(DbmObj { db, writable })))
}

/// A database (`dbmobject`).
struct DbmObj {
    db: Database,
    writable: bool,
}

/// A key or value argument (`s#`).
fn bytes_of(v: &Value) -> Option<Vec<u8>> {
    match v {
        Value::Str(s) => Some(files::to_bytes(s)),
        _ => None,
    }
}

impl DbmObj {
    fn fetch(&self, key: &[u8], line: u32) -> PyResult<Option<Vec<u8>>> {
        let r = self.db.begin_read().map_err(|e| db_err(e, line))?;
        let t = r.open_table(TABLE).map_err(|e| db_err(e, line))?;
        Ok(t.get(key).map_err(|e| db_err(e, line))?.map(|v| v.value().to_vec()))
    }

    fn keys(&self, line: u32) -> PyResult<Vec<Value>> {
        let r = self.db.begin_read().map_err(|e| db_err(e, line))?;
        let t = r.open_table(TABLE).map_err(|e| db_err(e, line))?;
        let mut out = Vec::new();
        for item in t.iter().map_err(|e| db_err(e, line))? {
            let (k, _) = item.map_err(|e| db_err(e, line))?;
            out.push(files::from_bytes(k.value()));
        }
        Ok(out)
    }
}

impl NativeObj for DbmObj {
    fn type_name(&self) -> &'static str {
        "Dbm_dictionary"
    }
    fn methods(&self) -> &'static [&'static str] {
        &["keys", "has_key"]
    }
    fn call_method(&self, _me: &Native, name: &str, args: &[Value], line: u32) -> PyResult<Value> {
        match name {
            "keys" => {
                if !args.is_empty() {
                    return Err(PyErr::new(ErrorKind::TypeError, "no arguments needed", line));
                }
                Ok(Value::list(self.keys(line)?))
            }
            _ => {
                let [k] = args else { return Err(pv::bad_format("s#", line)) };
                let k = bytes_of(k).ok_or_else(|| pv::bad_format("s#", line))?;
                Ok(Value::Int(self.fetch(&k, line)?.is_some() as i64))
            }
        }
    }
    fn length(&self, line: u32) -> Option<PyResult<i64>> {
        Some((|| {
            let r = self.db.begin_read().map_err(|e| db_err(e, line))?;
            let t = r.open_table(TABLE).map_err(|e| db_err(e, line))?;
            Ok(t.len().map_err(|e| db_err(e, line))? as i64)
        })())
    }
    fn getitem(&self, key: &Value, line: u32) -> Option<PyResult<Value>> {
        Some((|| {
            let k = bytes_of(key).ok_or_else(|| pv::bad_format("s#", line))?;
            match self.fetch(&k, line)? {
                Some(v) => Ok(files::from_bytes(&v)),
                None => Err(pv::raise(&Value::str("KeyError"), Some(key.clone()), line)),
            }
        })())
    }
    fn setitem(&self, key: &Value, value: Option<Value>, line: u32) -> Option<PyResult<()>> {
        Some((|| {
            let k = bytes_of(key).ok_or_else(|| {
                PyErr::new(ErrorKind::TypeError, "dbm mappings have string indices only", line)
            })?;
            let v = match &value {
                Some(v) => Some(bytes_of(v).ok_or_else(|| {
                    PyErr::new(ErrorKind::TypeError, "dbm mappings have string elements only", line)
                })?),
                None => None,
            };
            if !self.writable {
                return Err(match v {
                    Some(_) => dbm_error("Cannot add item to database", line),
                    None => pv::raise(&Value::str("KeyError"), Some(key.clone()), line),
                });
            }
            let w = self.db.begin_write().map_err(|e| db_err(e, line))?;
            {
                let mut t = w.open_table(TABLE).map_err(|e| db_err(e, line))?;
                match &v {
                    Some(v) => {
                        t.insert(k.as_slice(), v.as_slice()).map_err(|e| db_err(e, line))?;
                    }
                    None => {
                        if t.remove(k.as_slice()).map_err(|e| db_err(e, line))?.is_none() {
                            return Err(pv::raise(&Value::str("KeyError"), Some(key.clone()), line));
                        }
                    }
                }
            }
            w.commit().map_err(|e| db_err(e, line))?;
            Ok(())
        })())
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}
