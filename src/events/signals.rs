use crate::events_registry::Ticket;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    io,
    os::{fd::AsRawFd, unix::net::UnixDatagram},
    sync::{
        OnceLock,
        atomic::{AtomicI32, Ordering},
    },
};
use tsonic_runtime::{Failure, wait};
struct Pipe {
    rx: UnixDatagram,
    _tx: UnixDatagram,
}
static PIPE: OnceLock<Pipe> = OnceLock::new();
static OUT: AtomicI32 = AtomicI32::new(-1);
thread_local! {static READING: Cell<bool> = const { Cell::new(false) }; static SIGNALS:RefCell<HashMap<i32,(usize,libc::sigaction)>>=RefCell::default();}
unsafe extern "C" {
    safe fn sigemptyset(set: &mut libc::sigset_t) -> i32;
}
extern "C" fn receive(number: i32) {
    let b = number as u8;
    // The process-lifetime socket is nonblocking. Only async-signal-safe
    // operations run here, and interrupted code retains its errno.
    let saved = errno::errno();
    unsafe { libc::write(OUT.load(Ordering::Relaxed), (&b as *const u8).cast(), 1) };
    errno::set_errno(saved);
}
fn socket() -> io::Result<&'static UnixDatagram> {
    if PIPE.get().is_none() {
        let (rx, tx) = UnixDatagram::pair()?;
        rx.set_nonblocking(true)?;
        tx.set_nonblocking(true)?;
        let _ = PIPE.set(Pipe { rx, _tx: tx });
    }
    let pipe = PIPE.get().unwrap();
    OUT.store(pipe._tx.as_raw_fd(), Ordering::Relaxed);
    Ok(&pipe.rx)
}
/// tsonic:loop
pub fn prepareSignal(number: i32) -> io::Result<bool> {
    socket()?;
    SIGNALS.with_borrow_mut(|s| {
        if let Some((count, _)) = s.get_mut(&number) {
            *count += 1;
            return Ok(false);
        }
        // SAFETY: zero initializes signal flags and mask storage. sigaction copies the handler and fills old.
        {
            let mut action: libc::sigaction = unsafe { std::mem::zeroed() };
            let mut old = std::mem::MaybeUninit::uninit();
            if sigemptyset(&mut action.sa_mask) != 0 {
                return Err(crate::system_errno::symbolic(io::Error::last_os_error()));
            }
            action.sa_flags = libc::SA_RESTART;
            action.sa_sigaction = receive as *const () as usize;
            if unsafe { libc::sigaction(number, &action, old.as_mut_ptr()) } != 0 {
                return Err(crate::system_errno::symbolic(io::Error::last_os_error()));
            }
            s.insert(number, (1, unsafe { old.assume_init() }));
        }
        Ok(!READING.replace(true))
    })
}
pub(crate) fn release(n: i32) {
    SIGNALS.with_borrow_mut(|s| {
        if let Some((count, old)) = s.get_mut(&n) {
            *count -= 1;
            if *count != 0 {
                return;
            }
            // SAFETY: old came from sigaction on this signal.
            unsafe { libc::sigaction(n, old, std::ptr::null_mut()) };
            s.remove(&n);
            if s.is_empty() {
                if let Some(p) = PIPE.get() {
                    let _ = wait::interrupt(p.rx.as_raw_fd());
                }
            }
        }
    })
}
pub fn nextSignal(_ticket: &Ticket) -> io::Result<i32> {
    if SIGNALS.with_borrow(HashMap::is_empty) {
        READING.set(false);
        return Ok(-1);
    }
    let mut data = [0];
    match socket()?.recv(&mut data) {
        Ok(_) => Ok(data[0].into()),
        Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(0),
        Err(e) => Err(e),
    }
}
/// tsonic:loop
pub fn waitSignal(_ticket: &Ticket) -> impl Future<Output = Result<(), Failure>> + use<> {
    async {
        let fd = socket()
            .map_err(|e| tsonic_runtime::fault::from_native(e, "signal"))?
            .as_raw_fd();
        wait::readable(fd)?.await
    }
}

pub(crate) fn end_reader() {
    READING.set(false);
}
