use super::{NativePlan, Plan, Process};
use std::{
    fs::File,
    io::{self, Error, Result},
    os::{
        fd::{AsRawFd, OwnedFd},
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
    {
        let setup = move || {
            if detached {
                rustix::process::setsid()?;
            }
            if let Some(fd) = channel
                && unsafe { libc::fcntl(fd, libc::F_SETFD, 0) } < 0
            {
                return Err(Error::last_os_error());
            }
            let mut mask = std::mem::MaybeUninit::uninit();
            if unsafe { libc::sigemptyset(mask.as_mut_ptr()) } != 0 {
                return Err(Error::last_os_error());
            }
            if unsafe { libc::sigprocmask(libc::SIG_SETMASK, mask.as_ptr(), std::ptr::null_mut()) }
                < 0
            {
                return Err(Error::last_os_error());
            }
            Ok(())
        };
        unsafe { cmd.pre_exec(setup) };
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
    use rustix::process::{Pid, PidfdFlags, pidfd_open};
    Ok(pidfd_open(
        Pid::from_raw(pid).ok_or(io::ErrorKind::InvalidInput)?,
        PidfdFlags::empty(),
    )?)
}
#[cfg(target_os = "macos")]
fn monitor(pid: i32) -> Result<OwnedFd> {
    // One kqueue for the unreaped child, one registration, no event output.
    {
        let owner = rustix::event::kqueue::kqueue()?;
        let fd = owner.as_raw_fd();
        let event = libc::kevent {
            ident: pid as usize,
            filter: libc::EVFILT_PROC,
            flags: libc::EV_ADD | libc::EV_ONESHOT,
            fflags: libc::NOTE_EXIT,
            data: 0,
            udata: std::ptr::null_mut(),
        };
        rustix::io::fcntl_setfd(&owner, rustix::io::FdFlags::CLOEXEC)?;
        if unsafe { libc::kevent(fd, &event, 1, std::ptr::null_mut(), 0, std::ptr::null()) } < 0 {
            return Err(Error::last_os_error());
        }
        Ok(owner)
    }
}
fn pipe(fd: impl Into<OwnedFd>) -> Result<File> {
    let f = File::from(fd.into());
    use rustix::fs::{OFlags, fcntl_getfl, fcntl_setfl};
    fcntl_setfl(&f, fcntl_getfl(&f)? | OFlags::NONBLOCK)?;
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
