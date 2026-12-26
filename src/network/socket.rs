use crate::network_address::NativeAddress;
use crate::system_errno::symbolic;
use socket2::{Domain, Socket, TcpKeepalive, Type};
use std::{
    cell::RefCell,
    io::{self, Read, Write},
    net::{Ipv4Addr, Shutdown, SocketAddr},
    os::unix::io::AsRawFd,
    rc::Rc,
    time::Duration,
};
use tsonic_runtime::wait;

struct State {
    socket: Socket,
    family: i32,
    bound: Option<Bound>,
}
impl Drop for State {
    fn drop(&mut self) {
        let _ = wait::interrupt(self.socket.as_raw_fd());
        if let Some(b) = &self.bound {
            b.remove()
        }
    }
}
struct Bound {
    dir: std::fs::File,
    name: std::ffi::CString,
    dev: libc::dev_t,
    ino: libc::ino_t,
}
impl Bound {
    fn open(path: &std::path::Path) -> io::Result<Self> {
        use std::os::unix::{ffi::OsStrExt, fs::OpenOptionsExt};
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(std::path::Path::new("."));
        let name = std::ffi::CString::new(
            path.file_name()
                .ok_or_else(|| io::Error::from_raw_os_error(libc::EINVAL))?
                .as_bytes(),
        )?;
        #[cfg(target_os = "linux")]
        let flags = libc::O_DIRECTORY | libc::O_PATH;
        #[cfg(target_os = "macos")]
        let flags = libc::O_DIRECTORY;
        let dir = std::fs::File::options()
            .read(true)
            .custom_flags(flags)
            .open(parent)?;
        Ok(Self {
            dir,
            name,
            dev: 0,
            ino: 0,
        })
    }
    fn info(&self) -> io::Result<libc::stat> {
        let mut stat = std::mem::MaybeUninit::uninit();
        // The live directory anchors the name across chdir. Never follow a replacement symlink.
        unsafe {
            if libc::fstatat(
                self.dir.as_raw_fd(),
                self.name.as_ptr(),
                stat.as_mut_ptr(),
                libc::AT_SYMLINK_NOFOLLOW,
            ) < 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok(stat.assume_init())
        }
    }
    fn remove(&self) {
        if let Ok(m) = self.info()
            && m.st_mode & libc::S_IFMT == libc::S_IFSOCK
            && m.st_dev == self.dev
            && m.st_ino == self.ino
        {
            // Same directory and terminated leaf as the verified stat above.
            unsafe {
                libc::unlinkat(self.dir.as_raw_fd(), self.name.as_ptr(), 0);
            }
        }
    }
}
#[derive(Clone)]
pub struct NativeSocket(Rc<RefCell<Option<State>>>);
impl PartialEq for NativeSocket {
    fn eq(&self, b: &Self) -> bool {
        Rc::ptr_eq(&self.0, &b.0)
    }
}
impl NativeSocket {
    pub(crate) fn wrap(socket: Socket, family: i32) -> io::Result<Self> {
        socket.set_nonblocking(true).map_err(symbolic)?;
        Ok(Self(Rc::new(RefCell::new(Some(State {
            socket,
            family,
            bound: None,
        })))))
    }
    pub(crate) fn with<T>(&self, f: impl FnOnce(&Socket) -> io::Result<T>) -> io::Result<T> {
        self.raw(f).map_err(symbolic)
    }
    fn raw<T>(&self, f: impl FnOnce(&Socket) -> io::Result<T>) -> io::Result<T> {
        let b = self.0.borrow();
        let s = b.as_ref().ok_or_else(closed)?;
        f(&s.socket)
    }
    fn family(&self) -> i32 {
        self.0.borrow().as_ref().map_or(-1, |s| s.family)
    }
}
fn closed() -> io::Error {
    io::Error::from_raw_os_error(libc::EBADF)
}
fn retry<T>(mut call: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    loop {
        match call() {
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            r => return r,
        }
    }
}
fn attempt<T>(call: impl FnMut() -> io::Result<T>) -> io::Result<Option<T>> {
    match retry(call) {
        Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(None),
        r => r.map(Some),
    }
}
fn gone(e: &io::Error) -> bool {
    matches!(e.raw_os_error(), Some(libc::ECONNRESET | libc::ENOTCONN))
}
pub fn socketOpen(family: i32, datagram: bool) -> io::Result<NativeSocket> {
    let domain = match family {
        4 => Domain::IPV4,
        6 => Domain::IPV6,
        _ => Domain::UNIX,
    };
    NativeSocket::wrap(
        Socket::new(
            domain,
            if datagram { Type::DGRAM } else { Type::STREAM },
            None,
        )
        .map_err(symbolic)?,
        family,
    )
}
pub fn socketClosed(s: &NativeSocket) -> bool {
    s.0.borrow().is_none()
}
pub fn socketClose(s: &NativeSocket) {
    s.0.borrow_mut().take();
}
pub fn socketIdle(s: &NativeSocket) -> bool {
    matches!(s.with(|fd|retry(||fd.peek(&mut [std::mem::MaybeUninit::uninit()]))),Err(e) if e.kind()==io::ErrorKind::WouldBlock)
}
pub fn socketBind(s: &NativeSocket, a: &NativeAddress) -> io::Result<()> {
    let mut b = s.0.borrow_mut();
    let state = b.as_mut().ok_or_else(|| symbolic(closed()))?;
    let bound =
        a.0.as_pathname()
            .map(Bound::open)
            .transpose()
            .map_err(symbolic)?;
    state.socket.bind(&a.0).map_err(symbolic)?;
    if let Some(mut bound) = bound {
        let m = bound.info().map_err(symbolic)?;
        bound.dev = m.st_dev;
        bound.ino = m.st_ino;
        state.bound = Some(bound);
    }
    Ok(())
}
pub fn socketName(s: &NativeSocket, peer: bool) -> io::Result<NativeAddress> {
    s.with(if peer {
        Socket::peer_addr
    } else {
        Socket::local_addr
    })
    .map(Into::into)
}
pub fn socketListen(s: &NativeSocket, n: i32) -> io::Result<()> {
    s.with(|fd| fd.listen(n))
}
pub fn socketAccept(s: &NativeSocket) -> io::Result<Option<NativeSocket>> {
    s.with(|fd| {
        attempt(|| {
            loop {
                match fd.accept() {
                    Err(e)
                        if matches!(e.raw_os_error(), Some(libc::ECONNABORTED | libc::EPROTO)) =>
                    {
                        continue;
                    }
                    r => break r,
                }
            }
        })
    })?
    .map(|(socket, _)| NativeSocket::wrap(socket, s.family()))
    .transpose()
}
pub fn socketStart(s: &NativeSocket, a: &NativeAddress) -> io::Result<bool> {
    match s.raw(|fd| fd.connect(&a.0)) {
        Err(e)
            if matches!(
                e.raw_os_error(),
                Some(libc::EINPROGRESS | libc::EINTR | libc::EALREADY)
            ) =>
        {
            Ok(false)
        }
        r => r.map(|_| true).map_err(symbolic),
    }
}
pub fn socketConnected(s: &NativeSocket) -> io::Result<()> {
    s.with(Socket::take_error)?
        .map_or(Ok(()), |e| Err(symbolic(e)))
}
pub fn socketDisconnect(s: &NativeSocket) -> io::Result<()> {
    s.with(|fd| {
        // A zeroed sockaddr with AF_UNSPEC disconnects a UDP peer. The kernel copies it during connect.
        unsafe {
            let a: libc::sockaddr = std::mem::zeroed();
            #[cfg(target_os = "macos")]
            let a = libc::sockaddr {
                sa_len: size_of_val(&a) as u8,
                ..a
            };
            if libc::connect(fd.as_raw_fd(), &a, size_of_val(&a) as _) < 0 {
                let e = io::Error::last_os_error();
                // Darwin can disconnect and still report a family error.
                #[cfg(target_os = "macos")]
                if matches!(e.raw_os_error(), Some(libc::EAFNOSUPPORT | libc::EINVAL))
                    && fd
                        .peer_addr()
                        .is_err_and(|p| p.raw_os_error() == Some(libc::ENOTCONN))
                {
                    return Ok(());
                }
                return Err(e);
            }
        }
        Ok(())
    })
}
pub fn socketEnd(s: &NativeSocket, closing: bool) -> io::Result<()> {
    match s.raw(|fd| fd.shutdown(Shutdown::Write)) {
        Err(e) if closing && gone(&e) => Ok(()),
        r => r.map_err(symbolic),
    }
}
pub async fn socketDelay(ms: u32) -> io::Result<()> {
    wait::sleep(Duration::from_millis(ms.into()))
        .map_err(io::Error::other)?
        .await
        .map_err(io::Error::other)
}
async fn ready(s: NativeSocket, read: bool) -> io::Result<()> {
    let fd = s.with(|fd| Ok(fd.as_raw_fd()))?;
    if read {
        wait::readable(fd)
            .map_err(io::Error::other)?
            .await
            .map_err(io::Error::other)?;
    } else {
        wait::writable(fd)
            .map_err(io::Error::other)?
            .await
            .map_err(io::Error::other)?;
    }
    Ok(())
}
pub fn socketReadable(s: &NativeSocket) -> impl Future<Output = io::Result<()>> + use<> {
    ready(s.clone(), true)
}
pub fn socketWritable(s: &NativeSocket) -> impl Future<Output = io::Result<()>> + use<> {
    ready(s.clone(), false)
}
pub fn socketRead(s: &NativeSocket, count: u32, closing: bool) -> io::Result<Option<Vec<u8>>> {
    let mut buf = vec![0; count as usize];
    match s.raw(|mut fd| attempt(|| fd.read(&mut buf))) {
        Ok(Some(n)) => {
            buf.truncate(n);
            Ok(Some(buf))
        }
        Ok(None) => Ok(None),
        Err(e) if closing && gone(&e) => Ok(Some(vec![])),
        Err(e) => Err(symbolic(e)),
    }
}
pub fn socketWrite(s: &NativeSocket, b: &[u8], off: u32) -> io::Result<u32> {
    let rest = b
        .get(off as usize..)
        .ok_or_else(|| io::Error::other("ERR_OUT_OF_RANGE: Offset exceeds byte count"))?;
    if rest.is_empty() {
        return Ok(0);
    }
    match s.with(|mut fd| attempt(|| fd.write(rest)))? {
        Some(0) => Err(io::ErrorKind::WriteZero.into()),
        n => Ok(n.unwrap_or(0) as u32),
    }
}
pub fn socketReuse(s: &NativeSocket, port: bool) -> io::Result<()> {
    s.with(|fd| {
        fd.set_reuse_address(true)?;
        if port {
            fd.set_reuse_port(true)?;
        }
        Ok(())
    })
}
pub fn socketOnlyV6(s: &NativeSocket, on: bool) -> io::Result<()> {
    s.with(|fd| fd.set_only_v6(on))
}
pub fn socketNoDelay(s: &NativeSocket, on: bool) -> io::Result<()> {
    if s.family() == 0 {
        return Ok(());
    }
    s.with(|fd| fd.set_tcp_nodelay(on))
}
pub fn socketKeepAlive(s: &NativeSocket, on: bool, ms: u32) -> io::Result<()> {
    s.with(|fd| {
        fd.set_keepalive(on)?;
        if on && ms >= 1000 {
            fd.set_tcp_keepalive(
                &TcpKeepalive::new()
                    .with_time(Duration::from_secs((ms / 1000).into()))
                    .with_interval(Duration::from_secs(1))
                    .with_retries(10),
            )?;
        }
        Ok(())
    })
}
pub fn socketReset(s: &NativeSocket) -> io::Result<()> {
    s.with(|fd| fd.set_linger(Some(Duration::ZERO)))
}
pub fn socketSetBuffer(s: &NativeSocket, send: bool, size: u32) -> io::Result<()> {
    s.with(|fd| {
        if send {
            fd.set_send_buffer_size(size as usize)
        } else {
            fd.set_recv_buffer_size(size as usize)
        }
    })
}
pub fn socketGetBuffer(s: &NativeSocket, send: bool) -> io::Result<u32> {
    s.with(if send {
        Socket::send_buffer_size
    } else {
        Socket::recv_buffer_size
    })
    .map(|v| v as u32)
}
#[cfg(target_os = "macos")]
fn multicast_byte(fd: &Socket, option: i32, value: u8) -> io::Result<()> {
    // Darwin ip(4) specifies u_char for IP_MULTICAST_TTL and IP_MULTICAST_LOOP.
    // setsockopt copies the single live byte before returning.
    let status = unsafe {
        libc::setsockopt(
            fd.as_raw_fd(),
            libc::IPPROTO_IP,
            option,
            std::ptr::from_ref(&value).cast(),
            1,
        )
    };
    if status < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}
