pub use crate::events_signals::{nextSignal, prepareSignal, waitSignal};
pub use crate::process_native::{setStdinRawMode, stdinIsRaw};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::Rc,
};
use tsonic_runtime::{Failure, events};

#[derive(PartialEq, Copy, Clone)]
pub(crate) enum Kind {
    Ending(bool),
    Failure(bool),
    Warning,
    Stream(i32, bool),
    Signal(Option<i32>),
    Private(i64),
}
use Kind::*;
type Number = Box<dyn FnMut(i32) -> Result<(), Failure>>;
type Notice = Box<dyn FnMut(String, String, Option<String>, Option<String>) -> Result<(), Failure>>;
enum Handler {
    Number(Number),
    Notice(Notice),
}
#[derive(Clone)]
pub struct Owner(Rc<Registry>);
impl PartialEq for Owner {
    fn eq(&self, b: &Self) -> bool {
        Rc::ptr_eq(&self.0, &b.0)
    }
}
#[derive(Clone, PartialEq)]
pub struct Ticket {
    owner: Owner,
    id: i64,
}
#[derive(Default)]
struct Registry {
    next: Cell<i64>,
    handlers: RefCell<BTreeMap<i64, (Kind, Rc<RefCell<Handler>>)>>,
}
thread_local! {static OWNER:RefCell<Option<Owner>>=const{RefCell::new(None)};}
fn registry() -> Owner {
    OWNER.with_borrow_mut(|o| o.get_or_insert_with(|| Owner(Default::default())).clone())
}
fn install() -> Result<(), Failure> {
    if OWNER.with_borrow(Option::is_some) {
        return Ok(());
    }
    events::on_ending(|before, code| {
        if before {
            crate::events_warning::flush()?
        }
        let result = numbers(Ending(before), code);
        if !before {
            cleanup()
        }
        result
    })?;
    events::on_uncaught(|error, task| {
        let message = error.message();
        if task && notices(Kind::Failure(true), message.as_str(), "", None, None)? {
            return Ok(true);
        }
        notices(Kind::Failure(false), message.as_str(), "", None, None)
    })?;

    registry();
    Ok(())
}
fn restore_terminal() {
    if let Err(error) = crate::process_native::setStdinRawMode(false) {
        eprintln!("stdin: {error}");
    }
}
fn cleanup() {
    restore_terminal();
    crate::events_signals::end_reader();
    let owner = OWNER.take();
    if let Some(o) = owner {
        let table = o.0.handlers.take();
        for (kind, _) in table.values() {
            if let Signal(Some(n)) = kind {
                crate::events_signals::release(*n)
            }
        }
        drop(table)
    }
}
/// tsonic:loop
pub fn eventOwner() -> Owner {
    if let Err(e) = install() {
        tsonic_runtime::start::unhandled(e)
    }
    registry()
}
fn register(kind: Kind, handler: Handler) -> Ticket {
    let owner = eventOwner();
    let id = owner.0.next.get() + 1;
    owner.0.next.set(id);
    owner
        .0
        .handlers
        .borrow_mut()
        .insert(id, (kind, Rc::new(RefCell::new(handler))));
    Ticket { owner, id }
}
fn ids(owner: &Owner, kind: Kind) -> Vec<i64> {
    owner
        .0
        .handlers
        .borrow()
        .iter()
        .filter_map(|(&id, (k, _))| (*k == kind).then_some(id))
        .collect()
}
fn dispatch(
    kind: Kind,
    mut call: impl FnMut(&mut Handler) -> Result<(), Failure>,
) -> Result<bool, Failure> {
    let Some(owner) = OWNER.with_borrow(Clone::clone) else {
        return Ok(false);
    };
    let mut called = false;
    for id in ids(&owner, kind) {
        let h = owner.0.handlers.borrow().get(&id).map(|(_, h)| h.clone());
        if let Some(h) = h {
            let Ok(mut listener) = h.try_borrow_mut() else {
                // A port can close inside its message callback. Each private
                // listener handles one kind of notification, so only the other
                // listeners can handle the nested event.
                if matches!(kind, Private(_)) {
                    continue;
                }
                return Err(Failure::new(
                    "Recursive listener invocation".into(),
                    "node:events",
                ));
            };
            call(&mut listener)?;
            called = true
        }
    }
    Ok(called)
}
pub(crate) fn caught(error: Failure) -> Result<(), Failure> {
    if notices(
        Kind::Failure(false),
        error.message().as_str(),
        "",
        None,
        None,
    )? {
        Ok(())
    } else {
        Err(error)
    }
}
fn numbers(kind: Kind, n: i32) -> Result<(), Failure> {
    dispatch(kind, |h| {
        if let Handler::Number(f) = h {
            f(n)
        } else {
            unreachable!()
        }
    })?;
    Ok(())
}
pub(crate) fn notices(
    kind: Kind,
    message: &str,
    name: &str,
    code: Option<String>,
    detail: Option<String>,
) -> Result<bool, Failure> {
    dispatch(kind, |h| {
        if let Handler::Notice(f) = h {
            f(message.into(), name.into(), code.clone(), detail.clone())
        } else {
            unreachable!()
        }
    })
}
pub fn endingListener(
    before: bool,
    listener: impl FnMut(i32) -> Result<(), Failure> + 'static,
) -> Ticket {
    register(Ending(before), Handler::Number(Box::new(listener)))
}
pub fn failureListener(
    task: bool,
    listener: impl FnMut(String, String, Option<String>, Option<String>) -> Result<(), Failure>
    + 'static,
) -> Ticket {
    register(Kind::Failure(task), Handler::Notice(Box::new(listener)))
}
pub fn warningListener(
    listener: impl FnMut(String, String, Option<String>, Option<String>) -> Result<(), Failure>
    + 'static,
) -> Ticket {
    register(Warning, Handler::Notice(Box::new(listener)))
}
pub fn streamListener(
    fd: i32,
    drain: bool,
    listener: impl FnMut(String, String, Option<String>, Option<String>) -> Result<(), Failure>
    + 'static,
) -> Ticket {
    register(Stream(fd, drain), Handler::Notice(Box::new(listener)))
}
pub fn signalListener(
    number: Option<i32>,
    listener: impl FnMut(i32) -> Result<(), Failure> + 'static,
) -> Ticket {
    register(Signal(number), Handler::Number(Box::new(listener)))
}
pub fn dispatchSignal(_ticket: &Ticket, number: i32) -> Result<(), Failure> {
    numbers(Signal(Some(number)), number).or_else(caught)
}
pub fn reportStream(fd: i32, drain: bool, message: &str) -> Result<(), Failure> {
    notices(Stream(fd, drain), message, "", None, None)
        .map(|_| ())
        .or_else(caught)?;
    Ok(())
}
pub fn detach(ticket: &Ticket) {
    let old = ticket.owner.0.handlers.borrow_mut().remove(&ticket.id);
    if let Some((Signal(Some(n)), _)) = old {
        crate::events_signals::release(n)
    }
}
pub fn privateKey() -> i64 {
    use std::sync::atomic::{AtomicI64, Ordering};
    static KEY: AtomicI64 = AtomicI64::new(1);
    KEY.fetch_add(1, Ordering::Relaxed)
}
pub fn privateListener(
    key: i64,
    listener: impl FnMut(i32) -> Result<(), Failure> + 'static,
) -> Ticket {
    register(Private(key), Handler::Number(Box::new(listener)))
}
pub fn dispatchPrivate(key: i64, code: i32) -> Result<(), Failure> {
    numbers(Private(key), code)
}
pub fn endPrivate(key: i64) {
    if let Some(owner) = OWNER.with_borrow(Clone::clone) {
        for id in ids(&owner, Private(key)) {
            detach(&Ticket {
                owner: owner.clone(),
                id,
            })
        }
    }
}
/// tsonic:loop
pub fn endProgram(code: i32) -> ! {
    // Immediate and nested exits can bypass loop shutdown.
    restore_terminal();
    events::exit_now(code)
}
