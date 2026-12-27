#[path = "launch.rs"]
mod launch;
#[path = "pump.rs"]
mod pump;
use crate::stream_native::{self, NativeStream};
use std::{
    cell::RefCell,
    fs::File,
    io::{Error, Result},
    os::{
        fd::{AsRawFd, OwnedFd},
        unix::process::ExitStatusExt,
    },
    process::Child,
    rc::Rc,
};
use tsonic_runtime::{Failure, Text, wait};
#[derive(Clone)]
pub struct NativePlan(Rc<RefCell<Plan>>);
impl PartialEq for NativePlan {
    fn eq(&self, b: &Self) -> bool {
        Rc::ptr_eq(&self.0, &b.0)
    }
}
struct Plan {
    file: String,
    args: Vec<String>,
    cwd: Option<String>,
    env: Option<Vec<(String, String)>>,
    modes: [String; 3],
    detached: bool,
    channel: Option<OwnedFd>,
}
fn check(s: &str) -> Result<()> {
    if s.contains('\0') {
        Err(Error::other("ERR_INVALID_ARG_VALUE: Null byte"))
    } else {
        Ok(())
    }
}
pub fn prepare(file: &str, args: &[Text], cwd: &Option<Text>) -> Result<NativePlan> {
    if file.is_empty() {
        return Err(Error::other("ERR_INVALID_ARG_VALUE: Empty executable"));
    }
    check(file)?;
    for v in args.iter().chain(cwd) {
        check(v)?
    }
    Ok(NativePlan(Rc::new(RefCell::new(Plan {
        file: file.into(),
        args: args.iter().map(Text::to_string).collect(),
        cwd: cwd.as_ref().map(Text::to_string),
        env: None,
        modes: std::array::from_fn(|_| "pipe".into()),
        detached: false,
        channel: None,
    }))))
}
pub fn configure(p: &NativePlan, i: &str, o: &str, e: &str, detached: bool) {
    let mut plan = p.0.borrow_mut();
    plan.modes = [i.into(), o.into(), e.into()];
    plan.detached = detached
}
pub fn useEnvironment(p: &NativePlan, values: &[Text]) -> Result<()> {
    let mut entries = vec![];
    for v in values {
        check(v)?;
        let (k, v) = v
            .split_once('=')
            .ok_or_else(|| Error::other("ERR_INVALID_ARG_VALUE: Invalid environment"))?;
        entries.push((k.into(), v.into()))
    }
    p.0.borrow_mut().env = Some(entries);
    Ok(())
}
#[cfg(feature = "worker_threads")]
pub(crate) fn inherit(p: &NativePlan, fd: OwnedFd) {
    p.0.borrow_mut().channel = Some(fd)
}
#[derive(Default)]
struct Process {
    child: Option<Child>,
    pid: Option<i32>,
    monitor: Option<OwnedFd>,
    pipes: [Option<File>; 3],
    outputs: [Vec<u8>; 2],
    limit: usize,
    signal: i32,
    error: Option<String>,
    status: Option<i32>,
    killed: bool,
}
// The destination of a transferred pipe starts with no outstanding waits.
fn release<T: AsRawFd>(slot: &mut Option<T>) -> Option<T> {
    let file = slot.take()?;
    let _ = wait::interrupt(file.as_raw_fd());
    Some(file)
}
impl Process {
    fn stop_collection(&mut self) -> Result<()> {
        self.send(self.signal)?;
        // A descendant may keep its copy open. Transferred spawn streams
        // are no longer in this array and remain under the user's control.
        for end in &mut self.pipes {
            release(end);
        }
        Ok(())
    }
    fn wait(&mut self) -> Result<()> {
        if let Some(child) = &mut self.child {
            let s = child.wait()?;
            self.status = s.code().or_else(|| s.signal().map(|v| -v));
            self.child = None;
            release(&mut self.monitor);
        }
        Ok(())
    }
    fn send(&mut self, n: i32) -> Result<bool> {
        if self.child.is_none() {
            return Ok(false);
        }
        let sent = crate::process::signalProcess(self.pid.unwrap(), n)?;
        self.killed |= sent;
        Ok(sent)
    }
}
impl Drop for Process {
    fn drop(&mut self) {
        release(&mut self.monitor);
        for pipe in &mut self.pipes {
            release(pipe);
        }
        if let Some(mut child) = self.child.take() {
            // Reap a detached child without blocking the program loop.
            if !matches!(child.try_wait(), Ok(Some(_))) {
                let _ = std::thread::Builder::new()
                    .name("child-reaper".into())
                    .spawn(move || {
                        let _ = child.wait();
                    });
            }
        }
    }
}
#[derive(Clone)]
pub struct NativeChild(Rc<RefCell<Process>>);
impl PartialEq for NativeChild {
    fn eq(&self, b: &Self) -> bool {
        Rc::ptr_eq(&self.0, &b.0)
    }
}
pub fn startChild(p: &NativePlan, path: &str, limit: u32, signal: i32) -> Result<NativeChild> {
    check(path)?;
    let mut proc = Process::default();
    proc.limit = limit as usize;
    proc.signal = signal;
    let result = launch::launch(p, path, &mut proc);
    p.0.borrow_mut().channel = None;
    if let Err(e) = result {
        let _ = proc.send(9);
        let _ = proc.wait();
        return Err(e);
    }
    Ok(NativeChild(Rc::new(RefCell::new(proc))))
}
pub fn childPipe(h: &NativeChild, index: i32) -> Option<NativeStream> {
    release(h.0.borrow_mut().pipes.get_mut(index as usize)?).map(|f| stream_native::pipe(Some(f)))
}
pub fn endUnread(s: &NativeStream) {
    stream_native::end_unread(s)
}
pub fn processId(h: &NativeChild) -> Option<i32> {
    h.0.borrow().pid
}
pub fn status(h: &NativeChild) -> Option<i32> {
    h.0.borrow().status
}
pub fn problem(h: &NativeChild) -> Option<String> {
    h.0.borrow().error.clone()
}
pub fn killed(h: &NativeChild) -> bool {
    h.0.borrow().killed
}
pub fn sendSignal(h: &NativeChild, n: i32) -> Result<bool> {
    h.0.borrow_mut().send(n)
}
pub fn expired(h: &NativeChild) -> Result<()> {
    h.0.borrow_mut().stop_collection()
}
/// tsonic:loop
pub fn childReady(
    h: &NativeChild,
) -> std::result::Result<impl Future<Output = std::result::Result<(), Failure>> + use<>, Failure> {
    let r =
        h.0.borrow()
            .monitor
            .as_ref()
            .map(|fd| wait::readable(fd.as_raw_fd()))
            .transpose()?;
    let owner = h.clone();
    Ok(async move {
        let _keep = owner;
        if let Some(r) = r {
            r.await?
        }
        Ok(())
    })
}
pub fn waitStatus(h: &NativeChild) -> Result<()> {
    h.0.borrow_mut().wait()
}
pub fn closeInput(h: &NativeChild) {
    release(&mut h.0.borrow_mut().pipes[0]);
}
/// tsonic:loop
pub fn outputReady(
    h: &NativeChild,
    index: i32,
) -> std::result::Result<impl Future<Output = std::result::Result<(), Failure>> + use<>, Failure> {
    let p = h.0.borrow();
    let f = p
        .pipes
        .get(index as usize)
        .and_then(Option::as_ref)
        .ok_or_else(|| Failure::new("Pipe closed".into(), "child"))?;
    let ready = wait::readable(f.as_raw_fd())?;
    let owner = h.clone();
    Ok(async move {
        let _keep = owner;
        ready.await
    })
}
pub fn readOutput(h: &NativeChild, index: i32) -> Result<bool> {
    pump::read(&mut h.0.borrow_mut(), index as usize)
}
pub fn collect(h: &NativeChild, index: i32) -> Vec<u8> {
    std::mem::take(&mut h.0.borrow_mut().outputs[(index - 1) as usize])
}
pub fn collectSync(h: &NativeChild, data: &[u8], timeout: u32) -> Result<()> {
    let mut p = h.0.borrow_mut();
    let result = pump::pump(&mut p, data, timeout);
    if result.is_err() {
        let _ = p.send(9);
        let _ = p.wait();
    }
    result
}
#[cfg(feature = "worker_threads")]
pub(crate) fn terminate(h: &NativeChild) -> Result<()> {
    sendSignal(h, 9)?;
    waitStatus(h)
}

