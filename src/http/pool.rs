use crate::{
    network_pool::{NativePool, clearIdle},
    network_socket::{NativeSocket, socketClose},
};
use std::{cell::RefCell, rc::Rc};

struct Agent {
    idle: NativePool,
    active: Vec<NativeSocket>,
    generation: u64,
}
#[derive(Clone)]
pub struct NativeAgent(Rc<RefCell<Agent>>);
impl PartialEq for NativeAgent {
    fn eq(&self, b: &Self) -> bool {
        Rc::ptr_eq(&self.0, &b.0)
    }
}

pub fn newAgent(free: u32, total: u32, timeout: u32, newest: bool) -> NativeAgent {
    let idle = NativePool::new(free, total, u64::from(timeout) * 1_000_000, newest, false);
    NativeAgent(Rc::new(RefCell::new(Agent {
        idle,
        active: vec![],
        generation: 0,
    })))
}
thread_local! {
 static ARMED:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};
 static HTTP:NativeAgent=newAgent(256,u32::MAX,5000,true);
 static HTTPS:NativeAgent=newAgent(256,u32::MAX,5000,true);
}
fn arm() {
    if ARMED.get() {
        return;
    }
    if tsonic_runtime::wait::at_end(|| {
        HTTP.with(destroy);
        HTTPS.with(destroy);
        ARMED.set(false);
        Ok(())
    })
    .is_ok()
    {
        ARMED.set(true);
    }
}
/// tsonic:loop
pub fn globalPool(secure: bool) -> NativeAgent {
    arm();
    if secure {
        HTTPS.with(Clone::clone)
    } else {
        HTTP.with(Clone::clone)
    }
}
pub fn idlePool(agent: &NativeAgent) -> NativePool {
    arm();
    agent.0.borrow().idle.clone()
}
pub fn generation(agent: &NativeAgent) -> u64 {
    agent.0.borrow().generation
}
pub fn track(agent: &NativeAgent, s: &NativeSocket) {
    arm();
    agent.0.borrow_mut().active.push(s.clone());
}
pub fn untrack(agent: &NativeAgent, s: &NativeSocket) {
    let mut a = agent.0.borrow_mut();
    if let Some(i) = a.active.iter().position(|v| v == s) {
        a.active.swap_remove(i);
    }
}
pub fn destroy(agent: &NativeAgent) {
    let mut a = agent.0.borrow_mut();
    a.generation = a.generation.wrapping_add(1);
    clearIdle(&a.idle);
    for s in a.active.drain(..) {
        socketClose(&s)
    }
}
