use crate::fs_handle::{job, open_file, read_at, write_at};
use std::{
    cell::RefCell,
    fs::File,
    io::{self, Write},
    rc::Rc,
    sync::Arc,
    task::{Poll, Waker},
};
#[derive(Default)]
struct State {
    request: Option<(String, String, u32)>,
    file: Option<Arc<File>>,
    fd: Option<i32>,
    pipe: Option<File>,
    auto: bool,
    position: Option<i64>,
    end: Option<i64>,
    count: u32,
    paused: bool,
    reading: bool,
    closed: bool,
    eof: bool,
    ready: Option<Vec<u8>>,
    error: Option<String>,
    waiters: Vec<Waker>,
}
#[derive(Clone)]
pub struct NativeStream(Rc<RefCell<State>>);
impl PartialEq for NativeStream {
    fn eq(&self, b: &Self) -> bool {
        Rc::ptr_eq(&self.0, &b.0)
    }
}
#[derive(Clone)]
pub struct Adoption {
    state: Rc<RefCell<State>>,
    owns: bool,
}
impl PartialEq for Adoption {
    fn eq(&self, b: &Self) -> bool {
        Rc::ptr_eq(&self.state, &b.state)
    }
}
fn stream(s: State) -> NativeStream {
    NativeStream(Rc::new(RefCell::new(s)))
}
pub(crate) fn standard(fd: i32) -> NativeStream {
    stream(State {
        fd: Some(fd),
        count: 65536,
        ..State::default()
    })
}
pub fn fileRequest(path: String, flags: String, mode: u32, autoClose: bool) -> NativeStream {
    stream(State {
        request: Some((path, flags, mode)),
        auto: autoClose,
        count: 65536,
        ..State::default()
    })
}
pub fn fileRange(file: &NativeStream, start: Option<i64>, end: Option<i64>, count: u32) {
    let mut s = file.0.borrow_mut();
    s.position = start.or(end.map(|_| 0));
    s.end = end;
    s.count = count.max(1);
}
pub fn adopt(stream: &NativeStream, owns: bool) -> Adoption {
    Adoption {
        state: stream.0.clone(),
        owns,
    }
}
pub(crate) fn pipe(file: Option<File>) -> NativeStream {
    stream(State {
        eof: file.is_none(),
        pipe: file,
        count: 65536,
        auto: true,
        ..State::default()
    })
}
pub(crate) fn end_unread(source: &NativeStream) {
    closePort(&adopt(source, true))
}
fn descriptor(port: &Adoption) -> Option<i32> {
    let s = port.state.borrow();
    s.fd.or_else(|| s.pipe.as_ref().map(std::os::fd::AsRawFd::as_raw_fd))
}
pub fn standardDescriptor(port: &Adoption) -> Option<i32> {
    port.state.borrow().fd
}
pub fn regular(port: &Adoption) -> bool {
    descriptor(port).is_none()
}
pub fn opening(port: &Adoption) -> bool {
    port.state.borrow().request.is_some()
}
pub fn openFile(port: &Adoption) -> impl Future<Output = io::Result<NativeStream>> + use<> {
    let request = port.state.borrow().request.clone();
    async move {
        let (path, flags, mode) = request.ok_or_else(closed)?;
        let file = job(move || open_file(&path, &flags, mode)).await?;
        Ok(stream(State {
            file: Some(Arc::new(file)),
            ..State::default()
        }))
    }
}
fn notify(port: &Adoption) {
    let pending = std::mem::take(&mut port.state.borrow_mut().waiters);
    for w in pending {
        w.wake()
    }
}
pub fn opened(port: &Adoption, stream: &NativeStream) {
    let mut s = port.state.borrow_mut();
    s.request = None;
    if !s.closed {
        s.file = stream.0.borrow().file.clone()
    }
    drop(s);
    notify(port)
}
pub fn failedFile(port: &Adoption, error: String) {
    let mut s = port.state.borrow_mut();
    s.request = None;
    s.error = Some(error);
    drop(s);
    notify(port)
}
fn closed() -> io::Error {
    io::Error::other("ERR_STREAM_DESTROYED: stream closed")
}
fn until(
    port: &Adoption,
    ready: fn(&State) -> bool,
) -> impl Future<Output = io::Result<()>> + use<> {
    let state = port.state.clone();
    std::future::poll_fn(move |cx| {
        let mut s = state.borrow_mut();
        if let Some(e) = &s.error {
            return Poll::Ready(Err(io::Error::other(e.clone())));
        }
        if s.closed || ready(&s) {
            Poll::Ready(Ok(()))
        } else {
            if !s.waiters.iter().any(|w| w.will_wake(cx.waker())) {
                s.waiters.push(cx.waker().clone())
            }
            Poll::Pending
        }
    })
}
pub fn waitOpen(port: &Adoption) -> impl Future<Output = io::Result<()>> + use<> {
    until(port, |s| s.request.is_none())
}
pub fn ended(port: &Adoption) -> bool {
    let s = port.state.borrow();
    s.eof || s.closed
}
pub fn pause(port: &Adoption, paused: bool) {
    port.state.borrow_mut().paused = paused;
    if !paused {
        notify(port)
    }
}
pub fn detach(port: &Adoption) {
    if port.owns {
        closePort(port)
    } else {
        pause(port, false)
    }
}
pub fn startRead(port: &Adoption, ahead: bool) -> bool {
    let mut s = port.state.borrow_mut();
    if s.reading
        || s.closed
        || s.eof
        || s.ready.is_some()
        || s.error.is_some()
        || (ahead && s.paused)
    {
        return false;
    }
    s.reading = true;
    true
}
pub fn readFileChunk(port: &Adoption) -> impl Future<Output = io::Result<Vec<u8>>> + use<> {
    let p = port.clone();
    async move {
        waitOpen(&p).await?;
        let (f, pos, n) = {
            let s = p.state.borrow();
            let n = s
                .end
                .map(|end| {
                    end.saturating_sub(s.position.unwrap_or(0))
                        .saturating_add(1)
                        .clamp(0, s.count as i64)
                })
                .unwrap_or(s.count as i64);
            (s.file.clone().ok_or_else(closed)?, s.position, n as usize)
        };
        job(move || {
            let mut data = vec![0; n];
            let size = read_at(&f, pos, &mut data)?;
            data.truncate(size);
            Ok(data)
        })
        .await
    }
}
pub fn deliver(port: &Adoption, data: Vec<u8>, error: Option<String>) {
    let mut s = port.state.borrow_mut();
    s.reading = false;
    if s.closed {
        return;
    }
    s.error = error;
    if data.is_empty() {
        s.eof = true;
        if s.auto {
            s.file = None
        }
    } else {
        s.position = s.position.map(|p| p.saturating_add(data.len() as i64));
        s.ready = Some(data)
    }
    drop(s);
    notify(port)
}
fn ready(fd: i32, events: i16) -> io::Result<bool> {
    let mut p = libc::pollfd {
        fd,
        events,
        revents: 0,
    };
    loop {
        // SAFETY: exactly one live pollfd, zero timeout.
        if unsafe { libc::poll(&mut p, 1, 0) } >= 0 {
            return Ok(p.revents != 0);
        }
        let e = io::Error::last_os_error();
        if e.kind() != io::ErrorKind::Interrupted {
            return Err(e);
        }
    }
}
pub fn takeBytes(port: &Adoption) -> io::Result<Option<Vec<u8>>> {
    let mut s = port.state.borrow_mut();
    if let Some(err) = &s.error {
        return Err(io::Error::other(err.clone()));
    }
    if s.paused || s.closed || s.eof {
        return Ok(None);
    }
    if let Some(fd) =
        s.fd.filter(|&fd| fd == 0)
            .or_else(|| s.pipe.as_ref().map(std::os::fd::AsRawFd::as_raw_fd))
        && ready(fd, libc::POLLIN)?
    {
        let mut bytes = vec![0; s.count as usize];
        let n = loop {
            // SAFETY: read writes at most the initialized length. No buffered read-ahead hides bytes from the readiness check.
            let n = unsafe { libc::read(fd, bytes.as_mut_ptr().cast(), bytes.len()) };
            if n < 0 {
                let e = io::Error::last_os_error();
                if e.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                if e.kind() == io::ErrorKind::WouldBlock {
                    return Ok(None);
                }
                return Err(e);
            }
            break n as usize;
        };
        if n == 0 {
            s.eof = true;
            return Ok(None);
        }
        bytes.truncate(n);
        return Ok(Some(bytes));
    }
    Ok(s.ready.take())
}
/// tsonic:loop
pub fn waitRead(port: &Adoption) -> impl Future<Output = io::Result<()>> + use<> {
    let p = port.clone();
    async move {
        if let Some(fd) = descriptor(&p) {
            while !ended(&p) && (p.state.borrow().paused || !ready(fd, libc::POLLIN)?) {
                if p.state.borrow().paused {
                    until(&p, |s| !s.paused).await?
                } else {
                    tsonic_runtime::wait::readable(fd)
                        .map_err(io::Error::other)?
                        .await
                        .map_err(io::Error::other)?
                }
            }
            Ok(())
        } else {
            until(&p, |s| s.eof || (!s.paused && s.ready.is_some())).await
        }
    }
}
pub fn checkWrite(port: &Adoption) -> io::Result<()> {
    let s = port.state.borrow();
    if let Some(err) = &s.error {
        return Err(io::Error::other(err.clone()));
    }
    if s.closed {
        return Err(closed());
    }
    Ok(())
}
pub fn writeFileChunk(
    port: &Adoption,
    data: Vec<u8>,
) -> impl Future<Output = io::Result<()>> + use<> {
    let s = port.state.borrow();
    let file = s.file.clone();
    let pos = s.position;
    job(move || {
        let f = file.ok_or_else(closed)?;
        let mut i = 0;
        while i < data.len() {
            let n = write_at(&f, pos.map(|p| p.saturating_add(i as i64)), &data[i..])?;
            if n == 0 {
                return Err(io::ErrorKind::WriteZero.into());
            }
            i += n
        }
        Ok(())
    })
}
pub fn wroteFile(port: &Adoption, count: u32) {
    let mut s = port.state.borrow_mut();
    s.position = s.position.map(|p| p.saturating_add(count.into()))
}
pub fn writeSome(port: &Adoption, data: &[u8], offset: u32) -> io::Result<u32> {
    let fd = descriptor(port).ok_or_else(closed)?;
    if !ready(fd, libc::POLLOUT)? {
        return Ok(0);
    }
    let bytes = data.get(offset as usize..).ok_or_else(closed)?;
    let part = &bytes[..bytes.len().min(4096)];
    let r = if let Some(file) = port.state.borrow().pipe.as_ref() {
        (&*file).write(part)
    } else if fd == 1 {
        io::stdout().write(part)
    } else {
        io::stderr().write(part)
    };
    match r {
        Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(0),
        x => x.map(|n| n as u32),
    }
}
/// tsonic:loop
pub fn waitWrite(port: &Adoption) -> impl Future<Output = io::Result<()>> + use<> {
    let p = port.clone();
    async move {
        let fd = descriptor(&p).ok_or_else(closed)?;
        while !ended(&p) && !ready(fd, libc::POLLOUT)? {
            tsonic_runtime::wait::writable(fd)
                .map_err(io::Error::other)?
                .await
                .map_err(io::Error::other)?
        }
        checkWrite(&p)
    }
}
pub fn endWriting(port: &Adoption) -> io::Result<()> {
    checkWrite(port)?;
    match standardDescriptor(port) {
        Some(1) => io::stdout().flush()?,
        Some(2) => io::stderr().flush()?,
        _ => (),
    }
    if port.state.borrow().auto {
        closePort(port)
    }
    Ok(())
}
pub fn closePort(port: &Adoption) {
    let mut s = port.state.borrow_mut();
    s.closed = true;
    if let Some(fd) =
        s.fd.or_else(|| s.pipe.as_ref().map(std::os::fd::AsRawFd::as_raw_fd))
    {
        let _ = tsonic_runtime::wait::interrupt(fd);
    }
    s.pipe = None;
    s.file = None;
    s.ready = None;
    s.request = None;
    drop(s);
    notify(port)
}
