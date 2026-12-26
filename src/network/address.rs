use socket2::SockAddr;
use std::{
    ffi::{CStr, CString},
    io,
    net::{IpAddr, SocketAddr, SocketAddrV6},
    sync::Arc,
};
#[derive(Clone)]
pub struct NativeAddress(pub(crate) Arc<SockAddr>);
impl PartialEq for NativeAddress {
    fn eq(&self, b: &Self) -> bool {
        Arc::ptr_eq(&self.0, &b.0)
    }
}
impl From<SockAddr> for NativeAddress {
    fn from(a: SockAddr) -> Self {
        Self(Arc::new(a))
    }
}
pub fn addressFamily(a: &NativeAddress) -> i32 {
    match a.0.as_socket() {
        Some(SocketAddr::V4(_)) => 4,
        Some(SocketAddr::V6(_)) => 6,
        _ => 0,
    }
}
pub fn addressPort(a: &NativeAddress) -> u16 {
    a.0.as_socket().map_or(0, |s| s.port())
}
pub fn addressText(a: &NativeAddress) -> String {
    if let Some(addr) = a.0.as_socket() {
        return addr.ip().to_string();
    }
    #[cfg(target_os = "linux")]
    if let Some(bytes) = a.0.as_abstract_namespace() {
        return format!("\0{}", String::from_utf8_lossy(bytes));
    }
    a.0.as_pathname()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default()
}
pub fn unixAddress(path: &str) -> io::Result<NativeAddress> {
    if path.is_empty() {
        return Err(io::Error::other("EINVAL: Empty socket path"));
    }
    if !path.starts_with('\0') && path.contains('\0') {
        return Err(io::Error::other(
            "ERR_INVALID_ARG_VALUE: NUL in socket path",
        ));
    }
    #[cfg(target_os = "macos")]
    if path.starts_with('\0') {
        return Err(io::Error::other(
            "EAFNOSUPPORT: Abstract Unix sockets require Linux",
        ));
    }
    SockAddr::unix(path).map(Into::into)
}
pub fn scopeIndex(zone: &str) -> io::Result<u32> {
    let s = CString::new(zone)?;
    // SAFETY: terminated interface name remains alive through this call.
    let i = unsafe { libc::if_nametoindex(s.as_ptr()) };
    if i == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(i)
    }
}
pub fn numericAddress(host: &str, port: u16, scope: u32) -> Option<NativeAddress> {
    let a = match host.parse().ok()? {
        IpAddr::V4(v) => SocketAddr::from((v, port)),
        IpAddr::V6(v) => SocketAddr::V6(SocketAddrV6::new(v, port, 0, scope)),
    };
    Some(SockAddr::from(a).into())
}
fn failure(code: i32) -> io::Error {
    let label = match code {
        libc::EAI_NONAME => "ENOTFOUND",
        libc::EAI_AGAIN => "EAI_AGAIN",
        libc::EAI_FAMILY => "EAI_FAMILY",
        libc::EAI_SERVICE => "EAI_SERVICE",
        _ => "EAI_FAIL",
    };
    io::Error::other(format!("{label}: address resolution failed"))
}
fn resolve(
    host: String,
    port: u16,
    family: i32,
    datagram: bool,
    flags: i32,
) -> io::Result<Vec<NativeAddress>> {
    let host = CString::new(host)?;
    let service = CString::new(port.to_string())?;
    #[cfg(target_os = "macos")]
    let flags = (flags & 7) | ((flags & 8) << 8) | ((flags & 16) << 4) | ((flags & 32) << 5);
    // SAFETY: addrinfo permits zero defaults. Both strings remain live. Each address is copied before the list is freed.
    unsafe {
        let mut hints: libc::addrinfo = std::mem::zeroed();
        hints.ai_flags = flags | libc::AI_NUMERICSERV;
        hints.ai_socktype = if datagram {
            libc::SOCK_DGRAM
        } else {
            libc::SOCK_STREAM
        };
        hints.ai_family = match family {
            4 => libc::AF_INET,
            6 => libc::AF_INET6,
            _ => libc::AF_UNSPEC,
        };
        let mut head = std::ptr::null_mut();
        let rc = libc::getaddrinfo(host.as_ptr(), service.as_ptr(), &hints, &mut head);
        if rc != 0 {
            return Err(failure(rc));
        }
        let mut p = head;
        let mut out = vec![];
        while let Some(a) = p.as_ref() {
            p = a.ai_next;
            if !a.ai_addr.is_null()
                && matches!(a.ai_family, libc::AF_INET | libc::AF_INET6)
                && (a.ai_addrlen as usize) <= size_of::<socket2::SockAddrStorage>()
            {
                let mut storage = std::mem::zeroed::<socket2::SockAddrStorage>();
                std::ptr::copy_nonoverlapping(
                    a.ai_addr.cast::<u8>(),
                    std::ptr::from_mut(&mut storage).cast(),
                    a.ai_addrlen as usize,
                );
                out.push(SockAddr::new(storage, a.ai_addrlen).into())
            }
        }
        if !head.is_null() {
            libc::freeaddrinfo(head)
        }
        Ok(out)
    }
}
pub async fn resolveHost(
    host: String,
    port: u16,
    family: i32,
    datagram: bool,
    flags: i32,
) -> io::Result<Vec<NativeAddress>> {
    tsonic_runtime::wait::work(move || resolve(host, port, family, datagram, flags))
        .map_err(io::Error::other)?
        .await
}
pub fn resolveService(a: &NativeAddress) -> impl Future<Output = io::Result<Vec<String>>> + use<> {
    let addr = a.clone();
    async move {
        tsonic_runtime::wait::work(move || {
            let mut host = [0; 1025];
            let mut service = [0; 64];
            // SAFETY: live SockAddr and two writable buffers with their sizes. Success guarantees terminated strings.
            unsafe {
                let rc = libc::getnameinfo(
                    addr.0.as_ptr().cast(),
                    addr.0.len(),
                    host.as_mut_ptr(),
                    1025,
                    service.as_mut_ptr(),
                    64,
                    libc::NI_NAMEREQD,
                );
                if rc != 0 {
                    return Err(failure(rc));
                }
                Ok(vec![
                    CStr::from_ptr(host.as_ptr()).to_string_lossy().into_owned(),
                    CStr::from_ptr(service.as_ptr())
                        .to_string_lossy()
                        .into_owned(),
                ])
            }
        })
        .map_err(io::Error::other)?
        .await
    }
}
