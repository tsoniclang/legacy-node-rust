use crate::{
    network_socket::{NativeSocket, socketClose},
    network_tls::NativeSession,
};
use std::{
    cell::RefCell,
    collections::VecDeque,
    rc::Rc,
    time::{Duration, Instant},
};
use tsonic_runtime::wait;
#[derive(Clone)]
pub struct NativeIdle(Rc<(NativeSocket, Option<NativeSession>)>);
impl PartialEq for NativeIdle {
    fn eq(&self, b: &Self) -> bool {
        Rc::ptr_eq(&self.0, &b.0)
    }
}
pub fn idleSocket(p: &NativeIdle) -> NativeSocket {
    p.0.0.clone()
}
pub fn idleSession(p: &NativeIdle) -> Option<NativeSession> {
    p.0.1.clone()
}
struct Entry {
    key: String,
    pair: NativeIdle,
    at: Instant,
}
struct Pool {
    per: usize,
    total: usize,
    delay: Duration,
    newest: bool,
    evict: bool,
    entries: VecDeque<Entry>,
    timer: Option<wait::Timer>,
}
impl Pool {
    fn remove(&mut self, i: usize) {
        if let Some(old) = self.entries.remove(i) {
            socketClose(&old.pair.0.0)
        }
    }
    fn expire(&mut self) -> Option<Duration> {
        if self.delay.is_zero() {
            return None;
        }
        while let Some(head) = self.entries.front() {
            let elapsed = head.at.elapsed();
            if elapsed < self.delay {
                return Some(self.delay - elapsed);
            }
            self.remove(0);
        }
        None
    }
    fn admit(&mut self, key: &str) -> bool {
        if self.per == 0 || self.total == 0 {
            return false;
        }
        if let Some((i, _)) = self
            .entries
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, e)| e.key == key)
            .nth(self.per - 1)
        {
            if !self.evict {
                return false;
            }
            self.remove(i)
        }
        if self.entries.len() >= self.total {
            if !self.evict {
                return false;
            }
            self.remove(0)
        }
        true
    }
    fn disarm_if_empty(&mut self) {
        if self.entries.is_empty()
            && let Some(t) = self.timer.take()
        {
            t.cancel()
        }
    }
}
impl Drop for Pool {
    fn drop(&mut self) {
        if let Some(t) = self.timer.take() {
            t.cancel()
        }
        while !self.entries.is_empty() {
            self.remove(0)
        }
    }
}
#[derive(Clone)]
pub struct NativePool(Rc<RefCell<Pool>>);
impl PartialEq for NativePool {
    fn eq(&self, b: &Self) -> bool {
        Rc::ptr_eq(&self.0, &b.0)
    }
}
impl NativePool {
    pub fn new(per: u32, total: u32, lifetime: u64, newest: bool, evict: bool) -> Self {
        Self(Rc::new(RefCell::new(Pool {
            per: per as usize,
            total: total as usize,
            delay: Duration::from_nanos(lifetime),
            newest,
            evict,
            entries: VecDeque::new(),
            timer: None,
        })))
    }
}
pub fn makeRoom(pool: &NativePool, active: u32) {
    let mut p = pool.0.borrow_mut();
    while !p.entries.is_empty() && p.entries.len() + active as usize > p.total {
        p.remove(0)
    }
    p.disarm_if_empty()
}
pub fn clearIdle(pool: &NativePool) {
    let mut p = pool.0.borrow_mut();
    while !p.entries.is_empty() {
        p.remove(0)
    }
    p.disarm_if_empty()
}
pub fn takeIdle(pool: &NativePool, key: &str) -> Option<NativeIdle> {
    let mut p = pool.0.borrow_mut();
    p.expire();
    let i = if p.newest {
        p.entries.iter().rposition(|e| e.key == key)
    } else {
        p.entries.iter().position(|e| e.key == key)
    };
    let pair = i.and_then(|i| p.entries.remove(i)).map(|e| e.pair);
    p.disarm_if_empty();
    pair
}
/// tsonic:loop
pub fn saveIdle(pool: &NativePool, key: &str, s: &NativeSocket, session: Option<NativeSession>) {
    let mut p = pool.0.borrow_mut();
    p.expire();
    if !p.admit(key) {
        socketClose(s);
        return;
    }
    p.entries.push_back(Entry {
        key: key.into(),
        pair: NativeIdle(Rc::new((s.clone(), session))),
        at: Instant::now(),
    });
    if p.timer.is_none() && !p.delay.is_zero() {
        let state = Rc::downgrade(&pool.0);
        p.timer = Some(wait::program_timer(p.delay, move || {
            let Some(pool) = state.upgrade() else {
                return Ok(None);
            };
            let mut p = pool.borrow_mut();
            let delay = p.expire();
            if delay.is_none() {
                p.timer = None;
            }
            Ok(delay)
        }));
    }
}
