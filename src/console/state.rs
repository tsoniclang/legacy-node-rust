use std::{cell::RefCell, collections::HashMap, rc::Rc};
#[derive(Default)]
struct State {
    depth: u32,
    counts: HashMap<String, i64>,
    times: HashMap<String, i64>,
}
#[derive(Clone, Default)]
pub struct ConsoleState(Rc<RefCell<State>>);
impl PartialEq for ConsoleState {
    fn eq(&self, b: &Self) -> bool {
        Rc::ptr_eq(&self.0, &b.0)
    }
}
impl ConsoleState {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn depth(&self) -> u32 {
        self.0.borrow().depth
    }
    pub fn setDepth(&self, value: u32) {
        self.0.borrow_mut().depth = value
    }
    pub fn count(&self, label: &str) -> Option<i64> {
        self.0.borrow().counts.get(label).copied()
    }
    pub fn setCount(&self, label: &str, value: i64) {
        self.0.borrow_mut().counts.insert(label.into(), value);
    }
    pub fn start(&self, label: &str) -> Option<i64> {
        self.0.borrow().times.get(label).copied()
    }
    pub fn setStart(&self, label: &str, value: Option<i64>) {
        let mut s = self.0.borrow_mut();
        if let Some(v) = value {
            s.times.insert(label.into(), v);
        } else {
            s.times.remove(label);
        }
    }
}
pub fn defaultState() -> ConsoleState {
    thread_local! {static DEFAULT:ConsoleState=ConsoleState::new();}
    DEFAULT.with(Clone::clone)
}
