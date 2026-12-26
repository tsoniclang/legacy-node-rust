#[path = "frames.rs"]
mod frames;
use crate::{
    child_process_system::{self as child, NativeChild, NativePlan},
    stream_native::NativeStream,
};
use frames::{Endpoint, Frame, Incoming, closed};
use std::{
    cell::RefCell,
    io::{Error, Result},
    os::{
        fd::{AsFd, AsRawFd},
        unix::net::UnixStream,
    },
    rc::Rc,
};
use tsonic_runtime::{Failure, wait};

#[derive(Clone)]
pub struct MessagePortHandle {
    wire: Rc<RefCell<Endpoint>>,
    attached: Rc<RefCell<Option<MessagePortHandle>>>,
}
impl PartialEq for MessagePortHandle {
    fn eq(&self, b: &Self) -> bool {
        Rc::ptr_eq(&self.wire, &b.wire)
    }
}
impl MessagePortHandle {
    fn new(fd: UnixStream, key: i64) -> Self {
        Self {
            wire: Rc::new(RefCell::new(Endpoint::new(fd, key))),
            attached: Default::default(),
        }
    }
}
#[derive(Clone)]
pub struct BroadcastChannelHandle {
    reader: MessagePortHandle,
    writer: MessagePortHandle,
    name: Rc<str>,
}
impl PartialEq for BroadcastChannelHandle {
    fn eq(&self, b: &Self) -> bool {
        self.reader == b.reader
    }
}
#[derive(Default)]
struct Service {
    parent: Option<MessagePortHandle>,
    payload: Incoming,
    rooms: Vec<BroadcastChannelHandle>,
}
thread_local! {static SERVICE:RefCell<Service>=Default::default();}
pub fn parentHandle(fd: i32, key: i64) -> Result<Option<MessagePortHandle>> {
    if fd >= 0 {
        let socket = UnixStream::from(crate::system_context::claim(fd)?);
        let payload = Incoming::initial(&socket)?;
        SERVICE.with_borrow_mut(|s| {
            s.payload = payload;
            s.parent = Some(MessagePortHandle::new(socket, key))
        })
    }
    Ok(SERVICE.with_borrow(|s| s.parent.clone()))
}
pub fn dataKind() -> i32 {
    SERVICE.with_borrow(|s| s.payload.tag().into())
}
pub fn dataBytes() -> Vec<u8> {
    SERVICE.with_borrow(|s| s.payload.data().to_vec())
}
pub fn dataText() -> Result<String> {
    String::from_utf8(dataBytes()).map_err(Error::other)
}
pub fn pair(left: i64, right: i64) -> Result<MessagePortHandle> {
    let (a, b) = UnixStream::pair().map_err(crate::system_errno::symbolic)?;
    for socket in [&a, &b] {
        socket.set_nonblocking(true)?;
    }
    let first = MessagePortHandle::new(a, left);
    *first.attached.borrow_mut() = Some(MessagePortHandle::new(b, right));
    Ok(first)
}
pub fn partner(first: &MessagePortHandle) -> MessagePortHandle {
    first
        .attached
        .borrow_mut()
        .take()
        .expect("Unpaired endpoint")
}
pub fn inherited(p: &NativePlan, h: &MessagePortHandle) -> Result<()> {
    let fd = h.wire.borrow().socket()?.as_fd().try_clone_to_owned()?;
    child::inherit(p, fd);
    Ok(())
}
pub fn streamFor(h: &NativeChild, i: i32) -> NativeStream {
    child::childPipe(h, i).unwrap_or_else(|| crate::stream_native::pipe(None))
}
/// tsonic:loop
pub fn endWorker(h: &NativeChild) -> Result<()> {
    child::terminate(h)
}
pub fn keyOf(h: &MessagePortHandle) -> i64 {
    h.wire.borrow().key
}
pub fn portIsClosed(h: &MessagePortHandle) -> bool {
    h.wire.borrow().closing
}
pub fn beginReading(h: &MessagePortHandle) -> bool {
    let mut w = h.wire.borrow_mut();
    if w.started || w.closing {
        return false;
    }
    w.started = true;
    true
}
/// tsonic:loop
pub fn finishPort(h: &MessagePortHandle) {
    let mut w = h.wire.borrow_mut();
    if !w.closing {
        w.finish()
    }
}
pub fn receive(h: &MessagePortHandle) -> Result<i32> {
    h.wire.borrow_mut().receive()
}
fn ready(
    h: &MessagePortHandle,
    read: bool,
) -> std::result::Result<impl Future<Output = std::result::Result<(), Failure>> + use<>, Failure> {
    let w = h.wire.borrow();
    let fd =
        w.fd.as_ref()
            .ok_or_else(|| Failure::new(closed().to_string().as_str().into(), "port"))?
            .as_raw_fd();
    let next = if read {
        wait::readable(fd)?
    } else {
        wait::writable(fd)?
    };
    let owner = h.clone();
    Ok(async move {
        let _keep = owner;
        next.await
    })
}
/// tsonic:loop
pub fn readReady(
    h: &MessagePortHandle,
) -> std::result::Result<impl Future<Output = std::result::Result<(), Failure>> + use<>, Failure> {
    ready(h, true)
}
/// tsonic:loop
pub fn writeReady(
    h: &MessagePortHandle,
) -> std::result::Result<impl Future<Output = std::result::Result<(), Failure>> + use<>, Failure> {
    ready(h, false)
}
pub fn nextFrame(h: &MessagePortHandle) {
    h.wire.borrow_mut().input = Default::default();
    *h.attached.borrow_mut() = None
}
pub fn byteMessage(h: &MessagePortHandle) -> bool {
    h.wire.borrow().input.tag() == 2
}
pub fn readBytes(h: &MessagePortHandle) -> Vec<u8> {
    h.wire.borrow_mut().input.delivered_data().to_vec()
}
pub fn readText(h: &MessagePortHandle) -> Result<String> {
    String::from_utf8(readBytes(h)).map_err(Error::other)
}
pub fn readPort(h: &MessagePortHandle, key: i64) -> Option<MessagePortHandle> {
    if let Some(endpoint) = h.wire.borrow_mut().input.start_state(key) {
        let port = MessagePortHandle {
            wire: Rc::new(RefCell::new(endpoint)),
            attached: Default::default(),
        };
        *h.attached.borrow_mut() = Some(port)
    }
    h.attached.borrow().clone()
}
fn post(
    h: &MessagePortHandle,
    tag: u8,
    data: &[u8],
    port: Option<&MessagePortHandle>,
) -> Result<bool> {
    if portIsClosed(h) {
        return Err(closed());
    }
    let frame = if let Some(peer) = port {
        if peer == h {
            return Err(Error::other(
                "ERR_INVALID_TRANSFER_OBJECT: Cannot transfer the sending port",
            ));
        }
        if portIsClosed(peer) {
            return Err(closed());
        }
        let endpoint = peer.wire.borrow();
        Frame::new(tag, data, Some(&endpoint))?
    } else {
        Frame::new(tag, data, None)?
    };
    let pending = h.wire.borrow_mut().enqueue(frame)?;
    if let Some(peer) = port {
        peer.wire.borrow_mut().retire()
    }
    Ok(pending)
}
/// tsonic:loop
pub fn postText(h: &MessagePortHandle, s: &str, p: &Option<MessagePortHandle>) -> Result<bool> {
    post(h, 1, s.as_bytes(), p.as_ref())
}
/// tsonic:loop
pub fn postBytes(h: &MessagePortHandle, b: &[u8], p: &Option<MessagePortHandle>) -> Result<bool> {
    post(h, 2, b, p.as_ref())
}
pub fn postEmpty(h: &MessagePortHandle) -> Result<bool> {
    post(h, 0, &[], None)
}
pub fn resumeWriting(h: &MessagePortHandle) -> Result<bool> {
    h.wire.borrow_mut().resume()
}
pub fn flush(h: &MessagePortHandle) -> Result<bool> {
    h.wire.borrow_mut().flush()
}
pub fn joinRoom(name: &str, left: i64, right: i64) -> Result<BroadcastChannelHandle> {
    let reader = pair(left, right)?;
    let room = BroadcastChannelHandle {
        writer: partner(&reader),
        reader,
        name: name.into(),
    };
    SERVICE.with_borrow_mut(|s| s.rooms.push(room.clone()));
    Ok(room)
}
pub fn channelName(h: &BroadcastChannelHandle) -> String {
    h.name.to_string()
}
pub fn roomReader(h: &BroadcastChannelHandle) -> MessagePortHandle {
    h.reader.clone()
}
pub fn roomCount() -> u32 {
    SERVICE.with_borrow(|s| s.rooms.len() as u32)
}
pub fn roomTarget(h: &BroadcastChannelHandle, index: u32) -> Option<MessagePortHandle> {
    SERVICE.with_borrow(|s| {
        let peer = s.rooms.get(index as usize)?;
        (peer != h && peer.name == h.name && peer.reader.wire.borrow().started)
            .then(|| peer.writer.clone())
    })
}
/// tsonic:loop
pub fn leaveRoom(h: &BroadcastChannelHandle) {
    SERVICE.with_borrow_mut(|s| s.rooms.retain(|r| r != h));
    finishPort(&h.writer)
}

#[test]
fn descriptor_order_unpolled_port_wait() {
    wait::finish(async {
        let port = pair(1, 2).unwrap();
        let pending = readReady(&port)?;
        drop(port);
        drop(pending);
        Ok(())
    })
    .unwrap();
}