#[test]
fn descriptor_order_reap_and_pipe_eof() {
    wait::finish(async {
        let plan = prepare("/usr/bin/true", &[], &None).unwrap();
        let child = startChild(&plan, "", 64, 9).unwrap();
        let exit = childReady(&child)?;
        let output = outputReady(&child, 1)?;
        waitStatus(&child).unwrap();
        // A concurrent fork can retain the writer until exec. Reaping this
        // child alone does not prove EOF. Leave both original waits unpolled.
        {
            use rustix::event::{PollFd, PollFlags, Timespec, poll};
            let state = child.0.borrow();
            let pipe = state.pipes[1].as_ref().unwrap();
            let mut fds = [PollFd::new(pipe, PollFlags::IN)];
            let timeout = Timespec {
                tv_sec: 5,
                tv_nsec: 0,
            };
            loop {
                match poll(&mut fds, Some(&timeout)) {
                    Err(rustix::io::Errno::INTR) => continue,
                    ready => {
                        assert_eq!(ready.unwrap(), 1);
                        break;
                    }
                }
            }
            assert!(fds[0].revents().contains(PollFlags::HUP));
        }
        assert!(readOutput(&child, 1).unwrap());
        drop(exit);
        drop(output);
        Ok(())
    })
    .unwrap();
}

#[test]
fn descriptor_order_unpolled_child_wait() {
    wait::finish(async {
        let plan = prepare("/usr/bin/true", &[], &None).unwrap();
        let child = startChild(&plan, "", 64, 9).unwrap();
        let output = outputReady(&child, 1)?;
        drop(child);
        drop(output);
        Ok(())
    })
    .unwrap();
}
