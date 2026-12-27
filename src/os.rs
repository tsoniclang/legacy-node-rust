use std::{
    ffi::CStr,
    io,
    net::{Ipv4Addr, Ipv6Addr},
};
pub fn targetArchitecture() -> String {
    if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "x64"
    }
    .into()
}
pub fn processors() -> u32 {
    std::thread::available_parallelism().map_or(1, |n| n.get() as u32)
}
pub fn accountFolder() -> io::Result<String> {
    Ok(crate::process::account(None, crate::process::userNumber(true))?.4)
}
pub fn accountDetails(
    username: &mut tsonic_runtime::Text,
    uid: &mut i64,
    gid: &mut i64,
    shell: &mut tsonic_runtime::Text,
    homedir: &mut tsonic_runtime::Text,
) -> io::Result<()> {
    let (u, g, n, s, h) = crate::process::account(None, crate::process::userNumber(true))?;
    *username = n.as_str().into();
    *uid = u.into();
    *gid = g.into();
    *shell = s.as_str().into();
    *homedir = h.as_str().into();
    Ok(())
}
fn uname(field: fn(&rustix::system::Uname) -> &CStr) -> io::Result<String> {
    Ok(field(&rustix::system::uname())
        .to_string_lossy()
        .into_owned())
}
pub fn kernelMachine() -> io::Result<String> {
    uname(rustix::system::Uname::machine)
}
pub fn releaseName() -> io::Result<String> {
    uname(rustix::system::Uname::release)
}
pub fn versionName() -> io::Result<String> {
    uname(rustix::system::Uname::version)
}
pub fn systemName() -> io::Result<String> {
    uname(rustix::system::Uname::sysname)
}
pub fn machineName() -> io::Result<String> {
    uname(rustix::system::Uname::nodename)
}
pub fn loadAverages() -> io::Result<Vec<f64>> {
    let mut values = vec![0.; 3];
    // SAFETY: three writable doubles.
    if unsafe { libc::getloadavg(values.as_mut_ptr(), 3) } != 3 {
        return Err(io::Error::last_os_error());
    }
    Ok(values)
}
pub fn processPriority(pid: i32) -> io::Result<i32> {
    if pid < 0 {
        return Err(io::Error::from_raw_os_error(libc::ESRCH));
    }
    Ok(rustix::process::getpriority_process(
        rustix::process::Pid::from_raw(pid),
    )?)
}
pub fn setProcessPriority(pid: i32, priority: i32) -> io::Result<()> {
    if pid < 0 {
        return Err(io::Error::from_raw_os_error(libc::ESRCH));
    }
    Ok(rustix::process::setpriority_process(
        rustix::process::Pid::from_raw(pid),
        priority,
    )?)
}
pub struct NetworkRow {
    index: u32,
    addr: String,
    mask: String,
    version: i32,
    hardware: String,
    local: bool,
    zone: Option<u32>,
}
impl NetworkRow {
    pub fn owner(&self) -> u32 {
        self.index
    }
    pub fn address(&self) -> String {
        self.addr.clone()
    }
    pub fn netmask(&self) -> String {
        self.mask.clone()
    }
    pub fn family(&self) -> i32 {
        self.version
    }
    pub fn mac(&self) -> String {
        self.hardware.clone()
    }
    pub fn internal(&self) -> bool {
        self.local
    }
    pub fn scope(&self) -> Option<u32> {
        self.zone
    }
}
fn address(a: *const libc::sockaddr) -> Option<(String, i32, Option<u32>)> {
    if a.is_null() {
        return None;
    }
    // The getifaddrs chain keeps these addresses live. Darwin may shorten
    // a netmask, so never create a full reference to a short record.
    let family = unsafe { (*a).sa_family } as i32;
    #[cfg(target_os = "macos")]
    {
        let len = unsafe { (*a).sa_len } as usize;
        // The chain lends exactly sa_len bytes. A compact netmask omits trailing zeros.
        let bytes = unsafe { std::slice::from_raw_parts(a.cast::<u8>(), len) };
        if family == libc::AF_INET && len < size_of::<libc::sockaddr_in>() {
            let mask = mask_bytes::<4>(bytes, std::mem::offset_of!(libc::sockaddr_in, sin_addr));
            return Some((Ipv4Addr::from(mask).to_string(), 4, None));
        }
        if family == libc::AF_INET6 && len < size_of::<libc::sockaddr_in6>() {
            let mask = mask_bytes::<16>(bytes, std::mem::offset_of!(libc::sockaddr_in6, sin6_addr));
            return Some((Ipv6Addr::from(mask).to_string(), 6, Some(0)));
        }
    }
    match family {
        libc::AF_INET => Some((
            Ipv4Addr::from(
                unsafe { (*a.cast::<libc::sockaddr_in>()).sin_addr }
                    .s_addr
                    .to_ne_bytes(),
            )
            .to_string(),
            4,
            None,
        )),
        libc::AF_INET6 => {
            let ip = unsafe { &*a.cast::<libc::sockaddr_in6>() };
            Some((
                Ipv6Addr::from(ip.sin6_addr.s6_addr).to_string(),
                6,
                Some(ip.sin6_scope_id),
            ))
        }
        _ => None,
    }
}
#[cfg(any(test, target_os = "macos"))]
fn mask_bytes<const N: usize>(record: &[u8], offset: usize) -> [u8; N] {
    let mut result = [0; N];
    if let Some(bytes) = record.get(offset..) {
        let n = N.min(bytes.len());
        result[..n].copy_from_slice(&bytes[..n]);
    }
    result
}
#[test]
fn compact_masks() {
    assert_eq!(mask_bytes::<4>(&[0, 0, 255, 128], 2), [255, 128, 0, 0]);
    assert_eq!(mask_bytes::<16>(&[], 8), [0; 16]);
    assert_eq!(mask_bytes::<4>(&[1, 2, 3, 4, 5], 0), [1, 2, 3, 4]);
}
fn interface_addresses(row: &libc::ifaddrs) -> Option<(String, String, i32, Option<u32>)> {
    let (addr, version, zone) = address(row.ifa_addr)?;
    let (mask, ..) = address(row.ifa_netmask)?;
    Some((addr, mask, version, zone))
}

