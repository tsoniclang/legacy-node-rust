use crate::http2_frames::{Context, Event, Provider, install, provider};
use std::{
    cell::RefCell,
    ffi::c_void,
    io,
    ptr::{null, null_mut},
    rc::Rc,
};

type Ptr = *mut c_void;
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
#[cfg_attr(
    target_os = "linux",
    link(name = "libnghttp2.so.14", kind = "dylib", modifiers = "+verbatim")
)]
#[cfg_attr(target_os = "macos", link(name = "nghttp2"))]
unsafe extern "C" {
    fn nghttp2_version(least: i32) -> *const c_void;
    fn nghttp2_session_callbacks_new(c: *mut Ptr) -> i32;
    fn nghttp2_session_callbacks_del(c: Ptr);
    fn nghttp2_option_new(o: *mut Ptr) -> i32;
    fn nghttp2_option_del(o: Ptr);
    fn nghttp2_option_set_no_auto_window_update(o: Ptr, value: i32);
    fn nghttp2_option_set_peer_max_concurrent_streams(o: Ptr, n: u32);
    fn nghttp2_session_client_new2(s: *mut Ptr, c: Ptr, user: *const c_void, o: Ptr) -> i32;
    fn nghttp2_session_server_new2(s: *mut Ptr, c: Ptr, user: *const c_void, o: Ptr) -> i32;
    fn nghttp2_session_del(s: Ptr);
    fn nghttp2_submit_settings(s: Ptr, flags: u8, values: *const u32, count: usize) -> i32;
    fn nghttp2_session_get_local_settings(s: Ptr, id: i32) -> u32;
    fn nghttp2_session_get_remote_settings(s: Ptr, id: i32) -> u32;
    fn nghttp2_session_mem_recv2(s: Ptr, p: *const u8, n: usize) -> isize;
    fn nghttp2_session_mem_send2(s: Ptr, p: *mut *const u8) -> isize;
    fn nghttp2_session_consume_connection(s: Ptr, n: usize) -> i32;
    fn nghttp2_session_consume_stream(s: Ptr, id: i32, n: usize) -> i32;
    fn nghttp2_submit_headers(
        s: Ptr,
        flags: u8,
        id: i32,
        priority: *const Priority,
        fields: *const Field,
        count: usize,
        user: Ptr,
    ) -> i32;
    fn nghttp2_submit_data2(s: Ptr, flags: u8, id: i32, source: *const Provider) -> i32;
    fn nghttp2_submit_rst_stream(s: Ptr, flags: u8, id: i32, code: u32) -> i32;
    fn nghttp2_submit_ping(s: Ptr, flags: u8, data: *const u8) -> i32;
    fn nghttp2_session_get_last_proc_stream_id(s: Ptr) -> i32;
    fn nghttp2_submit_goaway(
        s: Ptr,
        flags: u8,
        id: i32,
        code: u32,
        data: *const u8,
        n: usize,
    ) -> i32;
}
struct Engine {
    raw: Ptr,
    state: Rc<RefCell<Context>>,
}
impl Drop for Engine {
    fn drop(&mut self) {
        // Release the only session reference before its callback state.
        unsafe { nghttp2_session_del(self.raw) }
    }
}
#[derive(Clone)]
pub struct NativeSession(Rc<Engine>);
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
pub fn nativeSession(server: bool, maximum: u32, limit: u32) -> io::Result<NativeSession> {
    let mut raw = null_mut();
    let mut callbacks = null_mut();
    let mut options = null_mut();
    let state = Rc::new(RefCell::new(Context::new(limit)));
    let make: Make = if server {
        nghttp2_session_server_new2
    } else {
        nghttp2_session_client_new2
    };
    // The session copies the callbacks and options. The callback target lives
    // in a stable Rc allocation, remains on the program thread and outlives session_del.
    unsafe {
        if nghttp2_version(0x014500).is_null() {
            return Err(error("libnghttp2 1.69 or later is required"));
        }
        check(nghttp2_session_callbacks_new(&mut callbacks))?;
        install(callbacks);
        let status = nghttp2_option_new(&mut options);
        if status < 0 {
            nghttp2_session_callbacks_del(callbacks);
            return Err(error(format!("nghttp2 returned {status}")));
        }
        nghttp2_option_set_no_auto_window_update(options, 1);
        nghttp2_option_set_peer_max_concurrent_streams(options, maximum);
        let status = make(&mut raw, callbacks, Rc::as_ptr(&state).cast(), options);
        nghttp2_option_del(options);
        nghttp2_session_callbacks_del(callbacks);
        check(status)?;
    }
    Ok(NativeSession(Rc::new(Engine { raw, state })))
}
pub fn nativeSubmit(s: &NativeSession, settings: &[u32]) -> io::Result<()> {
    if settings.len() % 2 != 0 {
        return Err(error("Incomplete settings record"));
    }
    // nghttp2 copies each pair of 32-bit identifier and value.
    check(unsafe { nghttp2_submit_settings(s.0.raw, 0, settings.as_ptr(), settings.len() / 2) })
}
pub fn nativeSettings(s: &NativeSession, peer: bool) -> io::Result<Vec<u32>> {
    let get = if peer {
        nghttp2_session_get_remote_settings
    } else {
        nghttp2_session_get_local_settings
    };
    // Standard setting identifiers on a live session.
    Ok((1..=6).map(|id| unsafe { get(s.0.raw, id) }).collect())
}
pub fn nativeFeed(s: &NativeSession, mut data: &[u8]) -> io::Result<()> {
    while !data.is_empty() {
        // The input remains borrowed until recv returns. Callbacks copy retained bytes.
        let n = unsafe { nghttp2_session_mem_recv2(s.0.raw, data.as_ptr(), data.len()) };
        if n <= 0 || n as usize > data.len() {
            return Err(error(format!("Invalid HTTP/2 input ({n})")));
        }
        data = &data[n as usize..];
    }
    let received = std::mem::take(&mut s.0.state.borrow_mut().received);
    // Return connection credit now. Stream credit follows consumer progress.
    if received != 0 {
        check(unsafe { nghttp2_session_consume_connection(s.0.raw, received) })?;
    }
    Ok(())
}
pub fn nativeOutput(s: &NativeSession) -> io::Result<Vec<u8>> {
    let mut out = vec![];
    while out.len() < 65536 {
        let mut addr = null();
        // Copy the borrowed output before any further session call invalidates it.
        unsafe {
            let n = nghttp2_session_mem_send2(s.0.raw, &mut addr);
            if n == 0 {
                break;
            }
            if n < 0 {
                return Err(error(format!("Invalid HTTP/2 output ({n})")));
            }
            out.extend_from_slice(std::slice::from_raw_parts(addr, n as usize));
        }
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
            s.0.raw,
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
    check(unsafe { nghttp2_submit_data2(s.0.raw, ending.into(), id, &provider()) })?;
    s.0.state.borrow_mut().bodies.insert(id, (bytes, 0));
    Ok(())
}
pub fn nativeConsume(s: &NativeSession, id: u32, n: u32) -> io::Result<()> {
    // Session ownership remains with s for this synchronous operation.
    check(unsafe { nghttp2_session_consume_stream(s.0.raw, id as i32, n as usize) })
}
pub fn nativeReset(s: &NativeSession, id: u32, code: u32) -> io::Result<()> {
    // A live session, scalar arguments and no borrowed payload.
    check(unsafe { nghttp2_submit_rst_stream(s.0.raw, 0, id as i32, code) })
}
pub fn nativePing(s: &NativeSession, bytes: &[u8]) -> io::Result<()> {
    if bytes.len() != 8 {
        return Err(io::Error::other(
            "ERR_HTTP2_PING_LENGTH: A ping payload must be eight bytes",
        ));
    }
    // nghttp2 copies exactly eight bytes.
    check(unsafe { nghttp2_submit_ping(s.0.raw, 0, bytes.as_ptr()) })
}
pub fn nativeGoaway(s: &NativeSession) -> io::Result<()> {
    // Both operations borrow the same session. No debug payload.
    unsafe {
        check(nghttp2_submit_goaway(
            s.0.raw,
            0,
            nghttp2_session_get_last_proc_stream_id(s.0.raw),
            0,
            null(),
            0,
        ))
    }
}
