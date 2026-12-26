// nghttp2 ABI 14. Only the common header is read until its type identifies
// a ping or GOAWAY. All callbacks finish before the session call returns.
use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    ffi::c_void,
};
type Ptr = *mut c_void;
#[repr(C)]
struct Header {
    length: usize,
    stream: i32,
    kind: u8,
    flags: u8,
    reserved: u8,
}
#[repr(C)]
struct Goaway {
    header: Header,
    last: i32,
    code: u32,
    data: *const u8,
    len: usize,
    reserved: u8,
}
#[repr(C)]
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
type Ctx = *const RefCell<Context>;
type Frame = unsafe extern "C" fn(Ptr, *const Header, Ctx) -> i32;
type Field =
    unsafe extern "C" fn(Ptr, *const Header, *const u8, usize, *const u8, usize, u8, Ctx) -> i32;
type Chunk = unsafe extern "C" fn(Ptr, u8, i32, *const u8, usize, Ctx) -> i32;
type Closed = unsafe extern "C" fn(Ptr, i32, u32, Ctx) -> i32;
type Unsent = unsafe extern "C" fn(Ptr, *const Header, i32, Ctx) -> i32;
type Read = unsafe extern "C" fn(Ptr, i32, *mut u8, usize, *mut u32, Ptr, Ctx) -> isize;
#[repr(C)]
pub(crate) struct Provider {
    source: usize,
    read: Read,
}
pub(crate) fn provider() -> Provider {
    Provider { source: 0, read }
}
unsafe extern "C" fn begin(_: Ptr, f: *const Header, ctx: Ctx) -> i32 {
    // Session holds the callback state, and nghttp2 lends the frame header.
    let mut c = unsafe { &*ctx }.borrow_mut();
    c.fields.clear();
    c.weight = 0;
    if unsafe { (*f).kind } == 5 { -521 } else { 0 }
}
unsafe extern "C" fn header(
    _: Ptr,
    _: *const Header,
    name: *const u8,
    n: usize,
    value: *const u8,
    v: usize,
    _: u8,
    ctx: Ctx,
) -> i32 {
    // Field bytes are borrowed only during this callback; copy both before returning.
    let mut c = unsafe { &*ctx }.borrow_mut();
    c.weight = c
        .weight
        .saturating_add(n)
        .saturating_add(v)
        .saturating_add(32);
    if c.weight > c.limit {
        return -521;
    }
    for (p, len) in [(name, n), (value, v)] {
        let bytes = if len == 0 {
            &[]
        } else {
            unsafe { std::slice::from_raw_parts(p, len) }
        };
        c.fields.push(String::from_utf8_lossy(bytes).into_owned());
    }
    0
}
unsafe extern "C" fn data(_: Ptr, _: u8, id: i32, p: *const u8, len: usize, ctx: Ctx) -> i32 {
    if len > 0 {
        // nghttp2 supplies len initialized data bytes with a live context.
        let mut c = unsafe { &*ctx }.borrow_mut();
        c.received += len;
        c.event(0, id).data = unsafe { std::slice::from_raw_parts(p, len) }.to_vec();
    }
    0
}
unsafe extern "C" fn receive(_: Ptr, f: *const Header, ctx: Ctx) -> i32 {
    // Frame type selects the active member of nghttp2_frame. Its data lives through this call.
    let (h, mut c) = unsafe { (&*f, (*ctx).borrow_mut()) };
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
            c.event(5, id).data = unsafe { (*f.cast::<Ping>()).data }.to_vec();
        }
        7 => {
            let g = unsafe { &*f.cast::<Goaway>() };
            let e = c.event(6, g.last);
            e.code = g.code;
            if g.len > 0 {
                e.data = unsafe { std::slice::from_raw_parts(g.data, g.len) }.to_vec();
            }
        }
        _ => {}
    }
    0
}
unsafe extern "C" fn closed(_: Ptr, id: i32, code: u32, ctx: Ctx) -> i32 {
    // The context outlives the session and every close callback.
    let mut c = unsafe { &*ctx }.borrow_mut();
    c.bodies.remove(&id);
    c.event(3, id).code = code;
    0
}
unsafe extern "C" fn sent(_: Ptr, f: *const Header, ctx: Ctx) -> i32 {
    // Only GOAWAY has the additional status field.
    let (h, mut c) = unsafe { (&*f, (*ctx).borrow_mut()) };
    if h.kind == 1 {
        c.event(7, h.stream);
    } else if h.kind == 7 {
        let code = unsafe { (*f.cast::<Goaway>()).code };
        c.event(if code == 0 { 9 } else { 8 }, 0).code = code;
    }
    0
}
unsafe extern "C" fn unsent(_: Ptr, f: *const Header, _: i32, ctx: Ctx) -> i32 {
    // nghttp2 supplies a live frame and installed context.
    let h = unsafe { &*f };
    if h.kind == 1 {
        unsafe { &*ctx }.borrow_mut().event(3, h.stream).code = 7
    }
    0
}
unsafe extern "C" fn read(
    _: Ptr,
    id: i32,
    out: *mut u8,
    size: usize,
    flags: *mut u32,
    _: Ptr,
    ctx: Ctx,
) -> isize {
    // nghttp2 supplies a writable size-byte destination and a flags word.
    // The retained body is distinct and only its unconsumed suffix is copied.
    let mut c = unsafe { &*ctx }.borrow_mut();
    let Some((bytes, pos)) = c.bodies.get_mut(&id) else {
        return -902;
    };
    let n = size.min(bytes.len() - *pos);
    if n > 0 {
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr().add(*pos), out, n) }
        *pos += n
    }
    if *pos == bytes.len() {
        unsafe { *flags |= 1 }
        c.bodies.remove(&id);
        c.event(10, id);
    }
    n as isize
}
unsafe extern "C" {
    fn nghttp2_session_callbacks_set_on_begin_headers_callback(c: Ptr, f: Frame);
    fn nghttp2_session_callbacks_set_on_header_callback(c: Ptr, f: Field);
    fn nghttp2_session_callbacks_set_on_data_chunk_recv_callback(c: Ptr, f: Chunk);
    fn nghttp2_session_callbacks_set_on_frame_recv_callback(c: Ptr, f: Frame);
    fn nghttp2_session_callbacks_set_on_stream_close_callback(c: Ptr, f: Closed);
    fn nghttp2_session_callbacks_set_on_frame_send_callback(c: Ptr, f: Frame);
    fn nghttp2_session_callbacks_set_on_frame_not_send_callback(c: Ptr, f: Unsent);
}
pub(crate) unsafe fn install(c: Ptr) {
    // The caller owns a fresh callback table and retains the context until session_del.
    unsafe {
        nghttp2_session_callbacks_set_on_begin_headers_callback(c, begin);
        nghttp2_session_callbacks_set_on_header_callback(c, header);
        nghttp2_session_callbacks_set_on_data_chunk_recv_callback(c, data);
        nghttp2_session_callbacks_set_on_frame_recv_callback(c, receive);
        nghttp2_session_callbacks_set_on_stream_close_callback(c, closed);
        nghttp2_session_callbacks_set_on_frame_send_callback(c, sent);
        nghttp2_session_callbacks_set_on_frame_not_send_callback(c, unsent);
    }
}
