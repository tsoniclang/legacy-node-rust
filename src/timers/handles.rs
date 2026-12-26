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
    pub fn activity(timer: wait::Timer) -> Self {
        Self(Rc::new(State {
            timer: RefCell::new(Some(timer)),
            delay: Duration::ZERO,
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
        let state = Rc::new(State {
            timer: RefCell::default(),
            delay,
            cancelled: Cell::new(false),
            referenced: Cell::new(true),
        });
        let active = state.clone();
        let timer = wait::program_timer(delay, move || {
            if !repeat {
                active.timer.take();
            }
            if let Err(e) = callback() {
                active.timer.take();
                return Err(e);
            }
            Ok((repeat && !active.cancelled.get()).then_some(delay))
        });
        state.timer.replace(Some(timer));
        Self(state)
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
