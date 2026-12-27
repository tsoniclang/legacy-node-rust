use std::{
    collections::VecDeque,
    ffi::{CStr, c_char, c_void},
    fs::{File, OpenOptions},
    io,
    os::{
        fd::{AsRawFd, OwnedFd},
        unix::{fs::OpenOptionsExt, net::UnixDatagram},
    },
    path::{Path, PathBuf},
    ptr::{NonNull, null, null_mut},
    sync::Mutex,
};

type Object = *mut c_void;
type Callback =
    unsafe extern "C" fn(Object, Object, usize, *const *const c_char, *const u32, *const u64);
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFTypeArrayCallBacks: u8;
    fn CFRelease(o: Object);
    fn CFStringCreateWithBytes(
        a: Object,
        b: *const u8,
        n: isize,
        encoding: u32,
        external: u8,
    ) -> Object;
    fn CFArrayCreate(a: Object, v: *const Object, n: isize, callbacks: *const u8) -> Object;
}
#[link(name = "CoreServices", kind = "framework")]
unsafe extern "C" {
    fn FSEventStreamCreate(
        a: Object,
        cb: Callback,
        context: *mut usize,
        paths: Object,
        since: u64,
        latency: f64,
        flags: u32,
    ) -> Object;
    fn FSEventStreamSetDispatchQueue(stream: Object, queue: Object);
    fn FSEventStreamStart(stream: Object) -> u8;
    fn FSEventStreamStop(stream: Object);
    fn FSEventStreamInvalidate(stream: Object);
    fn FSEventStreamRelease(stream: Object);
}
unsafe extern "C" {
    fn dispatch_queue_create(label: *const c_char, attr: Object) -> Object;
    fn dispatch_sync_f(queue: Object, context: Object, work: extern "C" fn(Object));
    fn dispatch_release(queue: Object);
}
struct Inbox {
    tx: UnixDatagram,
    events: Mutex<VecDeque<(PathBuf, u32)>>,
}
extern "C" fn barrier(_: Object) {}
// FSEvents supplies n live paths and flags and the inbox of this stream.
unsafe extern "C" fn receive(
    _: Object,
    context: Object,
    n: usize,
    paths: *const *const c_char,
    flags: *const u32,
    _: *const u64,
) {
    // SAFETY: the dispatch queue drains before the boxed inbox is freed. FileEvents without UseCFTypes returns n C strings.
    if paths.is_null() || flags.is_null() || n > isize::MAX as usize / size_of::<Object>() {
        return;
    }
    let _ = std::panic::catch_unwind(|| {
        let Some(inbox) = (unsafe { context.cast::<Inbox>().as_ref() }) else {
            return;
        };
        let paths = unsafe { std::slice::from_raw_parts(paths, n) };
        let flags = unsafe { std::slice::from_raw_parts(flags, n) };
        let mut events = inbox.events.lock().unwrap_or_else(|e| e.into_inner());
        for (&p, &flag) in paths.iter().zip(flags) {
            if !p.is_null() {
                let path = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
                events.push_back((path.into(), flag));
            }
        }
        let _ = inbox.tx.send(&[1]);
    });
}
struct Cf(NonNull<c_void>);
impl Drop for Cf {
    fn drop(&mut self) {
        // Each successful Create gives us one Core Foundation retain.
        unsafe { CFRelease(self.0.as_ptr()) }
    }
}
fn watch_paths(path: &[u8]) -> io::Result<Cf> {
    // CF copies these UTF-8 bytes and retains its string in the array.
    let raw = unsafe {
        CFStringCreateWithBytes(
            null_mut(),
            path.as_ptr(),
            path.len() as isize,
            0x08000100,
            0,
        )
    };
    let name = Cf(NonNull::new(raw).ok_or_else(|| io::Error::other("EINVAL: Invalid watch path"))?);
    let a = unsafe {
        CFArrayCreate(
            null_mut(),
            &name.0.as_ptr(),
            1,
            &raw const kCFTypeArrayCallBacks,
        )
    };
    NonNull::new(a)
        .map(Cf)
        .ok_or_else(|| io::Error::other("ENOMEM: Cannot allocate watch paths"))
}
struct Stream {
    raw: NonNull<c_void>,
    started: bool,
}
impl Drop for Stream {
    fn drop(&mut self) {
        // Only started streams need Stop. Invalidate before dropping the queue.
        let p = self.raw.as_ptr();
        if self.started {
            unsafe { FSEventStreamStop(p) }
        }
        unsafe { FSEventStreamInvalidate(p) };
        unsafe { FSEventStreamRelease(p) };
    }
}
struct Queue(NonNull<c_void>);
impl Drop for Queue {
    fn drop(&mut self) {
        // Drain callbacks on this serial queue before the inbox is freed.
        unsafe { dispatch_sync_f(self.0.as_ptr(), null_mut(), barrier) };
        unsafe { dispatch_release(self.0.as_ptr()) };
    }
}
struct Folder {
    // Rust drops fields in order, including after a failed start.
    _stream: Stream,
    _queue: Queue,
    inbox: Box<Inbox>,
    rx: UnixDatagram,
    root: PathBuf,
    recursive: bool,
}
impl Folder {
    fn open(root: PathBuf, recursive: bool) -> io::Result<Self> {
        let (rx, tx) = UnixDatagram::pair()?;
        tx.set_nonblocking(true)?;
        rx.set_nonblocking(true)?;
        let inbox = Box::new(Inbox {
            tx,
            events: Mutex::default(),
        });
        let paths = watch_paths(root.as_os_str().as_encoded_bytes())?;
        // FSEvents copies the five context fields and borrows the stable boxed inbox.
        let mut context = [0, std::ptr::from_ref(&*inbox) as usize, 0, 0, 0];
        let raw = unsafe {
            FSEventStreamCreate(
                null_mut(),
                receive,
                context.as_mut_ptr(),
                paths.0.as_ptr(),
                u64::MAX,
                0.01,
                0x16,
            )
        };
        let stream = Stream {
            raw: NonNull::new(raw)
                .ok_or_else(|| io::Error::other("EIO: Cannot create FSEvents stream"))?,
            started: false,
        };
        // The default queue is serial. Folder owns both handles before callbacks can start.
        let q = unsafe { dispatch_queue_create(c"node-rust.watch".as_ptr(), null_mut()) };
        let queue = Queue(
            NonNull::new(q).ok_or_else(|| io::Error::other("ENOMEM: Cannot create watch queue"))?,
        );
        let mut folder = Self {
            _stream: stream,
            _queue: queue,
            inbox,
            rx,
            root,
            recursive,
        };
        unsafe { FSEventStreamSetDispatchQueue(raw, q) };
        if unsafe { FSEventStreamStart(raw) } == 0 {
            return Err(io::Error::other("EIO: Cannot start FSEvents stream"));
        }
        folder._stream.started = true;
        Ok(folder)
    }
    fn next(&self) -> io::Result<Option<(String, u32)>> {
        let mut events = self.inbox.events.lock().unwrap_or_else(|e| e.into_inner());
        while self.rx.recv(&mut [0]).is_ok() {}
        while let Some((p, flags)) = events.pop_front() {
            if flags & 7 != 0 {
                return Err(io::Error::other(
                    "ERR_FS_WATCHER_QUEUE_OVERFLOW: File watch queue overflow",
                ));
            }
            let Ok(rel) = p.strip_prefix(&self.root) else {
                continue;
            };
            if !self.recursive && rel.components().count() > 1 {
                continue;
            }
            if flags & 0xff20 != 0 {
                return Ok(Some((rel.to_string_lossy().into_owned(), flags)));
            }
        }
        Ok(None)
    }
}
struct Single {
    queue: OwnedFd,
    _file: File,
    basename: String,
}
impl Single {
    fn open(path: &str, basename: &str) -> io::Result<Self> {
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_EVTONLY | libc::O_CLOEXEC)
            .open(path)?;
        let queue = rustix::event::kqueue::kqueue()?;
        let q = queue.as_raw_fd();
        let change = libc::kevent {
            ident: file.as_raw_fd() as _,
            filter: libc::EVFILT_VNODE,
            flags: libc::EV_ADD | libc::EV_CLEAR,
            fflags: 0x7f,
            data: 0,
            udata: null_mut(),
        };
        // One live change record. No result buffer is requested.
        if unsafe { libc::kevent(q, &change, 1, null_mut(), 0, null()) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            queue,
            _file: file,
            basename: basename.into(),
        })
    }
    fn next(&self) -> io::Result<Option<(String, u32)>> {
        let mut event = std::mem::MaybeUninit::uninit();
        let zero = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        // SAFETY: one event slot, read only after kevent reports delivery.
        let count = unsafe {
            libc::kevent(
                self.queue.as_raw_fd(),
                null(),
                0,
                event.as_mut_ptr(),
                1,
                &zero,
            )
        };
        if count < 0 {
            return Err(io::Error::last_os_error());
        }
        if count == 0 {
            return Ok(None);
        }
        let event = unsafe { event.assume_init() };
        if event.flags & libc::EV_ERROR != 0 {
            return Err(io::Error::from_raw_os_error(event.data as i32));
        }
        Ok(Some((
            self.basename.clone(),
            if event.fflags & 0x61 != 0 {
                0x100
            } else {
                0x400
            },
        )))
    }
}
enum Source {
    File(Single),
    Directory(Folder),
}
pub(super) struct Watch {
    source: Source,
    pub name: String,
    again: Option<String>,
}
impl Watch {
    pub fn open(path: &str, basename: &str, recursive: bool) -> io::Result<Self> {
        let source = if Path::new(path).is_dir() {
            Source::Directory(Folder::open(std::fs::canonicalize(path)?, recursive)?)
        } else {
            Source::File(Single::open(path, basename)?)
        };
        Ok(Self {
            source,
            name: String::new(),
            again: None,
        })
    }
    pub fn fd(&self) -> i32 {
        match &self.source {
            Source::File(f) => f.queue.as_raw_fd(),
            Source::Directory(d) => d.rx.as_raw_fd(),
        }
    }
    pub fn next(&mut self) -> io::Result<Option<String>> {
        if let Some(name) = self.again.take() {
            self.name = name;
            return Ok(Some("change".into()));
        }
        let next = match &self.source {
            Source::File(f) => f.next()?,
            Source::Directory(d) => d.next()?,
        };
        let Some((name, flags)) = next else {
            return Ok(None);
        };
        self.name = name;
        if flags & 0xb20 != 0 {
            if flags & 0xf400 != 0 {
                self.again = Some(self.name.clone())
            }
            Ok(Some("rename".into()))
        } else {
            Ok(Some("change".into()))
        }
    }
}
