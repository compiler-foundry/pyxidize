//! The `access` statement (0.13.0), after 1.0.1's `Objects/accessobject.c`
//! and the access parts of `Python/ceval.c` and `Objects/classobject.c`.
//!
//! An access object stands in a variable or a dictionary in place of the
//! value it guards: it has the value (or none yet), the type every new
//! value must have (none means any), the mode bits of the `access`
//! statement and an owner. Reading or writing through it checks the mode
//! against who asks: the owner itself (or privileged code) may use the
//! private bits, a class related to the owning class by inheritance the
//! protected bits, everyone the public bits.
//!
//! Who asks follows 1.0.1. A name read or written inside the scope that
//! owns it always counts as the owner. A module variable read through the
//! module (`m.x`, `getattr(m, 'x')`) or a name another module imported
//! counts as the running code's module. A class or instance attribute
//! counts as the class whose method is running (`getowner()`), and nothing
//! outside methods.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::{Rc, Weak};

use crate::value::{ClassObj, Value};
use crate::{ErrValue, PyErr, PyResult};

/// [1.0.1] accessobject.h: read bits of all three kinds.
pub const AC_R: i64 = 0o444;
/// Write bits of all three kinds.
pub const AC_W: i64 = 0o222;
const AC_PRIVATE: i64 = 0o700;
const AC_PROTECTED: i64 = 0o070;
const AC_PUBLIC: i64 = 0o007;

/// Who owns an access object: the scope that made it.
#[derive(Clone)]
pub enum Owner {
    /// A function's locals, or a class body that is still running.
    Scope,
    /// A module's variables (`__main__` for the program).
    Module(Rc<str>),
    /// The class whose dictionary holds it (set when the class is made).
    Class(Weak<ClassObj>),
}

/// An access object (`accessobject`).
pub struct AccessObj {
    pub value: RefCell<Option<Value>>,
    pub owner: RefCell<Owner>,
    /// The type name every value must have; `None` checks nothing.
    pub ty: Option<&'static str>,
    pub mode: i64,
}

/// Who asks for a value.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Caller {
    /// The scope that owns the name (`f_locals`).
    Local,
    /// The running code's module (`f_globals`).
    Module,
    /// The running method's class (`getowner()`).
    Method,
    /// Nobody (`from m import *`).
    Nobody,
}

thread_local! {
    static CUR_MODULE: RefCell<Rc<str>> = RefCell::new(Rc::from("__main__"));
    static CUR_OWNER: RefCell<Option<Rc<ClassObj>>> = const { RefCell::new(None) };
    static PENDING: RefCell<Option<Rc<ClassObj>>> = const { RefCell::new(None) };
    static PRIVILEGED: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
    static ON: Cell<bool> = const { Cell::new(false) };
}

/// The program has an `access` statement: instances copy their classes'
/// value-less access objects, and methods know their class.
pub fn enable() {
    ON.with(|o| o.set(true));
}

pub fn enabled() -> bool {
    ON.with(|o| o.get())
}

fn error(name: &str, message: &str, line: u32) -> PyErr {
    PyErr {
        name: Rc::from(name),
        value: ErrValue::Message(message.to_string()),
        line,
        trace: Vec::new(),
    }
}

/// `AccessError` with a message.
pub fn access_error(message: &str, line: u32) -> PyErr {
    error("AccessError", message, line)
}

/// `ConflictError` for a name (`addaccess`).
pub fn conflict_error(name: &str, line: u32) -> PyErr {
    error("ConflictError", name, line)
}

/// Restores the running function's module and class when it returns.
pub struct Frame {
    module: Rc<str>,
    owner: Option<Rc<ClassObj>>,
}

impl Drop for Frame {
    fn drop(&mut self) {
        CUR_MODULE.with(|m| *m.borrow_mut() = self.module.clone());
        CUR_OWNER.with(|o| *o.borrow_mut() = self.owner.take());
    }
}

/// A function of `module` starts: its class is the one a method call
/// left pending (`call_function`'s `class`), or none for a plain call.
pub fn enter(module: &str) -> Frame {
    let owner = PENDING.with(|p| p.borrow_mut().take());
    let old_owner = CUR_OWNER.with(|o| std::mem::replace(&mut *o.borrow_mut(), owner));
    let old_module = CUR_MODULE.with(|m| std::mem::replace(&mut *m.borrow_mut(), Rc::from(module)));
    Frame {
        module: old_module,
        owner: old_owner,
    }
}

