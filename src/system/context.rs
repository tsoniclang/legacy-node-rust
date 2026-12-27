use std::{env, io};
pub fn workingFolder() -> io::Result<String> {
    Ok(env::current_dir()?.to_string_lossy().into_owned())
}
pub fn variable(name: &str) -> Option<String> {
    crate::system_environment::get(name)
}

use std::sync::{
    OnceLock,
    atomic::{AtomicI32, Ordering},
};
static PARENT: OnceLock<Option<AtomicI32>> = OnceLock::new();
fn channel() -> Option<AtomicI32> {
    let parent: i32 = variable("TSONIC_PARENT_PID")?.parse().ok()?;
    let fd: i32 = variable("TSONIC_PARENT_FD")?.parse().ok()?;
    if parent <= 0 || fd < 3 || parent != crate::process::parentNumber() {
        return None;
    }
    #[cfg(target_os = "linux")]
    let (level, key, mut peer) = (
        libc::SOL_SOCKET,
        libc::SO_PEERCRED,
        libc::ucred {
            pid: 0,
            uid: 0,
            gid: 0,
        },
    );
    #[cfg(target_os = "macos")]
    let (level, key, mut peer) = (libc::SOL_LOCAL, libc::LOCAL_PEERPID, 0i32);
    let mut len = size_of_val(&peer) as libc::socklen_t;
    // This number comes from the environment, so it is not a BorrowedFd yet.
    if unsafe {
        libc::getsockopt(
            fd,
            level,
            key,
            std::ptr::from_mut(&mut peer).cast(),
            &mut len,
        )
    } != 0
        || len as usize != size_of_val(&peer)
    {
        return None;
    }
    #[cfg(target_os = "linux")]
    let peer = peer.pid;
    if peer != parent {
        return None;
    }
    // SAFETY: the verified channel descriptor is marked close-on-exec.
    if unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) } < 0 {
        return None;
    }
    for k in ["TSONIC_PARENT_PID", "TSONIC_PARENT_FD"] {
        crate::system_environment::change(k, None)
    }
    Some(AtomicI32::new(fd))
}
pub fn workerIdentity() -> i32 {
    if PARENT.get_or_init(channel).is_some() {
        crate::process::processNumber()
    } else {
        0
    }
}
pub fn takeWorkerChannel() -> i32 {
    let fd = PARENT
        .get_or_init(channel)
        .as_ref()
        .map_or(-1, |fd| fd.swap(-1, Ordering::AcqRel));
    if fd >= 0 {
        CLAIM.store(fd, Ordering::Release)
    }
    fd
}
static CLAIM: AtomicI32 = AtomicI32::new(-1);
#[cfg(feature = "worker_threads")]
pub(crate) fn claim(fd: i32) -> io::Result<std::os::fd::OwnedFd> {
    use std::os::fd::FromRawFd;
    if fd < 3
        || CLAIM
            .compare_exchange(fd, -1, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
    {
        return Err(io::Error::other(
            "ERR_INVALID_ARG_VALUE: Unknown worker channel",
        ));
    }
    // Only the descriptor verified by channel() and taken once can be claimed.
    Ok(unsafe { std::os::fd::OwnedFd::from_raw_fd(fd) })
}
