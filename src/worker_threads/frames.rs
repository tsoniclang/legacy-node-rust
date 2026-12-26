use rustix::{io::Errno, net::*};
use std::{
    collections::VecDeque,
    io::{Error, IoSlice, IoSliceMut, Result},
    mem::MaybeUninit,
    os::{
        fd::{AsFd, AsRawFd, OwnedFd},
        unix::net::UnixStream,
    },
};
fn host(e: Errno) -> Error {
    crate::system_errno::symbolic(e.into())
}
pub(super) fn closed() -> Error {
    Error::other("ERR_CLOSED_MESSAGE_PORT: Message port is closed")
}
pub(super) struct Frame {
    bytes: Vec<u8>,
    sent: usize,
    attachment: Option<OwnedFd>,
}
impl Frame {
    pub fn new(tag: u8, data: &[u8], attachment: Option<OwnedFd>) -> Result<Self> {
        let len = u32::try_from(data.len()).map_err(|_| {
            Error::other("ERR_OUT_OF_RANGE: A worker message exceeds the byte list range")
        })?;
        let mut bytes = Vec::with_capacity(data.len() + 5);
        bytes.push(tag);
        bytes.extend(len.to_le_bytes());
        bytes.extend_from_slice(data);
        Ok(Self {
            bytes,
            sent: 0,
            attachment,
        })
    }
    fn send(&mut self, fd: &UnixStream) -> rustix::io::Result<usize> {
        let mut buf = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
        let descriptors = self.attachment.as_ref().map(|a| [a.as_fd()]);
        let mut control = SendAncillaryBuffer::new(&mut buf);
        if let Some(a) = &descriptors
            && !control.push(SendAncillaryMessage::ScmRights(a))
        {
            return Err(Errno::INVAL);
        }
        #[cfg(target_os = "linux")]
        let flags = SendFlags::NOSIGNAL;
        #[cfg(target_os = "macos")]
        let flags = SendFlags::empty();
        sendmsg(
            fd,
            &[IoSlice::new(&self.bytes[self.sent..])],
            &mut control,
            flags,
        )
    }
}
#[derive(Default)]
pub(super) struct Incoming {
    header: [u8; 5],
    filled: usize,
    pub data: Vec<u8>,
    pub attachment: Option<OwnedFd>,
}
fn read(
    fd: &UnixStream,
    buf: &mut [u8],
    attachment: &mut Option<OwnedFd>,
) -> Result<Option<usize>> {
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
    let mut control = RecvAncillaryBuffer::new(&mut space);
    #[cfg(target_os = "linux")]
    let flags = RecvFlags::CMSG_CLOEXEC;
    #[cfg(target_os = "macos")]
    let flags = RecvFlags::empty();
    let msg = loop {
        match recvmsg(fd, &mut [IoSliceMut::new(buf)], &mut control, flags) {
            Err(Errno::INTR) => continue,
            Err(Errno::AGAIN) => return Ok(None),
            Err(Errno::CONNRESET) => return Ok(Some(0)),
            r => break r.map_err(host)?,
        }
    };
    if msg.flags.contains(ReturnFlags::CTRUNC) {
        return Err(Error::other(
            "ERR_INVALID_TRANSFER_OBJECT: Truncated control data",
        ));
    }
    for entry in control.drain() {
        if let RecvAncillaryMessage::ScmRights(fds) = entry {
            for item in fds {
                if attachment.is_some() {
                    return Err(Error::other("ERR_INVALID_TRANSFER_OBJECT: Extra port"));
                }
                #[cfg(target_os = "macos")]
                rustix::io::fcntl_setfd(&item, rustix::io::FdFlags::CLOEXEC).map_err(host)?;
                *attachment = Some(item);
            }
        }
    }
    Ok(Some(msg.bytes))
}
impl Incoming {
    pub fn tag(&self) -> u8 {
        self.header[0]
    }
    pub fn receive(&mut self, fd: &UnixStream) -> Result<i32> {
        while self.filled < 5 {
            match read(fd, &mut self.header[self.filled..], &mut self.attachment)? {
                None => return Ok(0),
                Some(0) if self.filled == 0 => return Ok(-1),
                Some(0) => {
                    return Err(Error::other(
                        "ERR_MESSAGE_PORT_CLOSED: Incomplete worker header",
                    ));
                }
                Some(n) => self.filled += n,
            }
        }
        if self.tag() > 2 {
            return Err(Error::other(
                "ERR_INVALID_ARG_VALUE: Unknown worker message",
            ));
        }
        let len = u32::from_le_bytes(self.header[1..].try_into().unwrap()) as usize;
        while self.data.len() < len {
            let start = self.data.len();
            self.data.resize(len.min(start + 65536), 0);
            let result = read(fd, &mut self.data[start..], &mut self.attachment);
            self.data
                .truncate(start + result.as_ref().ok().copied().flatten().unwrap_or(0));
            match result? {
                None => return Ok(0),
                Some(0) => {
                    return Err(Error::other(
                        "ERR_MESSAGE_PORT_CLOSED: Incomplete worker message",
                    ));
                }
                Some(_) => (),
            }
        }
        Ok(1)
    }
    pub fn initial(fd: &UnixStream) -> Result<Self> {
        let mut frame = Self::default();
        loop {
            match frame.receive(fd)? {
                1 => return Ok(frame),
                0 => {
                    let mut p = [rustix::event::PollFd::new(fd, rustix::event::PollFlags::IN)];
                    match rustix::event::poll(&mut p, None) {
                        Ok(_) | Err(Errno::INTR) => (),
                        Err(e) => return Err(host(e)),
                    }
                }
                _ => {
                    return Err(Error::other(
                        "ERR_WORKER_NOT_RUNNING: Worker data is missing",
                    ));
                }
            }
        }
    }
}
pub(super) struct Endpoint {
    pub fd: Option<UnixStream>,
    pub key: i64,
    pub started: bool,
    pub closing: bool,
    ended: bool,
    pub input: Incoming,
    queue: VecDeque<Frame>,
}
impl Endpoint {
    pub fn new(fd: UnixStream, key: i64) -> Self {
        Self {
            fd: Some(fd),
            key,
            started: false,
            closing: false,
            ended: false,
            input: Incoming::default(),
            queue: VecDeque::new(),
        }
    }
    pub fn socket(&self) -> Result<&UnixStream> {
        self.fd.as_ref().ok_or_else(closed)
    }
    pub fn receive(&mut self) -> Result<i32> {
        if !self.started {
            return Ok(0);
        }
        self.input.receive(self.fd.as_ref().ok_or_else(closed)?)
    }
    pub fn finish(&mut self) {
        self.closing = true;
        if let Some(fd) = &self.fd {
            let _ = tsonic_runtime::wait::interrupt(fd.as_raw_fd());
        }
        if self.queue.is_empty() {
            self.fd = None
        }
    }
    pub fn enqueue(&mut self, frame: Frame) -> Result<bool> {
        if self.closing || self.fd.is_none() {
            return Err(closed());
        }
        if self.ended {
            return Ok(false);
        }
        self.queue.push_back(frame);
        if self.queue.len() > 1 {
            return Ok(false);
        }
        self.flush().map(|done| !done)
    }
    pub fn flush(&mut self) -> Result<bool> {
        let Some(fd) = &self.fd else { return Ok(true) };
        while let Some(frame) = self.queue.front_mut() {
            match frame.send(fd) {
                Err(Errno::INTR) => continue,
                Err(Errno::AGAIN) => return Ok(false),
                Err(Errno::PIPE | Errno::CONNRESET) | Ok(0) => {
                    self.ended = true;
                    self.queue.clear();
                    break;
                }
                Err(e) => {
                    self.queue.clear();
                    return Err(host(e));
                }
                Ok(n) => {
                    frame.sent += n;
                    frame.attachment = None;
                    if frame.sent == frame.bytes.len() {
                        self.queue.pop_front();
                    }
                }
            }
        }
        if self.closing {
            self.fd = None
        }
        Ok(true)
    }
}