struct Interfaces(std::ptr::NonNull<libc::ifaddrs>);
impl Drop for Interfaces {
    fn drop(&mut self) {
        // This head owns the full chain returned by getifaddrs.
        unsafe { libc::freeifaddrs(self.0.as_ptr()) }
    }
}
pub fn networkSnapshot(names: &mut Vec<tsonic_runtime::Text>) -> io::Result<Vec<NetworkRow>> {
    let mut start = std::mem::MaybeUninit::uninit();
    let mut rows = vec![];
    names.clear();
    let mut mac = std::collections::HashMap::new();
    // SAFETY: getifaddrs owns the linked records until freeifaddrs. Copy names and addresses before freeing.
    {
        unsafe extern "C" {
            safe fn getifaddrs(out: &mut std::mem::MaybeUninit<*mut libc::ifaddrs>) -> i32;
        }
        if getifaddrs(&mut start) != 0 {
            return Err(io::Error::last_os_error());
        }
        let Some(head) = std::ptr::NonNull::new(unsafe { start.assume_init() }) else {
            return Ok(rows);
        };
        let chain = Interfaces(head);
        let mut next = chain.0.as_ptr();
        while let Some(row) = unsafe { next.as_ref() } {
            next = row.ifa_next;
            let active = (libc::IFF_UP | libc::IFF_RUNNING) as u32;
            if row.ifa_name.is_null() || row.ifa_flags & active != active {
                continue;
            }
            let name = unsafe { CStr::from_ptr(row.ifa_name) }
                .to_string_lossy()
                .into_owned();
            if let Some(bytes) = hardware(row.ifa_addr) {
                mac.insert(name.clone(), hardware_text(bytes));
            }
            let Some((addr, mask, version, zone)) = interface_addresses(row) else {
                continue;
            };
            let index = names
                .iter()
                .position(|n| n.as_str() == name)
                .unwrap_or_else(|| {
                    names.push(name.as_str().into());
                    names.len() - 1
                }) as u32;
            rows.push(NetworkRow {
                index,
                addr,
                mask,
                version,
                hardware: String::new(),
                local: row.ifa_flags & libc::IFF_LOOPBACK as u32 != 0,
                zone,
            })
        }
    }
    for r in &mut rows {
        r.hardware = mac
            .get(names[r.index as usize].as_str())
            .cloned()
            .unwrap_or_else(|| "00:00:00:00:00:00".into())
    }
    Ok(rows)
}
fn hardware_text(bytes: [u8; 6]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(":")
}
fn hardware(a: *const libc::sockaddr) -> Option<[u8; 6]> {
    // SAFETY: the live getifaddrs link address contains the indicated number of bytes.
    #[cfg(target_os = "linux")]
    {
        if unsafe { a.as_ref() }?.sa_family as i32 != libc::AF_PACKET {
            return None;
        }
        let s = unsafe { &*a.cast::<libc::sockaddr_ll>() };
        if s.sll_halen != 6 {
            return None;
        }
        s.sll_addr[..6].try_into().ok()
    }
    #[cfg(target_os = "macos")]
    {
        if a.is_null() {
            return None;
        }
        // A link address is variable-sized. Only read fields covered by its length.
        let len = unsafe { (*a).sa_len } as usize;
        let record = unsafe { std::slice::from_raw_parts(a.cast::<u8>(), len) };
        use std::mem::offset_of;
        if *record.get(offset_of!(libc::sockaddr_dl, sdl_family))? as i32 != libc::AF_LINK
            || *record.get(offset_of!(libc::sockaddr_dl, sdl_alen))? != 6
        {
            return None;
        }
        let offset = offset_of!(libc::sockaddr_dl, sdl_data)
            + *record.get(offset_of!(libc::sockaddr_dl, sdl_nlen))? as usize;
        record.get(offset..offset + 6)?.try_into().ok()
    }
}
#[cfg(target_os = "linux")]
pub fn freeMemory() -> io::Result<i64> {
    if let Ok(info) = std::fs::read_to_string("/proc/meminfo") {
        if let Some(bytes) = info
            .lines()
            .find_map(|line| line.strip_prefix("MemAvailable:"))
            .and_then(|line| line.split_whitespace().next())
            .and_then(|kb| kb.parse::<i64>().ok())
            .and_then(|kb| kb.checked_mul(1024))
        {
            return Ok(bytes);
        }
    }
    let s = rustix::system::sysinfo();
    Ok((s.freeram * s.mem_unit as u64) as i64)
}
#[cfg(target_os = "linux")]
pub fn totalMemory() -> io::Result<i64> {
    let s = rustix::system::sysinfo();
    Ok((s.totalram * s.mem_unit as u64) as i64)
}
#[cfg(target_os = "linux")]
pub fn systemUptime() -> f64 {
    crate::process::clock(rustix::time::ClockId::Boottime).as_secs_f64()
}
#[cfg(target_os = "linux")]
pub fn cpuSnapshot(
    models: &mut Vec<tsonic_runtime::Text>,
    speeds: &mut Vec<u32>,
    times: &mut Vec<f64>,
) -> io::Result<()> {
    let cpu = std::fs::read_to_string("/proc/cpuinfo")?;
    let stats = std::fs::read_to_string("/proc/stat")?;
    let scale = 1000. / rustix::param::clock_ticks_per_second() as f64;
    models.clear();
    speeds.clear();
    times.clear();
    for block in cpu.split("\n\n") {
        let value = |key: &str| {
            block
                .lines()
                .filter_map(|l| l.split_once(':'))
                .find_map(|(k, v)| (k.trim() == key).then(|| v.trim()))
        };
        let Some(id) = value("processor") else {
            continue;
        };
        let key = format!("cpu{id} ");
        let Some(line) = stats.lines().find_map(|l| l.strip_prefix(&key)) else {
            continue;
        };
        let v: Vec<f64> = line
            .split_whitespace()
            .map(|v| v.parse::<f64>().unwrap_or(0.) * scale)
            .collect();
        if v.len() < 6 {
            continue;
        }
        models.push(value("model name").unwrap_or("unknown").into());
        speeds.push(
            value("cpu MHz")
                .and_then(|s| s.parse::<f64>().ok())
                .unwrap_or_default() as u32,
        );
        times.extend([v[0], v[1], v[2], v[3], v[5]]);
    }
    Ok(())
}
#[cfg(target_os = "macos")]
pub use crate::system_macos::{cpuSnapshot, freeMemory, systemUptime, totalMemory};
