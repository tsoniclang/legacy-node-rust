use std::{
    collections::VecDeque,
    ffi::{CStr, c_char, c_void},
    fs::{File, OpenOptions},
    io,
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::{fs::OpenOptionsExt, net::UnixDatagram},
    },
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    sync::Mutex,
};

type Object = *mut c_void;
type Callback = extern "C" fn(Object, Object, usize, *const *const c_char, *const u32, *const u64);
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
extern "C" fn receive(
    _: Object,
    context: Object,
    n: usize,
    paths: *const *const c_char,
    flags: *const u32,
    _: *const u64,
) {
    // SAFETY: the dispatch queue drains before the boxed inbox is freed. FileEvents without UseCFTypes returns n C strings.
    unsafe {
        let inbox = &*context.cast::<Inbox>();
        let mut events = inbox.events.lock().unwrap_or_else(|e| e.into_inner());
        for i in 0..n {
            let path = CStr::from_ptr(*paths.add(i)).to_string_lossy().into_owned();
            events.push_back((path.into(), *flags.add(i)));
        }
        let _ = inbox.tx.send(&[1]);
    }
}
struct Folder {
    stream: Object,
    queue: Object,
    inbox: Box<Inbox>,
    rx: UnixDatagram,
    root: PathBuf,
    recursive: bool,
    started: bool,
}
impl Drop for Folder {
    fn drop(&mut self) {
        // SAFETY: only initialized resources are released. The barrier waits for callbacks still using inbox.
        unsafe {
            if !self.stream.is_null() {
                if self.started {
                    FSEventStreamStop(self.stream)
                }
                FSEventStreamInvalidate(self.stream);
                FSEventStreamRelease(self.stream);
            }
            if !self.queue.is_null() {
                dispatch_sync_f(self.queue, null_mut(), barrier);
                dispatch_release(self.queue)
            }
        }
    }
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
        let mut f = Self {
            stream: null_mut(),
            queue: null_mut(),
            inbox,
            rx,
            root,
            recursive,
            started: false,
        };
        f.start()?;
        Ok(f)
    }

    fn start(&mut self) -> io::Result<()> {
        let path = self.root.as_os_str().as_encoded_bytes();
        // SAFETY: CF copies path and retains its string in the array. FSEvents copies the five context fields and borrows the stable boxed inbox.
        unsafe {
            let s = CFStringCreateWithBytes(
                null_mut(),
                path.as_ptr(),
                path.len() as isize,
                0x08000100,
                0,
            );
            if s.is_null() {
                return Err(io::Error::other("EINVAL: Invalid watch path"));
            }
            let paths = CFArrayCreate(null_mut(), &s, 1, &raw const kCFTypeArrayCallBacks);
            CFRelease(s);
            if paths.is_null() {
                return Err(io::Error::other("ENOMEM: Cannot allocate watch paths"));
            }
            let mut context = [0, std::ptr::from_ref(&*self.inbox) as usize, 0, 0, 0];
            self.stream = FSEventStreamCreate(
                null_mut(),
                receive,
                context.as_mut_ptr(),
                paths,
                u64::MAX,
                0.01,
                0x16,
            );
            CFRelease(paths);
            if self.stream.is_null() {
                return Err(io::Error::other("EIO: Cannot create FSEvents stream"));
            }
            self.queue = dispatch_queue_create(c"node-rust.watch".as_ptr(), null_mut());
            if self.queue.is_null() {
                return Err(io::Error::other("ENOMEM: Cannot create watch queue"));
            }
            FSEventStreamSetDispatchQueue(self.stream, self.queue);
            if FSEventStreamStart(self.stream) == 0 {
                return Err(io::Error::other("EIO: Cannot start FSEvents stream"));
            }
            self.started = true;
        }
        Ok(())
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
        // SAFETY: a new descriptor is owned on success. The single change record lives for the call.
        unsafe {
            let q = libc::kqueue();
            if q < 0 {
                return Err(io::Error::last_os_error());
            }
            let queue = OwnedFd::from_raw_fd(q);
            let mut change: libc::kevent = std::mem::zeroed();
            change.ident = file.as_raw_fd() as _;
            change.filter = libc::EVFILT_VNODE;
            change.flags = libc::EV_ADD | libc::EV_CLEAR;
            change.fflags = 0x7f;
            if libc::kevent(q, &change, 1, null_mut(), 0, null()) < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(Self {
                queue,
                _file: file,
                basename: basename.into(),
            })
        }
    }
    fn next(&self) -> io::Result<Option<(String, u32)>> {
        let mut event = std::mem::MaybeUninit::uninit();
        let zero = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        // SAFETY: one event slot, read only after kevent reports delivery.
        unsafe {
            let count = libc::kevent(
                self.queue.as_raw_fd(),
                null(),
                0,
                event.as_mut_ptr(),
                1,
                &zero,
            );
            if count < 0 {
                return Err(io::Error::last_os_error());
            }
            if count == 0 {
                return Ok(None);
            }
            let event = event.assume_init();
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
