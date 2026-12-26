use std::io;
#[cfg(target_os = "linux")]
pub fn processAge() -> io::Result<f64> {
    let s = std::fs::read_to_string("/proc/self/stat")?;
    let ticks: f64 = s
        .rsplit_once(')')
        .and_then(|(_, x)| x.split_whitespace().nth(19))
        .and_then(|x| x.parse().ok())
        .ok_or_else(|| io::Error::other("Invalid process start time"))?;
    // SAFETY: sysconf takes a scalar selector.
    let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    Ok((crate::process::clock(libc::CLOCK_BOOTTIME).as_secs_f64() - ticks / hz as f64).max(0.))
}
#[cfg(target_os = "linux")]
pub fn memoryNumbers() -> io::Result<[i64; 5]> {
    let s = std::fs::read_to_string("/proc/self/statm")?;
    let pages: i64 = s
        .split_whitespace()
        .nth(1)
        .and_then(|x| x.parse().ok())
        .ok_or_else(|| io::Error::other("Invalid resident size"))?;
    // SAFETY: both calls return values without retaining pointers.
    let (size, m) = unsafe { (libc::sysconf(libc::_SC_PAGESIZE), libc::mallinfo2()) };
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
    let mut r = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: getrlimit writes only to the supplied record.
    if unsafe { libc::getrlimit(libc::RLIMIT_AS, &mut r) } != 0 {
        return Err(io::Error::last_os_error());
    }
    if r.rlim_cur != libc::RLIM_INFINITY {
        result = (r.rlim_cur as i64).saturating_sub(if available { memoryNumbers()?[0] } else { 0 })
    }
    #[cfg(target_os = "linux")]
    {
        let read = |name: &str| {
            std::fs::read_to_string(format!("/sys/fs/cgroup/memory.{name}"))
                .ok()?
                .trim()
                .parse::<i64>()
                .ok()
        };
        if let Some(limit) = read("max") {
            result = result.min(
                limit
                    - if available {
                        read("current").unwrap_or(0)
                    } else {
                        0
                    },
            )
        }
    }
    Ok(result.max(0))
}
pub fn memoryLimit() -> io::Result<i64> {
    let b = bound(false)?;
    Ok(if b == i64::MAX { 0 } else { b })
}
pub fn availableBytes() -> io::Result<i64> {
    Ok(bound(true)?.min(crate::os::freeMemory()?))
}
#[cfg(target_os = "macos")]
pub use crate::system_macos::{memoryNumbers, processAge};
