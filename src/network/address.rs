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
    // Filesystem names require a terminator. Linux abstract names include
    // the leading NUL in the address length and need no trailing byte.
    let capacity = if cfg!(target_os = "macos") { 104 } else { 108 };
    if path.len() + usize::from(!path.starts_with('\0')) > capacity {
        return Err(crate::system_errno::symbolic(io::Error::from_raw_os_error(
            libc::ENAMETOOLONG,
        )));
    }
    SockAddr::unix(path).map(Into::into)
}
fn nul() -> io::Error {
    io::Error::other("ERR_INVALID_ARG_VALUE: NUL in network name")
}
pub fn scopeIndex(zone: &str) -> io::Result<u32> {
    let s = CString::new(zone).map_err(|_| nul())?;
    // SAFETY: terminated interface name remains alive through this call.
    let i = unsafe { libc::if_nametoindex(s.as_ptr()) };
    if i == 0 {
        Err(crate::system_errno::symbolic(io::Error::last_os_error()))
    } else {
        Ok(i)
    }
}
pub fn numericAddress(host: &str, port: u16, scope: u32) -> io::Result<Option<NativeAddress>> {
    if host.contains('\0') {
        return Err(nul());
    }
    let Ok(ip) = host.parse() else {
        return Ok(None);
    };
    let a = match ip {
        IpAddr::V4(v) => SocketAddr::from((v, port)),
        IpAddr::V6(v) => SocketAddr::V6(SocketAddrV6::new(v, port, 0, scope)),
    };
    Ok(Some(SockAddr::from(a).into()))
}
fn failure(code: i32) -> io::Error {
    if code == libc::EAI_SYSTEM {
        return crate::system_errno::symbolic(io::Error::last_os_error());
    }
    #[cfg(target_os = "linux")]
    let (key, names) = (
        code.unsigned_abs(),
        [
            "EAI_BADFLAGS",
            "ENOTFOUND",
            "EAI_AGAIN",
            "EAI_FAIL",
            "ENOTFOUND",
            "EAI_FAMILY",
            "EAI_SOCKTYPE",
            "EAI_SERVICE",
            "EAI_ADDRFAMILY",
            "EAI_MEMORY",
            "EAI_SYSTEM",
            "EAI_OVERFLOW",
        ],
    );
    #[cfg(target_os = "macos")]
    let (key, names) = (
        code as u32,
        [
            "EAI_ADDRFAMILY",
            "EAI_AGAIN",
            "EAI_BADFLAGS",
            "EAI_FAIL",
            "EAI_FAMILY",
            "EAI_MEMORY",
            "ENOTFOUND",
            "ENOTFOUND",
            "EAI_SERVICE",
            "EAI_SOCKTYPE",
            "EAI_SYSTEM",
            "EAI_BADHINTS",
            "EAI_PROTOCOL",
            "EAI_OVERFLOW",
        ],
    );
    let label = names
        .get(key.wrapping_sub(1) as usize)
        .map_or_else(|| format!("EAI_{code}"), |s| s.to_string());
    io::Error::other(format!("{label}: address resolution failed"))
}
struct Addresses(std::ptr::NonNull<libc::addrinfo>);
impl Drop for Addresses {
    fn drop(&mut self) {
        // One successful getaddrinfo owns the entire chain.
        unsafe { libc::freeaddrinfo(self.0.as_ptr()) }
    }
}
fn resolve(
    host: String,
    port: u16,
    family: i32,
    datagram: bool,
    flags: i32,
) -> io::Result<Vec<NativeAddress>> {
    let host = CString::new(host).map_err(|_| nul())?;
    let service = CString::new(port.to_string())?;
    #[cfg(target_os = "macos")]
    let flags = (flags & 7) | ((flags & 8) << 8) | ((flags & 16) << 4) | ((flags & 32) << 5);
    let hints = libc::addrinfo {
        ai_flags: flags | libc::AI_NUMERICSERV,
        ai_socktype: if datagram {
            libc::SOCK_DGRAM
        } else {
            libc::SOCK_STREAM
        },
        ai_family: match family {
            4 => libc::AF_INET,
            6 => libc::AF_INET6,
            _ => libc::AF_UNSPEC,
        },
        ai_protocol: 0,
        ai_addrlen: 0,
        ai_addr: std::ptr::null_mut(),
        ai_canonname: std::ptr::null_mut(),
        ai_next: std::ptr::null_mut(),
    };
    // Both strings and hints are borrowed until getaddrinfo returns.
    let mut result = std::mem::MaybeUninit::uninit();
    let rc =
        unsafe { libc::getaddrinfo(host.as_ptr(), service.as_ptr(), &hints, result.as_mut_ptr()) };
    if rc != 0 {
        return Err(failure(rc));
    }
    // Success initializes the head, which owns every borrowed node below.
    let Some(head) = std::ptr::NonNull::new(unsafe { result.assume_init() }) else {
        return Ok(vec![]);
    };
    Ok(Addresses(head).collect())
}
impl Addresses {
    fn collect(&self) -> Vec<NativeAddress> {
        // The chain is valid until this owner drops.
        let mut p = self.0.as_ptr();
        let mut out = vec![];
        while let Some(a) = unsafe { p.as_ref() } {
            p = a.ai_next;
            if !a.ai_addr.is_null()
                && match a.ai_family {
                    libc::AF_INET => a.ai_addrlen as usize >= size_of::<libc::sockaddr_in>(),
                    libc::AF_INET6 => a.ai_addrlen as usize >= size_of::<libc::sockaddr_in6>(),
                    _ => false,
                }
                && (a.ai_addrlen as usize) <= size_of::<socket2::SockAddrStorage>()
            {
                // The native family and bounded length describe exactly the bytes copied.
                let mut storage = socket2::SockAddrStorage::zeroed();
                unsafe {
                    std::ptr::copy_nonoverlapping(
                        a.ai_addr.cast::<u8>(),
                        std::ptr::from_mut(&mut storage).cast(),
                        a.ai_addrlen as usize,
                    )
                };
                out.push(unsafe { SockAddr::new(storage, a.ai_addrlen) }.into())
            }
        }
        out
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
            let mut host = [0u8; 1025];
            let mut service = [0u8; 64];
            // The socket lives through the call. Each pointer addresses
            // the stated number of writable bytes, including the terminator.
            let rc = unsafe {
                libc::getnameinfo(
                    addr.0.as_ptr().cast(),
                    addr.0.len(),
                    host.as_mut_ptr().cast(),
                    host.len() as _,
                    service.as_mut_ptr().cast(),
                    service.len() as _,
                    libc::NI_NAMEREQD,
                )
            };
            if rc != 0 {
                return Err(failure(rc));
            }
            let text = |bytes: &[u8]| {
                CStr::from_bytes_until_nul(bytes)
                    .map(|name| name.to_string_lossy().into_owned())
                    .map_err(io::Error::other)
            };
            Ok(vec![text(&host)?, text(&service)?])
        })
        .map_err(io::Error::other)?
        .await
    }
}
