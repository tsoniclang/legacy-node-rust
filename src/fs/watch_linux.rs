use std::{
    collections::HashMap,
    ffi::{CString, OsStr},
    fs, io,
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::ffi::OsStrExt,
    },
    path::{Path, PathBuf},
};
const NEW: u32 = libc::IN_CREATE | libc::IN_MOVED_TO;
const GONE: u32 = libc::IN_DELETE | libc::IN_MOVED_FROM;
const CHANGE: u32 = libc::IN_MODIFY | libc::IN_ATTRIB;
pub(super) struct Watch {
    descriptor: OwnedFd,
    root: PathBuf,
    paths: HashMap<i32, PathBuf>,
    recursive: bool,
    buffer: Vec<u8>,
    at: usize,
    end: usize,
    pub name: String,
}
impl Watch {
    pub fn fd(&self) -> i32 {
        self.descriptor.as_raw_fd()
    }
    pub fn open(path: &str, basename: &str, recursive: bool) -> io::Result<Self> {
        let dir = fs::metadata(path)?.is_dir();
        // SAFETY: init returns a new descriptor, exclusively transferred to OwnedFd on success.
        let descriptor = unsafe {
            let fd = libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC);
            if fd < 0 {
                return Err(io::Error::last_os_error());
            }
            OwnedFd::from_raw_fd(fd)
        };
        let mut w = Self {
            descriptor,
            root: path.into(),
            paths: HashMap::new(),
            recursive: recursive && dir,
            buffer: vec![0; 16384],
            at: 0,
            end: 0,
            name: String::new(),
        };
        w.add(
            Path::new(path),
            Path::new(if dir { "" } else { basename }),
            false,
        )?;
        Ok(w)
    }
    fn add(&mut self, path: &Path, relative: &Path, child: bool) -> io::Result<()> {
        let mut pending = vec![(path.to_owned(), relative.to_owned(), child)];
        while let Some((path, relative, child)) = pending.pop() {
            let name = CString::new(path.as_os_str().as_bytes())?;
            let flags = NEW
                | GONE
                | CHANGE
                | libc::IN_DELETE_SELF
                | libc::IN_MOVE_SELF
                | if child {
                    libc::IN_ONLYDIR | libc::IN_DONT_FOLLOW
                } else {
                    0
                };
            // SAFETY: descriptor is live and name is a terminated path.
            let id = unsafe { libc::inotify_add_watch(self.fd(), name.as_ptr(), flags) };
            if id < 0 {
                let e = io::Error::last_os_error();
                if child && gone(&e) {
                    continue;
                }
                return Err(e);
            }
            if self.paths.insert(id, relative.clone()).is_some() || !self.recursive {
                continue;
            }
            let entries = match fs::read_dir(path) {
                Err(e) if child && gone(&e) => continue,
                result => result?,
            };
            for entry in entries {
                let e = match entry {
                    Err(e) if gone(&e) => continue,
                    r => r?,
                };
                let kind = match e.file_type() {
                    Err(e) if gone(&e) => continue,
                    r => r?,
                };
                if kind.is_dir() {
                    pending.push((e.path(), relative.join(e.file_name()), true))
                }
            }
        }
        Ok(())
    }
    fn fill(&mut self) -> io::Result<bool> {
        loop {
            // SAFETY: this exclusive buffer has exactly the supplied capacity.
            let n = unsafe {
                libc::read(
                    self.fd(),
                    self.buffer.as_mut_ptr().cast(),
                    self.buffer.len(),
                )
            };
            if n > 0 {
                self.at = 0;
                self.end = n as usize;
                return Ok(true);
            }
            if n == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            let e = io::Error::last_os_error();
            match e.kind() {
                io::ErrorKind::WouldBlock => return Ok(false),
                io::ErrorKind::Interrupted => continue,
                _ => return Err(e),
            }
        }
    }
    fn remove(&mut self, path: &Path) {
        let fd = self.fd();
        self.paths.retain(|&id, p| {
            if !p.starts_with(path) {
                return true;
            }
            // SAFETY: removing a watch only uses integer identifiers.
            unsafe {
                libc::inotify_rm_watch(fd, id);
            }
            false
        })
    }
    pub fn next(&mut self) -> io::Result<Option<String>> {
        loop {
            if self.at == self.end && !self.fill()? {
                return Ok(None);
            }
            let b = &self.buffer[self.at..self.end];
            let word = |i: usize| u32::from_ne_bytes(b[i..i + 4].try_into().unwrap());
            let id = word(0) as i32;
            let mask = word(4);
            let n = word(12) as usize;
            self.at += 16 + n;
            if mask & libc::IN_Q_OVERFLOW != 0 {
                return Err(io::Error::other(
                    "ERR_FS_WATCHER_QUEUE_OVERFLOW: File watch queue overflow",
                ));
            }
            if mask & libc::IN_IGNORED != 0 {
                self.paths.remove(&id);
                continue;
            }
            let Some(prefix) = self.paths.get(&id) else {
                continue;
            };
            let name = OsStr::from_bytes(b[16..16 + n].split(|&x| x == 0).next().unwrap());
            let relative = if name.is_empty() {
                prefix.clone()
            } else {
                prefix.join(name)
            };
            if self.recursive && mask & libc::IN_ISDIR != 0 {
                if mask & NEW != 0 {
                    self.add(&self.root.join(&relative), &relative, true)?
                }
                if mask & GONE != 0 {
                    self.remove(&relative)
                }
            }
            self.name = relative.to_string_lossy().into_owned();
            return Ok(Some(
                if mask & CHANGE != 0 {
                    "change"
                } else {
                    "rename"
                }
                .into(),
            ));
        }
    }
}
fn gone(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
    )
}
