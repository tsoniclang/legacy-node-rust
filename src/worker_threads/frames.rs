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
    rights: Vec<OwnedFd>,
}
const LIMIT: usize = 253;
const CONTROL: usize = LIMIT + cfg!(target_os = "macos") as usize;
const INPUT: u32 = u32::MAX;

fn count(n: usize) -> Result<u32> {
    u32::try_from(n)
        .map_err(|_| Error::other("ERR_OUT_OF_RANGE: A worker message exceeds the byte list range"))
}

impl Frame {
    pub fn new(tag: u8, data: &[u8], port: Option<&Endpoint>) -> Result<Self> {
        let mut frame = Self {
            bytes: vec![tag],
            sent: 0,
            rights: Vec::new(),
        };
        frame.bytes.extend(count(data.len())?.to_le_bytes());
        if let Some(port) = port {
            frame.take_state(port)?;
        }
        frame.bytes.try_reserve(data.len()).map_err(Error::other)?;
        frame.bytes.extend_from_slice(data);
        Ok(frame)
    }
    // Snapshot before enqueue. The source remains intact if a duplicate,
    // allocation or the initial send fails.
    fn take_state(&mut self, port: &Endpoint) -> Result<()> {
        let input = &port.input;
        let (prefix, attached) = if input.delivered {
            (&[][..], &[][..])
        } else {
            (input.bytes.as_slice(), input.rights.as_slice())
        };
        let mut n = attached.len();
        let mut length = 0usize;
        for frame in &port.queue {
            length += frame.bytes.len() - frame.sent;
            n += frame.rights.len();
        }
        if n >= LIMIT {
            return Err(Error::other(
                "ERR_INVALID_TRANSFER_OBJECT: More than 253 descriptors",
            ));
        }
        let incoming = count(prefix.len())?;
        let outgoing = count(length)?;
        self.bytes
            .try_reserve(12 + prefix.len() + length + n * 4)
            .map_err(Error::other)?;
        self.rights
            .push(port.socket()?.as_fd().try_clone_to_owned()?);
        self.bytes.extend(incoming.to_le_bytes());
        self.bytes.extend_from_slice(prefix);
        self.bytes.extend(outgoing.to_le_bytes());
        for frame in &port.queue {
            self.bytes.extend_from_slice(&frame.bytes[frame.sent..]);
        }
        self.bytes.extend((n as u32).to_le_bytes());
        self.record(INPUT, attached)?;
        let mut offset = 0;
        for frame in &port.queue {
            self.record(offset, &frame.rights)?;
            offset += (frame.bytes.len() - frame.sent) as u32;
        }
        Ok(())
    }
    fn record(&mut self, offset: u32, rights: &[OwnedFd]) -> Result<()> {
        for fd in rights {
            self.rights.push(fd.try_clone()?);
            self.bytes.extend(offset.to_le_bytes());
        }
        Ok(())
    }
    fn send(&mut self, fd: &UnixStream) -> rustix::io::Result<usize> {
        #[cfg(target_os = "macos")]
        if !self.rights.is_empty() {
            return self.send_with_receipt(fd);
        }
        self.send_group(fd, self.rights.iter().map(AsFd::as_fd).collect())
    }

    #[cfg(target_os = "macos")]
    fn send_with_receipt(&mut self, fd: &UnixStream) -> rustix::io::Result<usize> {
        use std::{cell::Cell, rc::Rc};
        let (reader, writer) =
            std::io::pipe().map_err(|e| Errno::from_io_error(&e).unwrap_or(Errno::IO))?;
        let retained = Rc::new(Cell::new(Vec::<OwnedFd>::new()));
        let hold = retained.clone();
        // Register before sendmsg so a registration failure cannot commit the
        // transfer. The program thread cannot run this callback inside sendmsg.
        let watch = tsonic_runtime::wait::watch(reader.as_raw_fd(), false, move || {
            // Keep the borrowed descriptor live until the poller removes this handler.
            let _reader = &reader;
            drop(hold.take());
            Ok(false)
        })
        .map_err(|_| Errno::IO)?;
        let mut descriptors: Vec<_> = self.rights.iter().map(AsFd::as_fd).collect();
        descriptors.push(writer.as_fd());
        let sent = self.send_group(fd, descriptors);
        if matches!(sent, Ok(n) if n > 0) {
            retained.set(std::mem::take(&mut self.rights));
        } else {
            watch.cancel();
        }
        sent
    }

