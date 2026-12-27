// nghttp2 ABI 14. Only the common header is read until its type identifies
// a ping or GOAWAY. All callbacks finish before the session call returns.
use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    ffi::c_void,
};
type Ptr = *mut c_void;
#[repr(C)]
#[derive(Clone, Copy)]
struct Header {
    length: usize,
    stream: i32,
    kind: u8,
    flags: u8,
    reserved: u8,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Goaway {
    header: Header,
    last: i32,
    code: u32,
    data: *const u8,
    len: usize,
    reserved: u8,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Ping {
    header: Header,
    data: [u8; 8],
}
#[derive(Default)]
pub(crate) struct Event {
    pub kind: u32,
    pub stream: i32,
    pub code: u32,
    pub fields: Vec<String>,
    pub data: Vec<u8>,
}
#[derive(Default)]
pub(crate) struct Context {
    pub events: VecDeque<Event>,
    pub bodies: HashMap<i32, (Vec<u8>, usize)>,
    pub received: usize,
    fields: Vec<String>,
    weight: usize,
    limit: usize,
}
impl Context {
    pub fn new(limit: u32) -> Self {
        Self {
            limit: limit as usize,
            ..Self::default()
        }
    }
    fn event(&mut self, kind: u32, stream: i32) -> &mut Event {
        self.events.push_back(Event {
            kind,
            stream,
            ..Event::default()
        });
        self.events.back_mut().unwrap()
    }
}
// nghttp2 returns exactly the user data installed by nativeSession. The
// session keeps its RefCell live and never exposes this token to clients.
#[repr(transparent)]
struct Ctx(*const c_void);
#[repr(C)]
pub(crate) struct RawCallbacks {
    _private: std::cell::UnsafeCell<[u8; 0]>,
}
#[repr(C)]
union Packet {
    header: Header,
    ping: Ping,
    goaway: Goaway,
}
impl Packet {
    fn head(&self) -> &Header {
        // The common header begins every member of nghttp2_frame.
        unsafe { &self.header }
    }
    fn ping(&self) -> Option<&[u8; 8]> {
        // Ping contains exactly eight initialized payload bytes.
        if self.head().kind == 6 {
            Some(unsafe { &self.ping.data })
        } else {
            None
        }
    }
    fn goaway(&self) -> Option<&Goaway> {
        // GOAWAY selects this member for the duration of the frame callback.
        if self.head().kind == 7 {
            Some(unsafe { &self.goaway })
        } else {
            None
        }
    }
}

type Frame = unsafe extern "C" fn(Ptr, &Packet, Ctx) -> i32;
type Field = unsafe extern "C" fn(Ptr, &Packet, *const u8, usize, *const u8, usize, u8, Ctx) -> i32;
type Chunk = unsafe extern "C" fn(Ptr, u8, i32, *const u8, usize, Ctx) -> i32;
type Closed = unsafe extern "C" fn(Ptr, i32, u32, Ctx) -> i32;
type Unsent = unsafe extern "C" fn(Ptr, &Packet, i32, Ctx) -> i32;
type Read = unsafe extern "C" fn(Ptr, i32, *mut u8, usize, &mut u32, Ptr, Ctx) -> isize;
#[repr(C)]
pub(crate) struct Provider {
    source: usize,
    read: Read,
}
pub(crate) fn provider() -> Provider {
    Provider { source: 0, read }
}
// nghttp2 lends its registered context exclusively during each callback.
// A failed borrow or panic is a callback failure, never an unwind through C.
fn callback<T: From<i16>>(ctx: Ctx, run: impl FnOnce(&mut Context) -> T) -> T {
    if ctx.0.is_null() {
        return T::from(-902);
    }
    // The session retains the Rc allocation through its last callback.
    let cell = unsafe { &*ctx.0.cast::<RefCell<Context>>() };
    let Ok(mut state) = cell.try_borrow_mut() else {
        return T::from(-902);
    };
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&mut state)))
        .unwrap_or_else(|_| T::from(-902))
}