pub fn socketTTL(s: &NativeSocket, ttl: u32, multi: bool) -> io::Result<()> {
    // OS socket options can treat -1 as a default or truncate to one byte.
    if ttl > 255 || (!multi && ttl == 0) {
        return Err(symbolic(io::Error::from_raw_os_error(libc::EINVAL)));
    }
    s.with(|fd| match (s.family(), multi) {
        (6, true) => fd.set_multicast_hops_v6(ttl),
        (6, false) => fd.set_unicast_hops_v6(ttl),
        #[cfg(target_os = "macos")]
        (_, true) => multicast_byte(
            fd,
            libc::IP_MULTICAST_TTL,
            ttl as u8,
        ),
        #[cfg(not(target_os = "macos"))]
        (_, true) => fd.set_multicast_ttl_v4(ttl),
        _ => fd.set_ttl_v4(ttl),
    })
}
pub fn socketFlag(s: &NativeSocket, broadcast: bool, on: bool) -> io::Result<()> {
    s.with(|fd| {
        if broadcast {
            fd.set_broadcast(on)
        } else if s.family() == 6 {
            fd.set_multicast_loop_v6(on)
        } else {
            #[cfg(target_os = "macos")]
            {
                multicast_byte(fd, libc::IP_MULTICAST_LOOP, u8::from(on))
            }
            #[cfg(not(target_os = "macos"))]
            {
                fd.set_multicast_loop_v4(on)
            }
        }
    })
}
pub fn socketMembership(
    s: &NativeSocket,
    g: &NativeAddress,
    local: Option<NativeAddress>,
    add: bool,
) -> io::Result<()> {
    if s.family() != crate::network_address::addressFamily(g) {
        return Err(io::Error::other(
            "EINVAL: Multicast group has a different address family",
        ));
    }
    if let Some(interface) = &local
        && crate::network_address::addressFamily(interface) != s.family()
    {
        return Err(io::Error::other(
            "EINVAL: Multicast interface has a different address family",
        ));
    }
    let local = local.and_then(|v| v.0.as_socket());
    s.with(|fd| match g.0.as_socket() {
        Some(SocketAddr::V4(a)) => {
            let ip = match local {
                Some(SocketAddr::V4(l)) => *l.ip(),
                _ => Ipv4Addr::UNSPECIFIED,
            };
            if add {
                fd.join_multicast_v4(a.ip(), &ip)
            } else {
                fd.leave_multicast_v4(a.ip(), &ip)
            }
        }
        Some(SocketAddr::V6(a)) => {
            let scope = match local {
                Some(SocketAddr::V6(l)) => l.scope_id(),
                _ => a.scope_id(),
            };
            if add {
                fd.join_multicast_v6(a.ip(), scope)
            } else {
                fd.leave_multicast_v6(a.ip(), scope)
            }
        }
        None => Err(io::ErrorKind::InvalidInput.into()),
    })
}
#[derive(Clone)]
pub struct NativePacket(Rc<(NativeAddress, Vec<u8>)>);
impl PartialEq for NativePacket {
    fn eq(&self, b: &Self) -> bool {
        Rc::ptr_eq(&self.0, &b.0)
    }
}
pub fn packetAddress(p: &NativePacket) -> NativeAddress {
    p.0.0.clone()
}
pub fn packetData(p: &NativePacket) -> Vec<u8> {
    p.0.1.clone()
}
pub fn socketReceive(s: &NativeSocket) -> io::Result<Option<NativePacket>> {
    let mut buf = Vec::<u8>::with_capacity(65536);
    let Some((n, a)) = s.with(|fd| attempt(|| fd.recv_from(buf.spare_capacity_mut())))? else {
        return Ok(None);
    };
    // recv_from initializes the reported prefix of the spare capacity.
    unsafe { buf.set_len(n) }
    Ok(Some(NativePacket(Rc::new((a.into(), buf)))))
}
pub fn socketSend(s: &NativeSocket, b: &[u8], dest: Option<NativeAddress>) -> io::Result<bool> {
    Ok(s.with(|fd| {
        attempt(|| match &dest {
            Some(a) => fd.send_to(b, &a.0),
            None => fd.send(b),
        })
    })?
    .is_some())
}
