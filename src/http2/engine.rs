use crate::http2_frames::{Context, Event, Provider, install, provider};
use std::{
    cell::RefCell,
    ffi::c_void,
    io,
    ptr::{null, null_mut},
    rc::Rc,
};

type Ptr = *mut c_void;
// A session may call back while nghttp2 changes its private state.
#[repr(C)]
struct RawSession {
    _private: std::cell::UnsafeCell<[u8; 0]>,
}
#[repr(C)]
struct RawOptions {
    _private: std::cell::UnsafeCell<[u8; 0]>,
}

#[repr(C)]
struct Field {
    name: *const u8,
    value: *const u8,
    nlen: usize,
    vlen: usize,
    flags: u8,
}
#[repr(C)]
struct Priority {
    parent: i32,
    weight: i32,
    exclusive: u8,
}
type Make = unsafe extern "C" fn(*mut Ptr, Ptr, *const c_void, Ptr) -> i32;
unsafe extern "C" {
    safe fn nghttp2_session_callbacks_new(c: &mut std::mem::MaybeUninit<Ptr>) -> i32;
    fn nghttp2_session_callbacks_del(c: Ptr);
    safe fn nghttp2_option_new(o: &mut std::mem::MaybeUninit<Ptr>) -> i32;
    fn nghttp2_option_del(o: Ptr);
    safe fn nghttp2_option_set_no_auto_window_update(o: &RawOptions, value: i32);
    safe fn nghttp2_option_set_peer_max_concurrent_streams(o: &RawOptions, n: u32);
    fn nghttp2_session_client_new2(s: *mut Ptr, c: Ptr, user: *const c_void, o: Ptr) -> i32;
    fn nghttp2_session_server_new2(s: *mut Ptr, c: Ptr, user: *const c_void, o: Ptr) -> i32;
    fn nghttp2_session_del(s: Ptr);
    fn nghttp2_submit_settings(s: &RawSession, flags: u8, values: *const u32, count: usize) -> i32;
    safe fn nghttp2_session_get_local_settings(s: &RawSession, id: i32) -> u32;
    safe fn nghttp2_session_get_remote_settings(s: &RawSession, id: i32) -> u32;
    fn nghttp2_session_mem_recv2(s: &RawSession, p: *const u8, n: usize) -> isize;
    safe fn nghttp2_session_mem_send2(
        s: &RawSession,
        p: &mut std::mem::MaybeUninit<*const u8>,
    ) -> isize;
    safe fn nghttp2_session_consume_connection(s: &RawSession, n: usize) -> i32;
    safe fn nghttp2_session_consume_stream(s: &RawSession, id: i32, n: usize) -> i32;
    fn nghttp2_submit_headers(
        s: &RawSession,
        flags: u8,
        id: i32,
        priority: *const Priority,
        fields: *const Field,
        count: usize,
        user: Ptr,
    ) -> i32;
    safe fn nghttp2_submit_data2(s: &RawSession, flags: u8, id: i32, source: &Provider) -> i32;
    safe fn nghttp2_submit_rst_stream(s: &RawSession, flags: u8, id: i32, code: u32) -> i32;
    safe fn nghttp2_submit_ping(s: &RawSession, flags: u8, data: &[u8; 8]) -> i32;
    safe fn nghttp2_session_get_last_proc_stream_id(s: &RawSession) -> i32;
    fn nghttp2_submit_goaway(
        s: &RawSession,
        flags: u8,
        id: i32,
        code: u32,
        data: *const u8,
        n: usize,
    ) -> i32;
}
struct Callbacks(std::ptr::NonNull<c_void>);
struct Options(std::ptr::NonNull<c_void>);
struct Session(std::ptr::NonNull<c_void>);
impl Drop for Callbacks {
    fn drop(&mut self) {
        // The constructor transferred this callback table.
        unsafe { nghttp2_session_callbacks_del(self.0.as_ptr()) }
    }
}
impl Drop for Options {
    fn drop(&mut self) {
        // The session copies options before this owner ends.
        unsafe { nghttp2_option_del(self.0.as_ptr()) }
    }
}
struct Engine {
    raw: Session,
    state: Rc<RefCell<Context>>,
}
impl Drop for Session {
    fn drop(&mut self) {
        // Release the only session reference before its callback state.
        unsafe { nghttp2_session_del(self.0.as_ptr()) }
    }
}
#[derive(Clone)]
pub struct NativeSession(Rc<Engine>);
impl NativeSession {
    fn handle(&self) -> &RawSession {
        // The Rc keeps the initialized session live for this borrow.
        unsafe { self.0.raw.0.cast().as_ref() }
    }
}
impl PartialEq for NativeSession {
    fn eq(&self, b: &Self) -> bool {
        Rc::ptr_eq(&self.0, &b.0)
    }
}
#[derive(Clone)]
pub struct NativeEvent(Rc<RefCell<Event>>);
impl PartialEq for NativeEvent {
    fn eq(&self, b: &Self) -> bool {
        Rc::ptr_eq(&self.0, &b.0)
    }
}
fn error(text: impl std::fmt::Display) -> io::Error {
    io::Error::other(format!("ERR_HTTP2_SESSION_ERROR: {text}"))
}
fn check(status: i32) -> io::Result<()> {
    if status < 0 {
        return Err(error(format!("nghttp2 returned {status}")));
    }
    Ok(())
}
fn checked(p: Ptr) -> io::Result<std::ptr::NonNull<c_void>> {
    std::ptr::NonNull::new(p).ok_or_else(|| error("Missing native handle"))
}
pub fn nativeSession(server: bool, maximum: u32, limit: u32) -> io::Result<NativeSession> {
    let state = Rc::new(RefCell::new(Context::new(limit)));
    let make: Make = if server {
        nghttp2_session_server_new2
    } else {
        nghttp2_session_client_new2
    };
    let mut slot = std::mem::MaybeUninit::<Ptr>::uninit();
    // Each constructor writes its output pointer on success only.
    check(nghttp2_session_callbacks_new(&mut slot))?;
    let callbacks = Callbacks(checked(unsafe { slot.assume_init() })?);
    // This fresh table is used only with the stable context below.
    install(unsafe { callbacks.0.cast().as_ref() });
    check(nghttp2_option_new(&mut slot))?;
    let options = Options(checked(unsafe { slot.assume_init() })?);
    // Both setters borrow the live options without retaining them.
    let config = unsafe { options.0.cast().as_ref() };
    nghttp2_option_set_no_auto_window_update(config, 1);
    nghttp2_option_set_peer_max_concurrent_streams(config, maximum);
    // The session copies both tables and drops before its Rc callback state.
    check(unsafe {
        make(
            slot.as_mut_ptr(),
            callbacks.0.as_ptr(),
            Rc::as_ptr(&state).cast(),
            options.0.as_ptr(),
        )
    })?;
    let raw = Session(checked(unsafe { slot.assume_init() })?);
    Ok(NativeSession(Rc::new(Engine { raw, state })))
}
pub fn nativeSubmit(s: &NativeSession, settings: &[u32]) -> io::Result<()> {
    if settings.len() % 2 != 0 {
        return Err(error("Incomplete settings record"));
    }
    // nghttp2 copies each pair of 32-bit identifier and value.
    check(unsafe { nghttp2_submit_settings(s.handle(), 0, settings.as_ptr(), settings.len() / 2) })
}
pub fn nativeSettings(s: &NativeSession, peer: bool) -> io::Result<Vec<u32>> {
    let get = if peer {
        nghttp2_session_get_remote_settings
    } else {
        nghttp2_session_get_local_settings
    };
    // Standard setting identifiers on a live session.
    Ok((1..=6).map(|id| get(s.handle(), id)).collect())
}
pub fn nativeFeed(s: &NativeSession, mut data: &[u8]) -> io::Result<()> {
    while !data.is_empty() {
        // The input remains borrowed until recv returns. Callbacks copy retained bytes.
        let n = unsafe { nghttp2_session_mem_recv2(s.handle(), data.as_ptr(), data.len()) };
        if n <= 0 || n as usize > data.len() {
            return Err(error(format!("Invalid HTTP/2 input ({n})")));
        }
        data = &data[n as usize..];
    }
    let received = std::mem::take(&mut s.0.state.borrow_mut().received);
    // Return connection credit now. Stream credit follows consumer progress.
    if received != 0 {
        check(nghttp2_session_consume_connection(s.handle(), received))?;
    }
    Ok(())
}
pub fn nativeOutput(s: &NativeSession) -> io::Result<Vec<u8>> {
    let mut out = vec![];
    while out.len() < 65536 {
        let mut addr = std::mem::MaybeUninit::uninit();
        // Copy the borrowed output before any further session call invalidates it.
        let n = nghttp2_session_mem_send2(s.handle(), &mut addr);
        if n == 0 {
            break;
        }
        if n < 0 {
            return Err(error(format!("Invalid HTTP/2 output ({n})")));
        }
        let addr = unsafe { addr.assume_init() };
        if addr.is_null() {
            return Err(error(format!("Invalid HTTP/2 output ({n})")));
        }
        // A positive length covers exactly this borrowed frame.
        out.extend_from_slice(unsafe { std::slice::from_raw_parts(addr, n as usize) });
    }
    Ok(out)
}
pub fn nativeNext(s: &NativeSession) -> io::Result<Option<NativeEvent>> {
    Ok(s.0
        .state
        .borrow_mut()
        .events
        .pop_front()
        .map(|e| NativeEvent(Rc::new(RefCell::new(e)))))
}
pub fn eventKind(e: &NativeEvent) -> u32 {
    e.0.borrow().kind
}
pub fn eventStream(e: &NativeEvent) -> u32 {
    e.0.borrow().stream as u32
}
pub fn eventCode(e: &NativeEvent) -> u32 {
    e.0.borrow().code
}
pub fn eventBytes(e: &NativeEvent) -> Vec<u8> {
    std::mem::take(&mut e.0.borrow_mut().data)
}
pub fn eventFields(e: &NativeEvent) -> Vec<String> {
    std::mem::take(&mut e.0.borrow_mut().fields)
}
pub fn nativeHeaders(
    s: &NativeSession,
    id: i32,
    fields: &[tsonic_runtime::Text],
    ending: bool,
    exclusive: bool,
) -> io::Result<u32> {
    if fields.len() % 2 != 0 {
        return Err(error("Incomplete field record"));
    }
    let headers = fields
        .chunks_exact(2)
        .map(|f| Field {
            name: f[0].as_ptr(),
            value: f[1].as_ptr(),
            nlen: f[0].len(),
            vlen: f[1].len(),
            flags: 0,
        })
        .collect::<Vec<_>>();
    let p = Priority {
        parent: 0,
        weight: 16,
        exclusive: 1,
    };
    // Zero NV flags ask nghttp2 to copy the names and values on submission.
    let rc = unsafe {
        nghttp2_submit_headers(
            s.handle(),
            ending.into(),
            id,
            if exclusive { &p } else { null() },
            headers.as_ptr(),
            headers.len(),
            null_mut(),
        )
    };
    check(rc)?;
    Ok(rc as u32)
}
pub fn nativeData(s: &NativeSession, id: u32, bytes: Vec<u8>, ending: bool) -> io::Result<()> {
    let id = id as i32;
    if s.0.state.borrow().bodies.contains_key(&id) {
        return Err(io::Error::other(
            "ERR_HTTP2_STREAM_ERROR: A write is already pending",
        ));
    }
    // Submission copies the provider. The read callback is invoked during send,
    // after the owned payload has been installed under its stream id.
    check(nghttp2_submit_data2(
        s.handle(),
        ending.into(),
        id,
        &provider(),
    ))?;
    s.0.state.borrow_mut().bodies.insert(id, (bytes, 0));
    Ok(())
}
pub fn nativeConsume(s: &NativeSession, id: u32, n: u32) -> io::Result<()> {
    // Session ownership remains with s for this synchronous operation.
    check(nghttp2_session_consume_stream(
        s.handle(),
        id as i32,
        n as usize,
    ))
}
pub fn nativeReset(s: &NativeSession, id: u32, code: u32) -> io::Result<()> {
    // A live session, scalar arguments and no borrowed payload.
    check(nghttp2_submit_rst_stream(s.handle(), 0, id as i32, code))
}
pub fn nativePing(s: &NativeSession, bytes: &[u8]) -> io::Result<()> {
    let Ok(payload) = bytes.try_into() else {
        return Err(io::Error::other(
            "ERR_HTTP2_PING_LENGTH: A ping payload must be eight bytes",
        ));
    };
    // nghttp2 copies exactly eight bytes.
    check(nghttp2_submit_ping(s.handle(), 0, payload))
}
pub fn nativeGoaway(s: &NativeSession) -> io::Result<()> {
    // Both calls borrow this session without a debug payload.
    let session = s.handle();
    let last = nghttp2_session_get_last_proc_stream_id(session);
    check(unsafe { nghttp2_submit_goaway(session, 0, last, 0, null(), 0) })
}

#[test]
fn session_receives_settings_and_ping() -> io::Result<()> {
    let client = nativeSession(false, 100, 4096)?;
    let server = nativeSession(true, 100, 4096)?;
    nativeSubmit(&client, &[3, 42])?;
    nativeSubmit(&server, &[])?;
    assert!(nativeSubmit(&client, &[3]).is_err());
    assert!(nativePing(&client, b"short").is_err());
    nativePing(&client, b"12345678")?;
    nativeFeed(&server, &nativeOutput(&client)?)?;
    assert_eq!(nativeSettings(&server, true)?[2], 42);
    nativeFeed(&client, &nativeOutput(&server)?)?;
    while let Some(event) = nativeNext(&client)? {
        if eventKind(&event) == 5 {
            assert_eq!(eventBytes(&event), b"12345678");
            return Ok(());
        }
    }
    panic!("missing ping acknowledgement")
}
