use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};
use tsonic_runtime::{Failure, wait};
struct State {
    timer: RefCell<Option<wait::Timer>>,
    delay: Duration,
    cancelled: Cell<bool>,
    referenced: Cell<bool>,
}
#[derive(Clone)]
pub struct NativeTimer(Rc<State>);
impl PartialEq for NativeTimer {
    fn eq(&self, b: &Self) -> bool {
        Rc::ptr_eq(&self.0, &b.0)
    }
}
impl NativeTimer {
    pub(crate) fn new(delay: Duration) -> Self {
        Self(Rc::new(State {
            timer: RefCell::default(),
            delay,
            cancelled: Cell::new(false),
            referenced: Cell::new(true),
        }))
    }
    pub(crate) fn schedule(
        mut callback: impl FnMut() -> Result<(), Failure> + 'static,
        ms: u32,
        repeat: bool,
    ) -> Self {
        let delay = Duration::from_millis(ms.into());
        let handle = Self::new(delay);
        let active = handle.clone();
        let timer = wait::program_timer(delay, move || {
            if !repeat {
                active.0.timer.take();
            }
            if let Err(e) = callback() {
                active.0.timer.take();
                return Err(e);
            }
            Ok((repeat && !active.cancelled()).then_some(delay))
        });
        handle.attach(timer)
    }
    pub(crate) fn attach(self, timer: wait::Timer) -> Self {
        self.0.timer.replace(Some(timer));
        self
    }
    pub(crate) fn cancel(&self) {
        self.0.cancelled.set(true);
        if let Some(t) = self.0.timer.take() {
            t.cancel()
        }
    }
    pub(crate) fn refresh(&self) {
        if let Some(t) = self.0.timer.borrow().as_ref() {
            t.refresh(self.0.delay)
        }
    }
    pub(crate) fn closed(&self) -> bool {
        self.0.timer.borrow().is_none()
    }
    pub(crate) fn cancelled(&self) -> bool {
        self.0.cancelled.get()
    }
    pub(crate) fn has_ref(&self) -> bool {
        !self.closed() && self.0.referenced.get()
    }
    pub(crate) fn set_ref(&self, value: bool) {
        if !self.closed() {
            self.0.referenced.set(value)
        }
    }
}
