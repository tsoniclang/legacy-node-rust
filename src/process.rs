use std::{env, io};
pub fn programArguments() -> Vec<String> {
    let mut args: Vec<_> = env::args_os()
        .map(|s| s.to_string_lossy().into_owned())
        .collect();
    let exe = env::current_exe()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| args.first().cloned().unwrap_or_default());
    args.insert(0, exe);
    args
}

pub fn environmentNames() -> Vec<String> {
    crate::system_environment::names()
}
pub fn setVariable(name: &str, value: &str) {
    crate::system_environment::change(name, Some(value))
}
pub fn unsetVariable(name: &str) {
    crate::system_environment::change(name, None)
}
pub fn changeDirectory(path: &str) -> io::Result<()> {
    env::set_current_dir(path).map_err(crate::system_errno::symbolic)
}
pub fn executablePath() -> io::Result<String> {
    Ok(env::current_exe()
        .map_err(crate::system_errno::symbolic)?
        .to_string_lossy()
        .into_owned())
}
use std::{
    ffi::{CStr, CString},
    time::Duration,
};
use tsonic_runtime::events;
pub fn programStatus() -> Option<i32> {
    events::status()
}
pub fn setProgramStatus(code: Option<i32>) {
    events::set_status(code)
}
pub fn processNumber() -> i32 {
    std::process::id() as i32
}
pub fn parentNumber() -> i32 {
    // SAFETY: getppid has no pointer arguments.
    unsafe { libc::getppid() }
}
pub fn onFirstThread() -> bool {
    // SAFETY: both queries take no arguments.
    #[cfg(target_os = "linux")]
    unsafe {
        libc::gettid() == libc::getpid()
    }
    #[cfg(target_os = "macos")]
    unsafe {
        libc::pthread_main_np() != 0
    }
}
pub fn userNumber(effective: bool) -> u32 {
    // SAFETY: these queries have no pointer arguments.
    unsafe {
        if effective {
            libc::geteuid()
        } else {
            libc::getuid()
        }
    }
}
pub fn groupNumber(effective: bool) -> u32 {
    // SAFETY: these queries have no pointer arguments.
    unsafe {
        if effective {
            libc::getegid()
        } else {
            libc::getgid()
        }
    }
}
pub fn groupNumbers() -> io::Result<Vec<u32>> {
    // SAFETY: null for the sizing call, then space for n group IDs.
    unsafe {
        let n = libc::getgroups(0, std::ptr::null_mut());
        if n < 0 {
            return Err(crate::system_errno::symbolic(io::Error::last_os_error()));
        }
        let mut v = vec![0; n as usize];
        let count = libc::getgroups(n, v.as_mut_ptr());
        if count < 0 {
            return Err(crate::system_errno::symbolic(io::Error::last_os_error()));
        }
        v.truncate(count as usize);
        let g = groupNumber(true);
        if !v.contains(&g) {
            v.push(g)
        }
        Ok(v)
    }
}
fn ok(code: i32) -> io::Result<()> {
    if code < 0 {
        Err(crate::system_errno::symbolic(io::Error::last_os_error()))
    } else {
        Ok(())
    }
}
pub fn abortProgram() -> ! {
    std::process::abort()
}
pub fn signalProcess(pid: i32, number: i32) -> io::Result<bool> {
    // SAFETY: kill takes integer arguments only.
    ok(unsafe { libc::kill(pid, number) })?;
    Ok(true)
}
pub fn writeMask(mask: u32) -> u32 {
    // SAFETY: umask takes a mode value only. The Tsonic caller restricts writes to the program thread.
    unsafe { libc::umask(mask as _) as u32 }
}
pub fn readMask() -> u32 {
    #[cfg(target_os = "linux")]
    if let Ok(s) = std::fs::read_to_string("/proc/self/status") {
        if let Some(m) = s
            .lines()
            .find_map(|l| u32::from_str_radix(l.strip_prefix("Umask:")?.trim(), 8).ok())
        {
            return m;
        }
    }
    let mask = writeMask(0o777);
    writeMask(mask);
    mask
}
pub fn setNumber(user: bool, effective: bool, number: u32) -> io::Result<()> {
    // SAFETY: all four functions accept scalar IDs.
    ok(unsafe {
        match (user, effective) {
            (true, true) => libc::seteuid(number),
            (true, false) => libc::setuid(number),
            (false, true) => libc::setegid(number),
            _ => libc::setgid(number),
        }
    })
}
// The native declaration borrows a list. A slice has a distinct ABI.
pub fn setSupplementary(groups: &Vec<u32>) -> io::Result<()> {
    // SAFETY: groups contains exactly the supplied number of gids.
    ok(unsafe {
        libc::setgroups(
            groups.len().try_into().map_err(io::Error::other)?,
            groups.as_ptr(),
        )
    })
}
pub fn initializeGroups(user: &str, group: u32) -> io::Result<()> {
    let user = CString::new(user).map_err(io::Error::other)?;
    // SAFETY: user is NUL terminated and alive for this call.
    ok(unsafe { libc::initgroups(user.as_ptr(), group as _) })
}
pub fn accountNumber(name: &str, user: bool) -> io::Result<u32> {
    let name = CString::new(name).map_err(io::Error::other)?;
    if user {
        return Ok(account(Some(&name), 0)?.0);
    }
    let mut buf = vec![0; 65536];
    let mut group = std::mem::MaybeUninit::uninit();
    let mut found = std::ptr::null_mut();
    // SAFETY: storage is writable for the requested length. Only a successful lookup initializes group.
    unsafe {
        let rc = libc::getgrnam_r(
            name.as_ptr(),
            group.as_mut_ptr(),
            buf.as_mut_ptr(),
            buf.len(),
            &mut found,
        );
        if rc == libc::ENOENT || (rc == 0 && found.is_null()) {
            return Err(io::Error::other(
                "ERR_UNKNOWN_CREDENTIAL: No such user or group",
            ));
        }
        if rc != 0 {
            return Err(crate::system_errno::symbolic(io::Error::from_raw_os_error(
                rc,
            )));
        }
        Ok(group.assume_init().gr_gid)
    }
}
pub(crate) fn account(
    name: Option<&CStr>,
    id: u32,
) -> io::Result<(u32, u32, String, String, String)> {
    let mut buf = vec![0; 65536];
    let mut pw = std::mem::MaybeUninit::uninit();
    let mut found = std::ptr::null_mut();
    // SAFETY: getpw*_r writes to local storage and returns strings in buf. Copy before buf expires.
    unsafe {
        let rc = match name {
            Some(n) => libc::getpwnam_r(
                n.as_ptr(),
                pw.as_mut_ptr(),
                buf.as_mut_ptr(),
                buf.len(),
                &mut found,
            ),
            None => libc::getpwuid_r(id, pw.as_mut_ptr(), buf.as_mut_ptr(), buf.len(), &mut found),
        };
        if rc == libc::ENOENT || (rc == 0 && found.is_null()) {
            return Err(io::Error::other(
                "ERR_UNKNOWN_CREDENTIAL: No such user or group",
            ));
        }
        if rc != 0 {
            return Err(crate::system_errno::symbolic(io::Error::from_raw_os_error(
                rc,
            )));
        }
        let p = pw.assume_init();
        let text = |v| CStr::from_ptr(v).to_string_lossy().into_owned();
        Ok((
            p.pw_uid,
            p.pw_gid,
            text(p.pw_name),
            text(p.pw_shell),
            text(p.pw_dir),
        ))
    }
}
pub fn accountName(number: u32) -> io::Result<String> {
    Ok(account(None, number)?.2)
}
thread_local! {static TITLE:std::cell::RefCell<String>=std::cell::RefCell::new(env::args_os().next().unwrap_or_default().to_string_lossy().into_owned());}
pub fn currentTitle() -> String {
    TITLE.with_borrow(Clone::clone)
}
pub fn updateTitle(text: &str) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    let short = &text[..text.floor_char_boundary(63)];
    #[cfg(target_os = "linux")]
    let short = text;
    let name = CString::new(short).map_err(io::Error::other)?;
    // SAFETY: name is terminated. prctl copies at most 16 bytes.
    #[cfg(target_os = "linux")]
    ok(unsafe { libc::prctl(libc::PR_SET_NAME, name.as_ptr(), 0, 0, 0) })?;
    #[cfg(target_os = "macos")]
    {
        // SAFETY: pthread_setname_np copies the live C string.
        let rc = unsafe { libc::pthread_setname_np(name.as_ptr()) };
        if rc < 0 {
            return Err(crate::system_errno::symbolic(io::Error::last_os_error()));
        }
        if rc != 0 {
            return Err(crate::system_errno::symbolic(io::Error::from_raw_os_error(
                rc,
            )));
        }
    }
    TITLE.with_borrow_mut(|t| text.clone_into(t));
    Ok(())
}
pub(crate) fn clock(id: libc::clockid_t) -> Duration {
    let mut t = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: t is writable for one timespec.
    unsafe { libc::clock_gettime(id, &mut t) };
    Duration::new(t.tv_sec as u64, t.tv_nsec as u32)
}
pub fn monotonicTime() -> i64 {
    clock(libc::CLOCK_MONOTONIC).as_nanos() as i64
}
fn usage(who: libc::c_int) -> io::Result<libc::rusage> {
    let mut data = std::mem::MaybeUninit::uninit();
    // SAFETY: getrusage fills data on success.
    unsafe {
        ok(libc::getrusage(who, data.as_mut_ptr()))?;
        Ok(data.assume_init())
    }
}
fn micros(t: libc::timeval) -> i64 {
    t.tv_sec * 1000000 + t.tv_usec as i64
}
pub fn cpuNumbers(thread: bool) -> io::Result<[i64; 2]> {
    #[cfg(target_os = "macos")]
    if thread {
        return crate::system_macos::thread_cpu();
    }
    let who = libc::RUSAGE_SELF;
    #[cfg(target_os = "linux")]
    let who = if thread { libc::RUSAGE_THREAD } else { who };
    let u = usage(who)?;
    Ok([micros(u.ru_utime), micros(u.ru_stime)])
}
pub fn resourceNumbers() -> io::Result<[i64; 16]> {
    let u = usage(libc::RUSAGE_SELF)?;
    Ok([
        micros(u.ru_utime),
        micros(u.ru_stime),
        u.ru_maxrss / if cfg!(target_os = "macos") { 1024 } else { 1 },
        u.ru_ixrss,
        u.ru_idrss,
        u.ru_isrss,
        u.ru_minflt,
        u.ru_majflt,
        u.ru_nswap,
        u.ru_inblock,
        u.ru_oublock,
        u.ru_msgsnd,
        u.ru_msgrcv,
        u.ru_nsignals,
        u.ru_nvcsw,
        u.ru_nivcsw,
    ])
}
pub use crate::process_metrics::{availableBytes, memoryLimit, memoryNumbers, processAge};
