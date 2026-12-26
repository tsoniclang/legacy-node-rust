use crate::{
    stream_native::{NativeStream, standard},
    string_decoder::NativeDecoder,
};
use std::{
    cell::RefCell,
    io::{self, IsTerminal, Write},
    rc::Rc,
};
#[derive(Clone)]
pub struct ReadStreamHandle(Rc<RefCell<NativeDecoder>>);
impl PartialEq for ReadStreamHandle {
    fn eq(&self, b: &Self) -> bool {
        Rc::ptr_eq(&self.0, &b.0)
    }
}
impl ReadStreamHandle {
    pub fn new() -> Self {
        Self(Rc::new(RefCell::new(NativeDecoder::new("utf8"))))
    }
    pub fn stream(&self) -> NativeStream {
        standard(0)
    }
    pub fn decodeWrite(&self, data: &[u8]) -> String {
        self.0.borrow_mut().read(data, false)
    }
    pub fn decodeEnd(&self) -> String {
        self.0.borrow_mut().read(&[], true)
    }
}
pub fn outputStream(fd: i32) -> NativeStream {
    standard(fd)
}
pub fn isTerminal(fd: i32) -> bool {
    match fd {
        0 => io::stdin().is_terminal(),
        1 => io::stdout().is_terminal(),
        2 => io::stderr().is_terminal(),
        _ => false,
    }
}
pub fn writeDescriptor(fd: i32, text: &str) -> io::Result<()> {
    fn write(mut out: impl Write, text: &str) -> io::Result<()> {
        out.write_all(text.as_bytes())?;
        out.flush()
    }
    if fd == 1 {
        write(io::stdout().lock(), text)
    } else {
        write(io::stderr().lock(), text)
    }
}
pub fn terminalSize(fd: i32) -> Option<u32> {
    let mut size = std::mem::MaybeUninit::<libc::winsize>::uninit();
    // SAFETY: ioctl initializes a winsize at this address on success.
    unsafe {
        if libc::ioctl(fd, libc::TIOCGWINSZ, size.as_mut_ptr()) != 0 {
            return None;
        }
        let w = size.assume_init();
        Some(u32::from(w.ws_col) | (u32::from(w.ws_row) << 16))
    }
}
thread_local! {static RAW:RefCell<Option<libc::termios>>=const{RefCell::new(None)};}
pub fn stdinIsRaw() -> bool {
    RAW.with_borrow(Option::is_some)
}
/// tsonic:loop
pub fn setStdinRawMode(enabled: bool) -> io::Result<()> {
    if enabled == stdinIsRaw() {
        return Ok(());
    }
    if enabled {
        tsonic_runtime::wait::at_end(|| {
            setStdinRawMode(false).map_err(|e| tsonic_runtime::fault::from_native(e, "stdin"))
        })
        .map_err(io::Error::other)?
    }
    RAW.with_borrow_mut(|saved| {
        // SAFETY: tcgetattr initializes the record before cfmakeraw or tcsetattr reads it.
        unsafe {
            let mut value = std::mem::MaybeUninit::uninit();
            if libc::tcgetattr(0, value.as_mut_ptr()) != 0 {
                return Err(io::Error::last_os_error());
            }
            let old = value.assume_init();
            let mut next = saved.unwrap_or(old);
            if enabled {
                libc::cfmakeraw(&mut next)
            }
            if libc::tcsetattr(0, libc::TCSANOW, &next) != 0 {
                return Err(io::Error::last_os_error());
            }
            *saved = enabled.then_some(old);
            Ok(())
        }
    })
}
