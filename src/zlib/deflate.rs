use super::{Cursor, Error, Options, Result};
use libz_sys::*;
use std::ptr::null_mut;

unsafe extern "C" {
    safe fn calloc(count: usize, size: usize) -> voidpf;
    safe fn zlibVersion() -> *const std::ffi::c_char;
}
extern "C" fn allocate(_: voidpf, n: u32, size: u32) -> voidpf {
    // zlib requests a zeroed allocation. calloc checks the product.
    calloc(n as usize, size as usize)
}
// Only pointers returned by allocate may be released here.
unsafe extern "C" fn release(_: voidpf, p: voidpf) {
    // zlib returns each allocation once.
    unsafe { libc::free(p) }
}
fn checked(value: Option<i32>, min: i32, max: i32, default: i32) -> Result<i32> {
    let n = value.unwrap_or(default);
    if n < min || n > max {
        Err(Error::other(format!(
            "ERR_OUT_OF_RANGE: Expected a number between {min} and {max}"
        )))
    } else {
        Ok(n)
    }
}
pub(super) struct Deflate {
    stream: Box<z_stream>,
    read: bool,
    members: bool,
    detect: bool,
    ended: bool,
    finish: i32,
    flush: i32,
    dict: Option<Vec<u8>>,
}
// Sole owner. The boxed stream has a stable address, allocators are thread-safe,
// and no input or output pointer is used between calls.
unsafe impl Send for Deflate {}
fn progress(input: u32, output: u32, stream: &z_stream) -> Result<(usize, usize)> {
    if stream.avail_in > input || stream.avail_out > output {
        return Err(Error::other("Z_STREAM_ERROR: invalid zlib extent"));
    }
    Ok((
        (input - stream.avail_in) as usize,
        (output - stream.avail_out) as usize,
    ))
}
#[test]
fn checked_progress() {
    let mut stream = empty_stream();
    stream.avail_in = 4;
    stream.avail_out = 3;
    assert!(progress(3, 3, &stream).is_err());
    assert!(progress(4, 2, &stream).is_err());
    assert_eq!(progress(7, 7, &stream).unwrap(), (3, 4));
}
impl Drop for Deflate {
    fn drop(&mut self) {
        // Only initialized streams reach Drop and the matching end is called once.
        if self.read {
            unsafe { inflateEnd(&mut *self.stream) };
        } else {
            unsafe { deflateEnd(&mut *self.stream) };
        }
    }
}
fn window_bits(o: &Options, name: &str, read: bool) -> Result<i32> {
    let bits = if read && name != "inflateRaw" && o.window.unwrap_or(0) == 0 {
        0
    } else {
        checked(o.window, if name == "gzip" { 9 } else { 8 }, 15, 15)?
    };
    Ok(match name {
        "deflateRaw" => -bits.max(9),
        "inflateRaw" => -bits,
        "gunzip" | "gzip" => bits + 16,
        "unzip" => bits + 32,
        "deflate" | "inflate" => bits,
        _ => {
            return Err(Error::other(
                "ERR_INVALID_ARG_VALUE: The compression method is not supported",
            ));
        }
    })
}

fn empty_stream() -> Box<z_stream> {
    Box::new(z_stream {
        next_in: null_mut(),
        avail_in: 0,
        total_in: 0,
        next_out: null_mut(),
        avail_out: 0,
        total_out: 0,
        msg: null_mut(),
        state: null_mut(),
        zalloc: allocate,
        zfree: release,
        opaque: null_mut(),
        data_type: 0,
        adler: 0,
        reserved: 0,
    })
}

