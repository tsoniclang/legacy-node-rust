use std::{
    cell::RefCell,
    io,
    rc::Rc,
    time::{Duration, Instant, SystemTime},
};
use tsonic_runtime::{Failure, wait};
#[derive(Clone)]
struct Entry {
    name: String,
    kind: String,
    start: f64,
    duration: f64,
    detail: Option<String>,
}
type Callback = Box<dyn FnMut() -> Result<(), Failure>>;
#[derive(Default)]
struct Observer {
    handler: Option<Callback>,
    active: Option<bool>,
    types: Vec<String>,
    pending: Vec<Entry>,
    scheduled: bool,
    ended: bool,
}
#[derive(Clone, Default)]
pub struct NativeObserver(Rc<RefCell<Observer>>);
impl PartialEq for NativeObserver {
    fn eq(&self, b: &Self) -> bool {
        Rc::ptr_eq(&self.0, &b.0)
    }
}
#[derive(Clone, Default)]
pub struct NativeEntries(Rc<RefCell<Vec<Entry>>>);
impl PartialEq for NativeEntries {
    fn eq(&self, b: &Self) -> bool {
        Rc::ptr_eq(&self.0, &b.0)
    }
}
thread_local! {
 static CLOCK:(Instant,SystemTime,Duration)=(Instant::now(),SystemTime::now(),wait::idle_time());
 static HISTORY:NativeEntries=Default::default();
 static ACTIVE:RefCell<Vec<NativeObserver>>=Default::default();
}
pub fn nativeNow() -> f64 {
    CLOCK.with(|c| c.0.elapsed().as_secs_f64() * 1000.)
}
pub fn nativeTimeOrigin() -> f64 {
    CLOCK.with(|c| {
        c.1.duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs_f64()
            * 1000.
    })
}
pub fn nativeTimeline() -> NativeEntries {
    HISTORY.with(Clone::clone)
}
pub fn nativeObserver() -> NativeObserver {
    NativeObserver::default()
}
pub fn nativeRegister(
    observer: &NativeObserver,
    handler: impl FnMut() -> Result<(), Failure> + 'static,
) {
    observer.0.borrow_mut().handler = Some(Box::new(handler));
}
fn append(observer: &NativeObserver, e: &Entry) {
    let mut state = observer.0.borrow_mut();
    state.pending.push(e.clone());
    if state.scheduled {
        return;
    }
    state.scheduled = true;
    let weak = Rc::downgrade(&observer.0);
    wait::program_timer(Duration::ZERO, move || {
        let Some(rc) = weak.upgrade() else {
            return Ok(None);
        };
        let callback = {
            let mut s = rc.borrow_mut();
            s.scheduled = false;
            if s.pending.is_empty() {
                return Ok(None);
            }
            s.handler.take()
        };
        if let Some(mut f) = callback {
            let result = f();
            let mut s = rc.borrow_mut();
            if !s.ended {
                s.handler = Some(f)
            }
            result?;
        }
        Ok(None)
    });
}
/// tsonic:loop
pub fn nativeObserve(
    observer: &NativeObserver,
    types: &[tsonic_runtime::Text],
    single: bool,
    buffered: bool,
) -> io::Result<()> {
    let mut s = observer.0.borrow_mut();
    if s.active.is_some_and(|v| v != single) {
        return Err(io::Error::other(
            "ERR_INVALID_ARG_VALUE: Cannot switch observation mode",
        ));
    }
    if s.active.is_none() {
        ACTIVE.with_borrow_mut(|a| a.push(observer.clone()))
    }
    s.active = Some(single);
    if !single {
        s.types.clear()
    }
    for t in types {
        if !s.types.iter().any(|name| name == t.as_str()) {
            s.types.push(t.to_string())
        }
    }
    drop(s);
    if single && buffered {
        for e in nativeTimeline().0.borrow().iter() {
            if types.iter().any(|t| t.as_str() == e.kind) {
                append(observer, e)
            }
        }
    }
    Ok(())
}
pub fn nativeDisconnect(observer: &NativeObserver) {
    ACTIVE.with_borrow_mut(|a| a.retain(|o| o != observer));
    let mut s = observer.0.borrow_mut();
    s.active = None;
    s.types.clear();
    s.pending.clear()
}
pub fn nativeEnd(observer: &NativeObserver) {
    nativeDisconnect(observer);
    let mut s = observer.0.borrow_mut();
    s.ended = true;
    let callback = s.handler.take();
    drop(s);
    drop(callback)
}
pub fn nativeTake(observer: &NativeObserver) -> NativeEntries {
    NativeEntries(Rc::new(RefCell::new(std::mem::take(
        &mut observer.0.borrow_mut().pending,
    ))))
}
/// tsonic:loop
pub fn nativeRecord(name: &str, kind: &str, start: f64, duration: f64, detail: Option<String>) {
    let e = Entry {
        name: name.into(),
        kind: kind.into(),
        start,
        duration,
        detail,
    };
    ACTIVE.with_borrow(|a| {
        for o in a {
            if o.0.borrow().types.contains(&e.kind) {
                append(o, &e)
            }
        }
    });
    nativeTimeline().0.borrow_mut().push(e)
}
pub fn nativeClear(kind: &str, name: Option<String>) {
    nativeTimeline()
        .0
        .borrow_mut()
        .retain(|e| e.kind != kind || name.as_ref().is_some_and(|n| n != &e.name))
}
pub fn nativeCount(source: &NativeEntries) -> u32 {
    source.0.borrow().len() as u32
}
fn field<T>(source: &NativeEntries, index: u32, get: impl FnOnce(&Entry) -> T) -> io::Result<T> {
    source
        .0
        .borrow()
        .get(index as usize)
        .map(get)
        .ok_or_else(|| io::Error::other(format!("ERR_OUT_OF_RANGE: no entry {index}")))
}
pub fn nativeDetail(source: &NativeEntries, index: u32) -> io::Result<Option<String>> {
    field(source, index, |e| e.detail.clone())
}
pub fn nativeName(source: &NativeEntries, index: u32) -> io::Result<String> {
    field(source, index, |e| e.name.clone())
}
pub fn nativeType(source: &NativeEntries, index: u32) -> io::Result<String> {
    field(source, index, |e| e.kind.clone())
}
pub fn nativeStart(source: &NativeEntries, index: u32) -> io::Result<f64> {
    field(source, index, |e| e.start)
}
pub fn nativeDuration(source: &NativeEntries, index: u32) -> io::Result<f64> {
    field(source, index, |e| e.duration)
}

// The usage sample and nativeNow have the same origin.
pub fn elapsedAndIdle() -> (Duration, Duration) {
    CLOCK.with(|c| (c.0.elapsed(), wait::idle_time().saturating_sub(c.2)))
}