/// Before calling `f`: a method found in a class runs with that class as
/// its owner.
pub fn set_pending(f: &Value) {
    let class = match f {
        Value::Func(func) => func.class.clone(),
        Value::Method(m) => m.1.class.clone(),
        _ => None,
    };
    PENDING.with(|p| *p.borrow_mut() = class);
}

/// After the call: nothing stays pending (a call can fail before the
/// function starts).
pub fn clear_pending() {
    PENDING.with(|p| *p.borrow_mut() = None);
}

/// The owner of a new module variable's access object.
pub fn module_owner() -> Owner {
    Owner::Module(CUR_MODULE.with(|m| m.borrow().clone()))
}

/// A module sets or deletes its `__privileged__` variable: its code may
/// use every access object (`isprivileged`).
pub fn set_privileged(module: &str, on: bool) {
    PRIVILEGED.with(|p| {
        let mut p = p.borrow_mut();
        if on {
            p.insert(module.to_string());
        } else {
            p.remove(module);
        }
    });
}

/// `isprivileged`: the asking class has a `__privileged__` attribute, or
/// the running code's module has a `__privileged__` variable.
fn privileged(class: Option<&Rc<ClassObj>>) -> bool {
    if class.is_some_and(|c| c.lookup("__privileged__").is_some()) {
        return true;
    }
    let module = CUR_MODULE.with(|m| m.borrow().clone());
    PRIVILEGED.with(|p| p.borrow().contains(&*module))
}

fn is_subclass(a: &ClassObj, b: &ClassObj) -> bool {
    std::ptr::eq(a, b) || a.bases.iter().any(|base| is_subclass(base, b))
}

/// `ownercheck`: whether `caller` may do `access` (`AC_R` or `AC_W`).
fn allowed(a: &AccessObj, caller: Caller, access: i64) -> bool {
    let full = AC_PUBLIC | AC_PRIVATE | AC_PROTECTED;
    let owner = a.owner.borrow();
    let mask = match caller {
        Caller::Local => full,
        Caller::Module => {
            let module = CUR_MODULE.with(|m| m.borrow().clone());
            let own = matches!(&*owner, Owner::Module(m) if *m == module);
            if own || privileged(None) { full } else { AC_PUBLIC }
        }
        Caller::Nobody => {
            if privileged(None) {
                full
            } else {
                AC_PUBLIC
            }
        }
        Caller::Method => {
            let class = CUR_OWNER.with(|o| o.borrow().clone());
            let owner_class = match &*owner {
                Owner::Class(w) => w.upgrade(),
                _ => None,
            };
            match (&class, &owner_class) {
                (Some(c), Some(o)) if Rc::ptr_eq(c, o) => full,
                _ if privileged(class.as_ref()) => full,
                (Some(c), Some(o)) if is_subclass(c, o) || is_subclass(o, c) => {
                    AC_PUBLIC | AC_PROTECTED
                }
                _ => AC_PUBLIC,
            }
        }
    };
    access & a.mode & mask != 0
}

/// `getaccessvalue`.
pub fn get(a: &AccessObj, caller: Caller, line: u32) -> PyResult<Value> {
    if !allowed(a, caller, AC_R) {
        return Err(access_error("read access denied", line));
    }
    a.value
        .borrow()
        .clone()
        .ok_or_else(|| access_error("no current value", line))
}

/// `setaccessvalue`: a new value, or `None` to delete the value.
pub fn set(a: &AccessObj, caller: Caller, v: Option<Value>, line: u32) -> PyResult<()> {
    if !allowed(a, caller, AC_W) {
        return Err(access_error("write access denied", line));
    }
    match v {
        None => {
            if a.value.borrow_mut().take().is_none() {
                return Err(access_error("no current value", line));
            }
        }
        Some(v) => {
            if a.ty.is_some_and(|t| t != v.type_name()) {
                return Err(access_error("assign value of inappropriate type", line));
            }
            *a.value.borrow_mut() = Some(v);
        }
    }
    Ok(())
}

/// `newaccessobject`: the type is the value's, unless it is `None` or
/// there is no value.
pub fn new(value: Option<Value>, owner: Owner, mode: i64) -> Value {
    let ty = match &value {
        Some(Value::None) | None => None,
        Some(v) => Some(v.type_name()),
    };
    Value::Access(Rc::new(AccessObj {
        value: RefCell::new(value),
        owner: RefCell::new(owner),
        ty,
        mode,
    }))
}

