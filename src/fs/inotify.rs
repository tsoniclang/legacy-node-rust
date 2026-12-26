use std::{cell::RefCell, io, rc::Rc};
use tsonic_runtime::{Failure, wait};
#[cfg(target_os = "linux")]
#[path = "watch_linux.rs"]
mod host;
#[cfg(target_os = "macos")]
#[path = "watch_macos.rs"]
mod host;
#[derive(Clone)]
pub struct NativeWatch(Rc<RefCell<Option<host::Watch>>>);
impl PartialEq for NativeWatch {
    fn eq(&self, b: &Self) -> bool {
        Rc::ptr_eq(&self.0, &b.0)
    }
}
pub fn watchOpen(path: &str, basename: &str, recursive: bool) -> io::Result<NativeWatch> {
    host::Watch::open(path, basename, recursive)
        .map_err(crate::system_errno::symbolic)
        .map(|w| NativeWatch(Rc::new(RefCell::new(Some(w)))))
}
pub fn watchNext(source: &NativeWatch) -> io::Result<Option<String>> {
    match source.0.borrow_mut().as_mut() {
        Some(w) => w.next().map_err(crate::system_errno::symbolic),
        None => Ok(None),
    }
}
pub fn watchName(source: &NativeWatch) -> String {
    source
        .0
        .borrow_mut()
        .as_mut()
        .map(|w| std::mem::take(&mut w.name))
        .unwrap_or_default()
}
/// tsonic:loop
pub fn watchReady(
    source: &NativeWatch,
) -> Result<impl Future<Output = Result<(), Failure>> + use<>, Failure> {
    let fd = source
        .0
        .borrow()
        .as_ref()
        .ok_or_else(|| Failure::new("Watch closed".into(), "watch"))?
        .fd();
    wait::readable(fd)
}
pub fn watchClosed(source: &NativeWatch) -> bool {
    source.0.borrow().is_none()
}
/// tsonic:loop
pub fn watchClose(source: &NativeWatch) {
    source.0.take();
}
impl Drop for host::Watch {
    fn drop(&mut self) {
        let _ = wait::interrupt(self.fd());
    }
}

#[test]
fn descriptor_order_last_watch_handle() {
    wait::finish(async {
        let source = watchOpen(".", "", false).unwrap();
        let pending = watchReady(&source)?;
        drop(source);
        drop(pending);
        Ok(())
    })
    .unwrap();
}