// For a nonempty representable extent with non-null p, the caller lends
// n initialized bytes for the returned lifetime.
unsafe fn bytes<'a>(p: *const u8, n: usize) -> Option<&'a [u8]> {
    if n == 0 {
        return Some(&[]);
    }
    if p.is_null() || n > isize::MAX as usize {
        return None;
    }
    // The callback owns the checked extent for this borrow.
    Some(unsafe { std::slice::from_raw_parts(p, n) })
}
extern "C" fn begin(_: Ptr, f: &Packet, ctx: Ctx) -> i32 {
    let run = |c: &mut Context| {
        // Session holds the callback state, and nghttp2 lends the frame header.

        c.fields.clear();
        c.weight = 0;
        let h = f.head();
        if h.kind == 5 { -521 } else { 0 }
    };
    callback(ctx, run)
}
// The session supplies live callback arguments for this call only.
unsafe extern "C" fn header(
    _: Ptr,
    _: &Packet,
    name: *const u8,
    n: usize,
    value: *const u8,
    v: usize,
    _: u8,
    ctx: Ctx,
) -> i32 {
    // Both fields are borrowed only for the callback.
    let Some(name) = (unsafe { bytes(name, n) }) else {
        return -902;
    };
    let Some(value) = (unsafe { bytes(value, v) }) else {
        return -902;
    };
    callback(ctx, |c| c.field(name, value))
}
// nghttp2 lends len initialized bytes while the callback runs.
unsafe extern "C" fn data(_: Ptr, _: u8, id: i32, p: *const u8, len: usize, ctx: Ctx) -> i32 {
    let Some(chunk) = (unsafe { bytes(p, len) }) else {
        return -902;
    };
    callback(ctx, |c| c.chunk(id, chunk))
}
impl Context {
    fn field(&mut self, name: &[u8], value: &[u8]) -> i32 {
        self.weight = self
            .weight
            .saturating_add(name.len())
            .saturating_add(value.len())
            .saturating_add(32);
        if self.weight > self.limit {
            return -521;
        }
        for part in [name, value] {
            self.fields.push(String::from_utf8_lossy(part).into_owned());
        }
        0
    }
    fn chunk(&mut self, id: i32, chunk: &[u8]) -> i32 {
        if !chunk.is_empty() {
            let Some(total) = self.received.checked_add(chunk.len()) else {
                return -902;
            };
            self.received = total;
            self.event(0, id).data = chunk.to_vec();
        }
        0
    }
}
// The session supplies live callback arguments for this call only.
unsafe extern "C" fn receive(_: Ptr, f: &Packet, ctx: Ctx) -> i32 {
    let run = |c: &mut Context| {
        // Frame type selects the active member of nghttp2_frame. Its data lives through this call.
        let h = f.head();
        let id = h.stream;
        let bit = h.flags & 1 != 0;
        if h.kind == 1 {
            let fields = std::mem::take(&mut c.fields);
            c.event(1, id).fields = fields;
        }
        match h.kind {
            0 | 1 if bit => {
                c.event(2, id);
            }
            4 if !bit => {
                c.event(4, id);
            }
            6 if bit => {
                let Some(payload) = f.ping() else { return -902 };
                c.event(5, id).data = payload.to_vec();
            }
            7 => {
                let Some(g) = f.goaway() else { return -902 };
                let e = c.event(6, g.last);
                e.code = g.code;
                if g.len > 0 {
                    e.data = match unsafe { bytes(g.data, g.len) } {
                        Some(b) => b,
                        None => return -902,
                    }
                    .to_vec();
                }
            }
            _ => {}
        }
        0
    };
    callback(ctx, run)
}
extern "C" fn closed(_: Ptr, id: i32, code: u32, ctx: Ctx) -> i32 {
    let run = |c: &mut Context| {
        // The context outlives the session and every close callback.

        c.bodies.remove(&id);
        c.event(3, id).code = code;
        0
    };
    callback(ctx, run)
}
extern "C" fn sent(_: Ptr, f: &Packet, ctx: Ctx) -> i32 {
    let run = |c: &mut Context| {
        // Only GOAWAY has the additional status field.
        let h = f.head();
        if h.kind == 1 {
            c.event(7, h.stream);
        } else if let Some(g) = f.goaway() {
            let code = g.code;
            c.event(if code == 0 { 9 } else { 8 }, 0).code = code;
        }
        0
    };
    callback(ctx, run)
}
extern "C" fn unsent(_: Ptr, f: &Packet, _: i32, ctx: Ctx) -> i32 {
    let run = |c: &mut Context| {
        // nghttp2 supplies a live frame and installed context.
        let h = f.head();
        if h.kind == 1 {
            c.event(3, h.stream).code = 7
        }
        0
    };
    callback(ctx, run)
}
// The session supplies live callback arguments for this call only.
unsafe extern "C" fn read(
    _: Ptr,
    id: i32,
    out: *mut u8,
    size: usize,
    flags: &mut u32,
    _: Ptr,
    ctx: Ctx,
) -> isize {
    let run = |c: &mut Context| {
        // nghttp2 supplies a writable size-byte destination and a flags word.
        // The retained body is distinct and only its unconsumed suffix is copied.

        let Some((bytes, pos)) = c.bodies.get_mut(&id) else {
            return -902;
        };
        let Some(rest) = bytes.get(*pos..) else {
            return -902;
        };
        let n = size.min(rest.len());
        if n != 0 && out.is_null() {
            return -902;
        }
        if n > 0 {
            unsafe { std::ptr::copy_nonoverlapping(rest.as_ptr(), out, n) }
            *pos += n
        }
        if *pos == bytes.len() {
            // nghttp2 supplies an initialized flags word.
            *flags |= 1;
            c.bodies.remove(&id);
            c.event(10, id);
        }
        n as isize
    };
    callback(ctx, run)
}
#[test]
fn callback_rejects_reentry_and_invalid_buffers() {
    let state = std::cell::RefCell::new(Context::new(100));
    let ctx = std::ptr::from_ref(&state).cast();
    let guard = state.borrow_mut();
    // This context lives through each invocation, including the failed borrow.
    assert_eq!(callback(Ctx(ctx), |_| 0i32), -902);
    drop(guard);
    assert_eq!(callback(Ctx(ctx), |_| 7i32), 7);
    // Invalid lengths and missing buffers must fail before a slice is built.
    assert!(unsafe { bytes(std::ptr::null(), 1) }.is_none());
    assert!(unsafe { bytes(b"x".as_ptr(), usize::MAX) }.is_none());
    assert_eq!(unsafe { bytes(std::ptr::null(), 0) }, Some(&[][..]));
}
unsafe extern "C" {
    safe fn nghttp2_session_callbacks_set_on_begin_headers_callback(c: &RawCallbacks, f: Frame);
    safe fn nghttp2_session_callbacks_set_on_header_callback(c: &RawCallbacks, f: Field);
    safe fn nghttp2_session_callbacks_set_on_data_chunk_recv_callback(c: &RawCallbacks, f: Chunk);
    safe fn nghttp2_session_callbacks_set_on_frame_recv_callback(c: &RawCallbacks, f: Frame);
    safe fn nghttp2_session_callbacks_set_on_stream_close_callback(c: &RawCallbacks, f: Closed);
    safe fn nghttp2_session_callbacks_set_on_frame_send_callback(c: &RawCallbacks, f: Frame);
    safe fn nghttp2_session_callbacks_set_on_frame_not_send_callback(c: &RawCallbacks, f: Unsent);
}
pub(crate) fn install(c: &RawCallbacks) {
    // The caller owns a fresh callback table and retains the context until session_del.
    nghttp2_session_callbacks_set_on_begin_headers_callback(c, begin);
    nghttp2_session_callbacks_set_on_header_callback(c, header);
    nghttp2_session_callbacks_set_on_data_chunk_recv_callback(c, data);
    nghttp2_session_callbacks_set_on_frame_recv_callback(c, receive);
    nghttp2_session_callbacks_set_on_stream_close_callback(c, closed);
    nghttp2_session_callbacks_set_on_frame_send_callback(c, sent);
    nghttp2_session_callbacks_set_on_frame_not_send_callback(c, unsent);
}
