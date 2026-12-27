use std::{
    cell::RefCell,
    rc::Rc,
    task::{Poll, Waker},
};
#[derive(Default)]
struct State {
    ready: bool,
    waker: Option<Waker>,
}
#[derive(Clone)]
pub struct NativeSignal(Rc<RefCell<State>>);
impl PartialEq for NativeSignal {
    fn eq(&self, b: &Self) -> bool {
        Rc::ptr_eq(&self.0, &b.0)
    }
}
pub fn nativeSignal() -> NativeSignal {
    NativeSignal(Default::default())
}
pub fn nativeWait(signal: &NativeSignal) -> impl Future<Output = ()> + use<> {
    let state = signal.0.clone();
    std::future::poll_fn(move |cx| {
        let mut s = state.borrow_mut();
        if std::mem::take(&mut s.ready) {
            Poll::Ready(())
        } else {
            s.waker = Some(cx.waker().clone());
            Poll::Pending
        }
    })
}
pub fn nativeWake(signal: &NativeSignal) {
    let w = {
        let mut s = signal.0.borrow_mut();
        s.ready = true;
        s.waker.take()
    };
    if let Some(w) = w {
        w.wake()
    }
}
