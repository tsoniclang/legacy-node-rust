use super::Process;
use std::{
    io::{self, Error, Read, Result, Write},
    os::fd::AsRawFd,
    time::{Duration, Instant},
};
pub(super) fn read(p: &mut Process, i: usize) -> Result<bool> {
    if !matches!(i, 1 | 2) {
        return Err(Error::other("Invalid output pipe"));
    }
    let Some(file) = p.pipes[i].as_mut() else {
        return Ok(true);
    };
    let out = &mut p.outputs[i - 1];
    let start = out.len();
    out.resize(start + (p.limit - start + 1).min(65536), 0);
    let result = loop {
        match file.read(&mut out[start..]) {
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            r => break r,
        }
    };
    match result {
        Err(e) => {
            out.truncate(start);
            if e.kind() == io::ErrorKind::WouldBlock {
                return Ok(false);
            }
            return Err(e);
        }
        Ok(n) => {
            out.truncate((start + n).min(p.limit));
            if start + n > p.limit {
                if p.error.is_none() {
                    p.error = Some("ENOBUFS".into());
                    p.stop_collection()?;
                }
            } else if n > 0 {
                return Ok(false);
            }
        }
    }
    super::release(&mut p.pipes[i]);
    Ok(true)
}
fn write(p: &mut Process, data: &mut &[u8]) -> Result<()> {
    if let Some(input) = &mut p.pipes[0] {
        match input.write(data) {
            Ok(n) if n < data.len() => {
                *data = &data[n..];
                return Ok(());
            }
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
                ) =>
            {
                return Ok(());
            }
            Err(e) if e.kind() != io::ErrorKind::BrokenPipe => return Err(e),
            _ => (),
        }
        super::release(&mut p.pipes[0]);
    }
    Ok(())
}
fn watch(fd: Option<&impl AsRawFd>, events: i16) -> libc::pollfd {
    libc::pollfd {
        fd: fd.map_or(-1, AsRawFd::as_raw_fd),
        events,
        revents: 0,
    }
}
pub(super) fn pump(p: &mut Process, mut input: &[u8], timeout: u32) -> Result<()> {
    let mut deadline =
        (timeout != 0).then(|| Instant::now() + Duration::from_millis(timeout.into()));
    write(p, &mut input)?;
    while p.monitor.is_some() || p.pipes[1..].iter().any(Option::is_some) {
        let mut delay = -1;
        if let Some(end) = deadline {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                p.stop_collection()?;
                deadline = None;
                continue;
            } else {
                delay = left.as_nanos().div_ceil(1000000).min(i32::MAX as u128) as i32
            }
        }
        let mut fds = [
            watch(p.pipes[0].as_ref(), libc::POLLOUT),
            watch(p.pipes[1].as_ref(), libc::POLLIN),
            watch(p.pipes[2].as_ref(), libc::POLLIN),
            watch(p.monitor.as_ref(), libc::POLLIN),
        ];
        // poll has exclusive access to these four entries. Unused descriptors are -1.
        if unsafe { libc::poll(fds.as_mut_ptr(), 4, delay) } < 0 {
            let e = Error::last_os_error();
            if e.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(e);
        }
        if fds[0].revents != 0 {
            write(p, &mut input)?
        }
        for i in 1..=2 {
            if fds[i].revents != 0 {
                read(p, i)?;
            }
        }
        if fds[3].revents != 0 {
            p.wait()?;
            super::release(&mut p.pipes[0]);
        }
    }
    Ok(())
}
