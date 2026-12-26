use std::{cell::RefCell, rc::Rc, time::Duration};
use tsonic_runtime::{Failure, wait};
type Handler = Box<dyn FnMut() -> Result<(), Failure>>;
#[derive(Clone)]
pub struct NativeTurn(Rc<RefCell<Option<Handler>>>);
impl PartialEq for NativeTurn {
    fn eq(&self, b: &Self) -> bool {
        Rc::ptr_eq(&self.0, &b.0)
    }
}
pub fn nativeTurn(handler: impl FnMut() -> Result<(), Failure> + 'static) -> NativeTurn {
    let slot = NativeTurn(Rc::new(RefCell::new(Some(Box::new(handler)))));
    let saved = slot.clone();
    if let Err(e) = wait::at_end(move || {
        nativeCancel(&saved);
        Ok(())
    }) {
        tsonic_runtime::start::unhandled(e)
    }
    slot
}
/// tsonic:loop
pub fn nativeRefresh(turn: &NativeTurn) {
    let slot = turn.clone();
    wait::program_timer(Duration::ZERO, move || {
        let handler = slot.0.take();
        if let Some(mut h) = handler {
            h()?
        }
        Ok(None)
    });
}
pub fn nativeCancel(turn: &NativeTurn) {
    turn.0.take();
}
/// tsonic:loop
pub fn uncaught(error: &Failure) {
    tsonic_runtime::start::unhandled(error.clone())
}
