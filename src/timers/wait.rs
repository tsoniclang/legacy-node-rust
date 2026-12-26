use crate::timers_handles::NativeTimer;
use std::{
    cell::RefCell,
    rc::Rc,
    task::{Poll, Waker},
    time::Duration,
};
use tsonic_runtime::{Failure, wait};
#[derive(Default)]
struct Ticks {
    pending: u64,
    waker: Option<Waker>,
}
#[derive(Clone)]
pub struct IntervalHandle {
    timer: NativeTimer,
    ticks: Rc<RefCell<Ticks>>,
}
impl PartialEq for IntervalHandle {
    fn eq(&self, b: &Self) -> bool {
        Rc::ptr_eq(&self.ticks, &b.ticks)
    }
}
/// tsonic:loop
pub async fn timeoutWait(milliseconds: u32, _referenced: bool) -> Result<(), Failure> {
    wait::sleep(Duration::from_millis(milliseconds.into()))?.await
}
/// tsonic:loop
pub async fn immediateWait(referenced: bool) -> Result<(), Failure> {
    timeoutWait(0, referenced).await
}
/// tsonic:loop
pub fn startInterval(delay: u32, referenced: bool) -> IntervalHandle {
    let ticks = Rc::new(RefCell::new(Ticks::default()));
    let source = ticks.clone();
    let timer = NativeTimer::schedule(
        move || {
            let w = {
                let mut state = source.borrow_mut();
                state.pending += 1;
                state.waker.take()
            };
            if let Some(w) = w {
                w.wake()
            }
            Ok(())
        },
        delay,
        true,
    );
    timer.set_ref(referenced);
    IntervalHandle { timer, ticks }
}
pub fn intervalWait(handle: &IntervalHandle) -> impl Future<Output = ()> + use<> {
    let ticks = handle.ticks.clone();
    std::future::poll_fn(move |cx| {
        let mut s = ticks.borrow_mut();
        if s.pending > 0 {
            s.pending -= 1;
            Poll::Ready(())
        } else {
            s.waker = Some(cx.waker().clone());
            Poll::Pending
        }
    })
}
pub fn clearInterval(handle: &IntervalHandle) {
    handle.timer.cancel();
    handle.ticks.borrow_mut().waker = None
}
