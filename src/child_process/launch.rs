use super::{NativePlan, Plan, Process};
use std::{
    fs::File,
    io::{self, Error, Result},
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::process::CommandExt,
    },
    process::{Child, Command, Stdio},
};

fn stdio(mode: &str) -> Stdio {
    match mode {
        "inherit" => Stdio::inherit(),
        "ignore" => Stdio::null(),
        _ => Stdio::piped(),
    }
}
fn spawn(p: &Plan, file: &std::path::Path) -> Result<Child> {
    let mut cmd = Command::new(file);
    cmd.arg0(&p.file).args(&p.args).env_clear();
    if let Some(env) = &p.env {
        cmd.envs(env.iter().map(|(k, v)| (k, v)));
    } else {
        cmd.envs(crate::system_environment::snapshot());
    }
    if let Some(cwd) = &p.cwd {
        cmd.current_dir(cwd);
    }
    cmd.stdin(stdio(&p.modes[0]))
        .stdout(stdio(&p.modes[1]))
        .stderr(stdio(&p.modes[2]));
    let detached = p.detached;
    let channel = p.channel.as_ref().map(AsRawFd::as_raw_fd);
    if let Some(fd) = channel {
        cmd.env("TSONIC_PARENT_PID", std::process::id().to_string())
            .env("TSONIC_PARENT_FD", fd.to_string());
    }
    // Only async-signal-safe syscalls after fork. The plan owns the inherited
    // descriptor until spawn returns. Change CLOEXEC only in the child.
    unsafe {
        cmd.pre_exec(move || {
            if detached && libc::setsid() < 0 {
                return Err(Error::last_os_error());
            }
            if let Some(fd) = channel
                && libc::fcntl(fd, libc::F_SETFD, 0) < 0
            {
                return Err(Error::last_os_error());
            }
            let mut empty = std::mem::zeroed();
            libc::sigemptyset(&mut empty);
            if libc::sigprocmask(libc::SIG_SETMASK, &empty, std::ptr::null_mut()) < 0 {
                return Err(Error::last_os_error());
            }
            Ok(())
        });
    }
    cmd.spawn()
}
fn search(p: &Plan, path: &str) -> Result<Child> {
    if p.file.contains('/') {
        return spawn(p, p.file.as_ref());
    }
    // PATH search ignores non-directory entries, but a non-directory
    // working directory prevents every candidate from starting.
    if let Some(cwd) = &p.cwd
        && !std::fs::metadata(cwd)?.is_dir()
    {
        return Err(Error::from_raw_os_error(libc::ENOTDIR));
    }
    let mut denied = None;
    for dir in std::env::split_paths(path) {
        let file = if dir.as_os_str().is_empty() {
            std::path::Path::new(".").join(&p.file)
        } else {
            dir.join(&p.file)
        };
        match spawn(p, &file) {
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
                ) =>
            {
                continue;
            }
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => denied = Some(e),
            result => return result,
        }
    }
    Err(denied.unwrap_or_else(|| Error::from_raw_os_error(libc::ENOENT)))
}
fn name(e: Error) -> String {
    e.raw_os_error()
        .map(|code| crate::system_errno::name(code).into())
        .unwrap_or_else(|| e.to_string())
}
#[cfg(target_os = "linux")]
fn monitor(pid: i32) -> Result<OwnedFd> {
    // The unreaped child owns pid. A successful pidfd_open returns a new fd.
    let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) } as i32;
    if fd < 0 {
        return Err(Error::last_os_error());
    }
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}
#[cfg(target_os = "macos")]
fn monitor(pid: i32) -> Result<OwnedFd> {
    // One kqueue for the unreaped child, one registration, no event output.
    unsafe {
        let fd = libc::kqueue();
        if fd < 0 {
            return Err(Error::last_os_error());
        }
        let owner = OwnedFd::from_raw_fd(fd);
        let event = libc::kevent {
            ident: pid as usize,
            filter: libc::EVFILT_PROC,
            flags: libc::EV_ADD | libc::EV_ONESHOT,
            fflags: libc::NOTE_EXIT,
            data: 0,
            udata: std::ptr::null_mut(),
        };
        if libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) < 0
            || libc::kevent(fd, &event, 1, std::ptr::null_mut(), 0, std::ptr::null()) < 0
        {
            return Err(Error::last_os_error());
        }
        Ok(owner)
    }
}
fn pipe(fd: impl Into<OwnedFd>) -> Result<File> {
    let f = File::from(fd.into());
    // Only the parent's pipe end is changed. File owns it on every path.
    unsafe {
        let fd = f.as_raw_fd();
        let flags = libc::fcntl(fd, libc::F_GETFL);
        if flags < 0 || libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) < 0 {
            return Err(Error::last_os_error());
        }
    }
    Ok(f)
}
pub(super) fn launch(p: &NativePlan, path: &str, proc: &mut Process) -> Result<()> {
    let mut child = match search(&p.0.borrow(), path) {
        Ok(child) => child,
        Err(e) => {
            proc.error = Some(name(e));
            return Ok(());
        }
    };
    let pid = child.id() as i32;
    proc.pid = Some(pid);
    let pipes = [
        child.stdin.take().map(pipe),
        child.stdout.take().map(pipe),
        child.stderr.take().map(pipe),
    ];
    proc.child = Some(child);
    for (dst, result) in proc.pipes.iter_mut().zip(pipes) {
        *dst = result.transpose()?
    }
    match monitor(pid) {
        Ok(fd) => proc.monitor = Some(fd),
        Err(e) if e.raw_os_error() == Some(libc::ESRCH) => proc.wait()?,
        Err(e) => return Err(e),
    }
    Ok(())
}