/// `cloneaccessobject`.
pub fn clone_access(a: &AccessObj) -> Value {
    Value::Access(Rc::new(AccessObj {
        value: RefCell::new(a.value.borrow().clone()),
        owner: RefCell::new(a.owner.borrow().clone()),
        ty: a.ty,
        mode: a.mode,
    }))
}

/// The value of an attribute or a module variable that may be an access
/// object.
pub fn unwrap(v: Value, caller: Caller, line: u32) -> PyResult<Value> {
    match &v {
        Value::Access(a) => get(a, caller, line),
        _ => Ok(v),
    }
}

/// Reads a variable (LOAD_NAME, LOAD_GLOBAL, LOAD_FAST): an unbound one
/// is `NameError` with `message`.
pub fn load(slot: &Option<Value>, message: &str, caller: Caller, line: u32) -> PyResult<Value> {
    match slot {
        Some(Value::Access(a)) => get(a, caller, line),
        Some(v) => Ok(v.clone()),
        None => Err(PyErr::new(crate::ErrorKind::NameError, message, line)),
    }
}

/// Assigns a variable (STORE_NAME, STORE_FAST): through its access object
/// if it has one; a new name in a scope under `access *` (`defmode`)
/// gets one.
pub fn store(
    slot: &mut Option<Value>,
    v: Value,
    caller: Caller,
    defmode: i64,
    owner: Owner,
    line: u32,
) -> PyResult<()> {
    match slot {
        Some(Value::Access(a)) => set(a, caller, Some(v), line),
        None if defmode != 0 => {
            *slot = Some(new(Some(v), owner, defmode));
            Ok(())
        }
        _ => {
            *slot = Some(v);
            Ok(())
        }
    }
}

/// `del name` (DELETE_NAME, DELETE_FAST): an access object loses its
/// value and stays.
pub fn del(slot: &mut Option<Value>, message: &str, caller: Caller, line: u32) -> PyResult<()> {
    match slot {
        Some(Value::Access(a)) => set(a, caller, None, line),
        Some(_) => {
            *slot = None;
            Ok(())
        }
        None => Err(PyErr::new(crate::ErrorKind::NameError, message, line)),
    }
}

/// The `access` statement for one name (`access_statement`): an access
/// object takes the variable's value, if any.
pub fn declare(slot: &mut Option<Value>, mode: i64, owner: Owner, line: u32) -> PyResult<()> {
    if let Some(Value::Access(_)) = slot {
        return Err(access_error("can't override access", line));
    }
    *slot = Some(new(slot.take(), owner, mode));
    Ok(())
}

/// `access_repr`. 1.0.1 shows the value's and owner's addresses; this
/// shows the value's address and the owning class's name.
pub fn repr(a: &AccessObj) -> String {
    let value = a.value.borrow().as_ref().map(|v| v.address()).unwrap_or(0);
    let owner = match &*a.owner.borrow() {
        Owner::Class(w) => w
            .upgrade()
            .map(|c| c.name.to_string())
            .unwrap_or_else(|| "0x0".to_string()),
        Owner::Module(_) | Owner::Scope => format!("0x{:x}", a as *const AccessObj as usize),
    };
    format!(
        "<access object, value 0x{value:x}, owner {owner}, type {}, mode {:04o}>",
        a.ty.unwrap_or("-"),
        a.mode
    )
}

/// `access_getattr`: `ac_value`, `ac_owner`, `ac_type` and `ac_mode`.
pub fn getattr(a: &AccessObj, name: &str, line: u32) -> PyResult<Value> {
    match name {
        "ac_value" => Ok(a.value.borrow().clone().unwrap_or(Value::None)),
        "ac_owner" => Ok(match &*a.owner.borrow() {
            Owner::Class(w) => w.upgrade().map(Value::Class).unwrap_or(Value::None),
            Owner::Module(_) | Owner::Scope => Value::None,
        }),
        "ac_type" => Ok(a.ty.map(Value::Type).unwrap_or(Value::None)),
        "ac_mode" => Ok(Value::Int(a.mode)),
        "__members__" => Ok(Value::list(
            ["ac_mode", "ac_owner", "ac_type", "ac_value"]
                .into_iter()
                .map(Value::str)
                .collect(),
        )),
        _ => Err(PyErr::new(crate::ErrorKind::AttributeError, name, line)),
    }
}

/// A variable as `eval()` sees it: the value of an access object the
/// running module may read, or the access object itself.
pub fn for_eval(slot: &Option<Value>) -> Option<Value> {
    match slot {
        Some(Value::Access(a)) => get(a, Caller::Module, 0).ok().or_else(|| slot.clone()),
        other => other.clone(),
    }
}
