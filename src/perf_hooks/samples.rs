use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};
use tsonic_runtime::wait;
pub struct NativeUsage(Duration, Duration);
impl NativeUsage {
    pub fn active(&self) -> f64 {
        self.0.as_secs_f64() * 1000.
    }
    pub fn idle(&self) -> f64 {
        self.1.as_secs_f64() * 1000.
    }
}
pub fn sampleUsage() -> NativeUsage {
    let (elapsed, idle) = crate::performance_clock::elapsedAndIdle();
    NativeUsage(elapsed.saturating_sub(idle), idle)
}
struct Samples {
    counts: Vec<u64>,
    min: u64,
    max: u64,
    count: u64,
    mean: f64,
    squares: f64,
}
impl Samples {
    fn empty() -> Self {
        Self {
            counts: vec![],
            min: i64::MAX as u64,
            max: 0,
            count: 0,
            mean: 0.,
            squares: 0.,
        }
    }
    fn record(&mut self, ns: u64) {
        self.count += 1;
        self.min = self.min.min(ns);
        self.max = self.max.max(ns);
        let diff = ns as f64 - self.mean;
        self.mean += diff / self.count as f64;
        self.squares += diff * (ns as f64 - self.mean);
        let shift = ns.checked_ilog2().unwrap_or(0).saturating_sub(10);
        let index = (ns >> shift) as usize + 1024 * shift as usize;
        if index >= self.counts.len() {
            self.counts.resize(index + 1, 0)
        }
        self.counts[index] += 1
    }
    fn rank(&self, p: f64) -> u64 {
        let target = (self.count as f64 * p / 100.).ceil() as u64;
        let mut total = 0;
        for (i, n) in self.counts.iter().enumerate() {
            total += n;
            if total > 0 && total >= target {
                let shift = (i / 1024).saturating_sub(1);
                return self
                    .max
                    .min((((i - shift * 1024) as u64) << shift) | ((1u64 << shift) - 1));
            }
        }
        self.max
    }
}
struct Monitor {
    samples: Samples,
    interval: Duration,
    timer: Option<wait::Timer>,
}
impl Drop for Monitor {
    fn drop(&mut self) {
        if let Some(t) = self.timer.take() {
            t.cancel()
        }
    }
}
#[derive(Clone)]
pub struct NativeDelay(Rc<RefCell<Monitor>>);
impl PartialEq for NativeDelay {
    fn eq(&self, b: &Self) -> bool {
        Rc::ptr_eq(&self.0, &b.0)
    }
}
impl NativeDelay {
    pub fn new(ms: u32) -> Self {
        Self(Rc::new(RefCell::new(Monitor {
            samples: Samples::empty(),
            interval: Duration::from_millis(ms as u64),
            timer: None,
        })))
    }
    /// tsonic:loop
    pub fn enable(&self) -> bool {
        let mut m = self.0.borrow_mut();
        if m.timer.is_some() {
            return false;
        }
        let weak = Rc::downgrade(&self.0);
        let interval = m.interval;
        let mut last = None;
        m.timer = Some(wait::program_timer(interval, move || {
            let Some(m) = weak.upgrade() else {
                return Ok(None);
            };
            let now = Instant::now();
            if let Some(before) = last.replace(now) {
                m.borrow_mut()
                    .samples
                    .record(now.duration_since(before).as_nanos() as u64)
            }
            Ok(Some(interval))
        }));
        true
    }
    pub fn disable(&self) -> bool {
        if let Some(t) = self.0.borrow_mut().timer.take() {
            t.cancel();
            true
        } else {
            false
        }
    }
    pub fn reset(&self) {
        self.0.borrow_mut().samples = Samples::empty()
    }
    pub fn min(&self) -> f64 {
        self.0.borrow().samples.min as f64
    }
    pub fn max(&self) -> f64 {
        self.0.borrow().samples.max as f64
    }
    pub fn mean(&self) -> f64 {
        let m = self.0.borrow();
        if m.samples.count == 0 {
            f64::NAN
        } else {
            m.samples.mean
        }
    }
    pub fn stddev(&self) -> f64 {
        let m = self.0.borrow();
        (m.samples.squares / m.samples.count as f64).sqrt()
    }
    pub fn percentile(&self, p: f64) -> f64 {
        self.0.borrow().samples.rank(p) as f64
    }
}
