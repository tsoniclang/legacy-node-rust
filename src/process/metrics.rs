use std::io;
#[cfg(target_os = "linux")]
#[path = "cgroup.rs"]
mod cgroup;
#[cfg(target_os = "linux")]
pub fn processAge() -> io::Result<f64> {
    let s = std::fs::read_to_string("/proc/self/stat")?;
    let ticks: f64 = s
        .rsplit_once(')')
        .and_then(|(_, x)| x.split_whitespace().nth(19))
        .and_then(|x| x.parse().ok())
        .ok_or_else(|| io::Error::other("Invalid process start time"))?;
    let hz = rustix::param::clock_ticks_per_second();
    Ok(
        (crate::process::clock(rustix::time::ClockId::Boottime).as_secs_f64() - ticks / hz as f64)
            .max(0.),
    )
}
#[cfg(target_os = "linux")]
pub fn memoryNumbers() -> io::Result<[i64; 5]> {
    let s = std::fs::read_to_string("/proc/self/statm")?;
    let pages: i64 = s
        .split_whitespace()
        .nth(1)
        .and_then(|x| x.parse().ok())
        .ok_or_else(|| io::Error::other("Invalid resident size"))?;
    let size = rustix::param::page_size() as i64;
    unsafe extern "C" {
        safe fn mallinfo2() -> libc::mallinfo2;
    }
    let m = mallinfo2();
    Ok([
        pages * size,
        (m.arena + m.hblkhd) as i64,
        (m.uordblks + m.hblkhd) as i64,
        0,
        0,
    ])
}
fn bound(available: bool) -> io::Result<i64> {
    let mut result = i64::MAX;
    if let Some(current) = rustix::process::getrlimit(rustix::process::Resource::As).current {
        result = (current as i64).saturating_sub(if available { memoryNumbers()?[0] } else { 0 })
    }
    #[cfg(target_os = "linux")]
    {
        result = result.min(cgroup::limit(available)?);
    }
    Ok(result.max(0))
}
pub fn memoryLimit() -> io::Result<i64> {
    let b = bound(false)?;
    Ok(if b == i64::MAX { 0 } else { b })
}
#[cfg(target_os = "linux")]
pub fn availableBytes() -> io::Result<i64> {
    Ok(bound(true)?.min(crate::os::freeMemory()?))
}
#[cfg(target_os = "macos")]
pub use crate::system_macos::{availableBytes, memoryNumbers, processAge};