    fn send_group(
        &self,
        fd: &UnixStream,
        descriptors: Vec<std::os::fd::BorrowedFd<'_>>,
    ) -> rustix::io::Result<usize> {
        let mut buf = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(CONTROL))];
        let mut control = SendAncillaryBuffer::new(&mut buf);
        if !descriptors.is_empty() && !control.push(SendAncillaryMessage::ScmRights(&descriptors)) {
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
    bytes: Vec<u8>,
    payload: usize,
    delivered: bool,
    rights: Vec<OwnedFd>,
}
fn invalid_prefix() -> Error {
    Error::other("ERR_INVALID_TRANSFER_OBJECT: Invalid worker input prefix")
}
fn read(fd: &UnixStream, buf: &mut [u8], rights: &mut Vec<OwnedFd>) -> Result<Option<usize>> {
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(CONTROL))];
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
    let before = rights.len();
    for entry in control.drain() {
        if let RecvAncillaryMessage::ScmRights(fds) = entry {
            for item in fds {
                if rights.len() >= CONTROL {
                    return Err(Error::other("ERR_INVALID_TRANSFER_OBJECT: Extra port"));
                }
                #[cfg(target_os = "macos")]
                rustix::io::fcntl_setfd(&item, rustix::io::FdFlags::CLOEXEC).map_err(host)?;
                rights.push(item);
            }
        }
    }
    if rights.len() != before {
        if before != 0 {
            return Err(invalid_prefix());
        }
        #[cfg(target_os = "macos")]
        {
            // The last right is the receipt writer, never a payload port.
            drop(rights.pop());
            if rights.is_empty() {
                return Err(invalid_prefix());
            }
        }
    }
    Ok(Some(msg.bytes))
}
impl Incoming {
    pub fn tag(&self) -> u8 {
        self.bytes.first().copied().unwrap_or(0)
    }
    pub fn delivered_data(&mut self) -> &[u8] {
        self.delivered = true;
        self.data()
    }
    pub fn data(&self) -> &[u8] {
        &self.bytes[self.payload..]
    }
    fn state_size(&mut self, fd: &UnixStream) -> Result<Option<usize>> {
        if self.fill(fd, 9)? == 0 {
            return Ok(None);
        }
        let out = 9 + self.length(5);
        if self.fill(fd, out + 4)? == 0 {
            return Ok(None);
        }
        let size = self.length(out);
        let table = out + 4 + size;
        if self.fill(fd, table + 4)? == 0 {
            return Ok(None);
        }
        let entries = self.length(table);
        if entries + 1 != self.rights.len() {
            return Err(invalid_prefix());
        }
        let end = table + 4 + 4 * entries;
        if self.fill(fd, end)? == 0 {
            return Ok(None);
        }
        let mut last = None;
        for i in (table + 4..end).step_by(4) {
            let offset = self.length(i);
            if offset == INPUT as usize && last.is_none() && out > 9 {
                continue;
            }
            if offset >= size || last.is_some_and(|n| offset < n) {
                return Err(invalid_prefix());
            }
            last = Some(offset);
        }
        Ok(Some(end))
    }
    pub fn start_state(&mut self, key: i64) -> Option<Endpoint> {
        self.delivered = true;
        if self.rights.is_empty() {
            return None;
        }
        let out = 9 + self.length(5);
        let table = out + 4 + self.length(out);
        let mut rights = std::mem::take(&mut self.rights).into_iter();
        let mut port = Endpoint::new(rights.next()?.into(), key);
        port.input.bytes.extend_from_slice(&self.bytes[9..out]);
        let mut start = out + 4;
        let mut group = Vec::new();
        for (i, fd) in rights.enumerate() {
            let offset = self.length(table + 4 + 4 * i);
            if offset == INPUT as usize {
                port.input.rights.push(fd);
                continue;
            }
            let next = out + 4 + offset;
            if next > start {
                port.queue.push_back(Frame {
                    bytes: self.bytes[start..next].to_vec(),
                    sent: 0,
                    rights: group,
                });
                group = Vec::new();
                start = next;
            }
            group.push(fd);
        }
        if start < table {
            port.queue.push_back(Frame {
                bytes: self.bytes[start..table].to_vec(),
                sent: 0,
                rights: group,
            });
        }
        port.resume = !port.queue.is_empty();
        Some(port)
    }
    // Never consume bytes or rights belonging to the following frame.
    fn fill(&mut self, fd: &UnixStream, end: usize) -> Result<i32> {
        while self.bytes.len() < end {
            let start = self.bytes.len();
            let n = (end - start).min(65536);
            self.bytes.try_reserve(n).map_err(Error::other)?;
            self.bytes.resize(start + n, 0);
            let previous = self.rights.len();
            let result = read(fd, &mut self.bytes[start..], &mut self.rights);
            if start != 0 && self.rights.len() != previous {
                return Err(invalid_prefix());
            }
            self.bytes
                .truncate(start + result.as_ref().ok().copied().flatten().unwrap_or(0));
            match result? {
                None => return Ok(0),
                Some(0) if start == 0 => return Ok(-1),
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
    fn length(&self, offset: usize) -> usize {
        u32::from_le_bytes(self.bytes[offset..offset + 4].try_into().unwrap()) as usize
    }
    pub fn receive(&mut self, fd: &UnixStream) -> Result<i32> {
        let status = self.fill(fd, 5)?;
        if status != 1 {
            return Ok(status);
        }
        if self.tag() > 2 {
            return Err(Error::other(
                "ERR_INVALID_ARG_VALUE: Unknown worker message",
            ));
        }
        self.payload = if self.rights.is_empty() {
            5
        } else {
            let Some(size) = self.state_size(fd)? else {
                return Ok(0);
            };
            size
        };
        let end = self.payload + self.length(1);
        if self.bytes.len() > end {
            return Err(invalid_prefix());
        }
        self.fill(fd, end)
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
    resume: bool,
    pub input: Incoming,
    queue: VecDeque<Frame>,
}
impl Drop for Endpoint {
    fn drop(&mut self) {
        self.interrupt();
    }
}
impl Endpoint {
    fn interrupt(&self) {
        if let Some(fd) = &self.fd {
            let _ = tsonic_runtime::wait::interrupt(fd.as_raw_fd());
        }
    }
    pub fn new(fd: UnixStream, key: i64) -> Self {
        Self {
            fd: Some(fd),
            key,
            started: false,
            closing: false,
            ended: false,
            resume: false,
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
        let result = self.input.receive(self.fd.as_ref().ok_or_else(closed)?);
        if result.is_err() {
            self.input = Incoming::default();
        }
        result
    }
    pub fn retire(&mut self) {
        self.queue.clear();
        self.finish();
    }
    pub fn finish(&mut self) {
        if !self.input.delivered {
            self.input = Incoming::default();
        }
        self.closing = true;
        self.interrupt();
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
    pub fn resume(&mut self) -> Result<bool> {
        if !std::mem::take(&mut self.resume) || self.closing {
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
                    frame.rights.clear();
                    if frame.sent == frame.bytes.len() {
                        self.queue.pop_front();
                    }
                }
            }
        }
        if self.closing {
            // Draining the queue may have registered a new write wait after finish.
            self.interrupt();
            self.fd = None
        }
        Ok(true)
    }
}
