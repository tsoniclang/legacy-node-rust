use std::{
    cell::RefCell,
    fs::{File, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::{FileExt, MetadataExt, OpenOptionsExt},
    sync::Arc,
};
pub(crate) async fn job<T: Send + 'static>(
    f: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> io::Result<T> {
    tsonic_runtime::wait::work(f)
        .map_err(|e| io::Error::other(e.to_string()))?
        .await
        .map_err(crate::system_errno::symbolic)
}
pub(crate) fn open_file(path: &str, flags: &str, mode: u32) -> io::Result<File> {
    let (read, write, append, exclusive, sync) = match flags {
        "r" | "r+" | "rs" | "sr" | "rs+" | "sr+" => {
            (true, flags.contains('+'), false, false, flags.contains('s'))
        }
        "w" | "w+" | "wx" | "wx+" | "xw" | "xw+" => {
            (flags.contains('+'), true, false, flags.contains('x'), false)
        }
        "a" | "a+" | "ax" | "ax+" | "xa" | "xa+" | "as" | "as+" | "sa" | "sa+" => (
            flags.contains('+'),
            true,
            true,
            flags.contains('x'),
            flags.contains('s'),
        ),
        _ => {
            return Err(io::Error::other(format!(
                "ERR_INVALID_ARG_VALUE: Invalid flags {flags}"
            )));
        }
    };
    let mut options = OpenOptions::new();
    options
        .mode(mode)
        .read(read)
        .write(write)
        .append(append)
        .create(append || flags.contains('w'))
        .create_new(exclusive)
        .truncate(flags.contains('w'));
    if sync {
        options.custom_flags(libc::O_SYNC);
    }
    options
        .open(path)
        .map_err(|e| crate::fs::problem("open", path, e))
}
pub(crate) fn read_at(
    mut file: &File,
    position: Option<i64>,
    data: &mut [u8],
) -> io::Result<usize> {
    match position {
        Some(p) => file.read_at(data, p as u64),
        None => file.read(data),
    }
    .map_err(crate::system_errno::symbolic)
}
pub(crate) fn write_at(mut file: &File, position: Option<i64>, data: &[u8]) -> io::Result<usize> {
    match position {
        Some(p) => file.write_at(data, p as u64),
        None => file.write(data),
    }
    .map_err(crate::system_errno::symbolic)
}
use std::{
    os::fd::IntoRawFd,
    sync::Mutex,
    task::{Poll, Waker},
};
#[derive(Default)]
struct Completion {
    result: Option<i32>,
    waiters: Vec<Waker>,
}
type Closed = Arc<Mutex<Completion>>;
struct Open {
    file: Option<File>,
    closed: Closed,
}
impl std::ops::Deref for Open {
    type Target = File;
    fn deref(&self) -> &File {
        self.file
            .as_ref()
            .expect("file stays open until the final reference drops")
    }
}
impl Drop for Open {
    fn drop(&mut self) {
        let Some(file) = self.file.take() else { return };
        // SAFETY: into_raw_fd transfers sole ownership. Close exactly once, including on EINTR.
        let rc = unsafe { libc::close(file.into_raw_fd()) };
        let code = if rc == 0 {
            0
        } else {
            io::Error::last_os_error()
                .raw_os_error()
                .unwrap_or(libc::EIO)
        };
        let mut state = self.closed.lock().unwrap_or_else(|e| e.into_inner());
        state.result = Some(code);
        let waiters = std::mem::take(&mut state.waiters);
        drop(state);
        for w in waiters {
            w.wake()
        }
    }
}
fn status(code: i32) -> io::Result<()> {
    if code == 0 {
        Ok(())
    } else {
        Err(crate::system_errno::symbolic(io::Error::from_raw_os_error(
            code,
        )))
    }
}
pub struct FileHandleHandle(RefCell<Option<Arc<Open>>>, Closed);
impl FileHandleHandle {
    pub fn open(path: &str, flags: &str, hasMode: bool, mode: u32) -> io::Result<Self> {
        open_file(path, flags, if hasMode { mode } else { 0o666 }).map(|file| {
            let closed = Closed::default();
            let open = Open {
                file: Some(file),
                closed: closed.clone(),
            };
            Self(RefCell::new(Some(Arc::new(open))), closed)
        })
    }
    pub fn openTask(
        path: &str,
        flags: &str,
        hasMode: bool,
        mode: u32,
    ) -> impl Future<Output = io::Result<Self>> + use<> {
        let (path, flags) = (path.to_owned(), flags.to_owned());
        job(move || Self::open(&path, &flags, hasMode, mode))
    }
    fn file(&self) -> io::Result<Arc<Open>> {
        self.0
            .borrow()
            .clone()
            .ok_or_else(|| io::Error::other("EBADF: file closed"))
    }
    pub fn isClosed(&self) -> bool {
        self.0.borrow().is_none()
    }
    pub fn read(&self, position: Option<i64>, buffer: &mut [u8]) -> io::Result<u32> {
        Ok(read_at(&*self.file()?, position, buffer)? as u32)
    }
    pub fn readAsync(
        &self,
        position: Option<i64>,
        length: u32,
    ) -> impl Future<Output = io::Result<Vec<u8>>> + use<> {
        let f = self.file();
        job(move || {
            let mut data = vec![0; length as usize];
            let n = read_at(&*f?, position, &mut data)?;
            data.truncate(n);
            Ok(data)
        })
    }
    pub fn write(&self, data: &[u8], position: Option<i64>) -> io::Result<u32> {
        Ok(write_at(&*self.file()?, position, data)? as u32)
    }
    pub fn writeAsync(
        &self,
        data: Vec<u8>,
        position: Option<i64>,
    ) -> impl Future<Output = io::Result<u32>> + use<> {
        let f = self.file();
        job(move || Ok(write_at(&*f?, position, &data)? as u32))
    }
    pub fn writeText(&self, data: &str, position: Option<i64>) -> io::Result<u32> {
        self.write(data.as_bytes(), position)
    }
    pub fn writeTextAsync(
        &self,
        data: String,
        position: Option<i64>,
    ) -> impl Future<Output = io::Result<u32>> + use<> {
        self.writeAsync(data.into_bytes(), position)
    }
    pub fn statAsync(&self) -> impl Future<Output = io::Result<[i64; 4]>> + use<> {
        let f = self.file();
        job(move || {
            let m = f?.metadata()?;
            Ok([m.mode() as i64, m.size() as i64, m.mtime(), m.mtime_nsec()])
        })
    }
    pub fn truncateAsync(&self, length: i64) -> impl Future<Output = io::Result<()>> + use<> {
        let f = self.file();
        job(move || f?.set_len(length as u64))
    }
    pub fn syncAsync(&self) -> impl Future<Output = io::Result<()>> + use<> {
        let f = self.file();
        job(move || f?.sync_all())
    }
    pub fn closeSync(&self) -> io::Result<()> {
        let Some(open) = self.0.take() else {
            return Ok(());
        };
        drop(open);
        let state = self.1.lock().unwrap_or_else(|e| e.into_inner());
        status(state.result.unwrap_or(0))
    }
    pub fn closeAsync(&self) -> impl Future<Output = io::Result<()>> + use<> {
        let open = self.0.take();
        let closed = self.1.clone();
        async move {
            if let Some(open) = open {
                job(move || {
                    drop(open);
                    Ok(())
                })
                .await?
            }
            std::future::poll_fn(move |cx| {
                let mut state = closed.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(code) = state.result {
                    return Poll::Ready(status(code));
                }
                if !state.waiters.iter().any(|w| w.will_wake(cx.waker())) {
                    state.waiters.push(cx.waker().clone())
                }
                Poll::Pending
            })
            .await
        }
    }
    pub fn closeQuietly(&self) {
        self.0.take();
    }
}