impl Deflate {
    pub(super) fn open(o: &Options, dict: Option<Vec<u8>>) -> Result<Self> {
        let name = o.method.as_str();
        let read = matches!(name, "inflate" | "inflateRaw" | "gunzip" | "unzip");
        let bits = window_bits(o, name, read)?;
        let level = checked(o.level, -1, 9, -1)?;
        let strategy = checked(o.strategy, 0, 4, 0)?;
        let memory = checked(o.memory, 1, 9, 8)?;
        let finish = checked(o.finish, 0, 5, 4)?;
        let flush = checked(o.flush, 0, 5, 0)?;
        let mut stream = empty_stream();
        let size = size_of::<z_stream>() as i32;
        // The version and layout belong to the linked libz. The stream remains boxed.
        let version = zlibVersion();
        let status = {
            if read {
                unsafe { inflateInit2_(&mut *stream, bits, version, size) }
            } else {
                unsafe {
                    deflateInit2_(
                        &mut *stream,
                        level,
                        8,
                        bits,
                        memory,
                        strategy,
                        version,
                        size,
                    )
                }
            }
        };
        if status != Z_OK {
            return Err(Error::other("Z_STREAM_ERROR: cannot initialize zlib"));
        }
        let mut z = Self {
            stream,
            read,
            members: name == "gunzip",
            detect: name == "unzip",
            ended: false,
            finish,
            flush,
            dict,
        };
        if z.dict.is_some() && (bits < 0 || (!read && bits <= 15)) {
            z.dictionary()?
        }
        Ok(z)
    }
    fn dictionary(&mut self) -> Result<()> {
        let d = self
            .dict
            .take()
            .ok_or_else(|| Error::other("Z_NEED_DICT: Missing dictionary"))?;
        let n = u32::try_from(d.len()).map_err(Error::other)?;
        // zlib copies the dictionary before returning.
        let code = {
            if self.read {
                unsafe { inflateSetDictionary(&mut *self.stream, d.as_ptr(), n) }
            } else {
                unsafe { deflateSetDictionary(&mut *self.stream, d.as_ptr(), n) }
            }
        };
        if code == Z_OK {
            Ok(())
        } else {
            Err(Error::other("Z_NEED_DICT: Bad dictionary"))
        }
    }
    fn next_member(&mut self, input: &[u8]) -> Result<bool> {
        if self.detect && !input.is_empty() {
            self.members = input[0] == 31;
            self.detect = false
        }
        if self.ended {
            if !self.members || input.first().copied().unwrap_or(0) == 0 {
                return Ok(false);
            }
            // Only gzip decoders reach a new member after Z_STREAM_END.
            if unsafe { inflateReset(&mut *self.stream) } != Z_OK {
                return Err(Error::other("Z_STREAM_ERROR: reset failed"));
            }
            self.ended = false
        }
        Ok(true)
    }

    fn transfer(&mut self, mode: i32) -> Result<i32> {
        let status = loop {
            // Both ranges are live, separate and bounded. zlib only reads next_in.
            let status = {
                if self.read {
                    unsafe { inflate(&mut *self.stream, mode) }
                } else {
                    unsafe { deflate(&mut *self.stream, mode) }
                }
            };
            if status != Z_NEED_DICT {
                break status;
            }
            if let Err(e) = self.dictionary() {
                self.stream.next_in = null_mut();
                self.stream.next_out = null_mut();
                return Err(e);
            }
        };
        self.stream.next_in = null_mut();
        self.stream.next_out = null_mut();
        Ok(status)
    }
    pub(super) fn process(
        &mut self,
        data: &[u8],
        c: &mut Cursor,
        out: &mut [std::mem::MaybeUninit<u8>],
    ) -> Result<usize> {
        let input = &data[c.offset..];
        if !self.next_member(input)? {
            c.done = true;
            return Ok(0);
        }
        let mode = if c.finish { self.finish } else { self.flush };
        let n = input.len().min(u32::MAX as usize) as u32;
        let capacity = u32::try_from(out.len()).map_err(Error::other)?;
        self.stream.next_in = input.as_ptr().cast_mut();
        self.stream.avail_in = n;
        self.stream.next_out = out.as_mut_ptr().cast();
        self.stream.avail_out = capacity;
        let status = self.transfer(mode)?;
        let (used, written) = progress(n, capacity, &self.stream)?;
        c.offset += used;
        match status {
            Z_STREAM_END => {
                self.ended = true;
                c.done = c.offset == data.len() || !self.members
            }
            Z_BUF_ERROR | Z_OK => {
                if c.offset == data.len() && written < out.len() && mode != Z_FINISH {
                    c.done = true
                }
                if status == Z_BUF_ERROR && written == 0 && !c.done {
                    return Err(Error::other("Z_BUF_ERROR: unexpected end of file"));
                }
            }
            _ => {
                let msg = if self.stream.msg.is_null() {
                    "invalid stream".into()
                } else {
                    // zlib supplies a terminated static diagnostic until the next call.
                    unsafe { std::ffi::CStr::from_ptr(self.stream.msg) }.to_string_lossy()
                };
                return Err(Error::other(format!("Z_DATA_ERROR: {msg}")));
            }
        }
        Ok(written)
    }
}
