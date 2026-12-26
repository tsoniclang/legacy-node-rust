use crate::events_registry::{Kind, Owner, notices};
use std::{cell::RefCell, collections::VecDeque, io::Write, time::Duration};
use tsonic_runtime::{Failure, wait};
struct Warning {
    message: String,
    name: String,
    code: Option<String>,
    detail: Option<String>,
}
thread_local! {static QUEUE:RefCell<VecDeque<Warning>>=RefCell::default();}
/// tsonic:loop
pub fn reportWarning(
    _owner: &Owner,
    message: String,
    name: String,
    code: Option<String>,
    detail: Option<String>,
) {
    let start = QUEUE.with_borrow_mut(|q| {
        q.push_back(Warning {
            message,
            name,
            code,
            detail,
        });
        q.len() == 1
    });
    if start {
        wait::program_timer(Duration::ZERO, || {
            flush()?;
            Ok(None)
        });
    }
}
pub(crate) fn flush() -> Result<(), Failure> {
    while let Some(w) = QUEUE.with_borrow_mut(VecDeque::pop_front) {
        let prefix = w
            .code
            .as_ref()
            .map(|c| format!("[{c}] "))
            .unwrap_or_default();
        let extra = w
            .detail
            .as_ref()
            .map(|s| format!("\n{s}"))
            .unwrap_or_default();
        writeln!(
            std::io::stderr(),
            "(node:{}) {prefix}{}: {}{extra}",
            std::process::id(),
            w.name,
            w.message
        )
        .map_err(|e| tsonic_runtime::fault::from_native(e, "node:process"))?;
        notices(Kind::Warning, &w.message, &w.name, w.code, w.detail)
            .map(|_| ())
            .or_else(crate::events_registry::caught)?;
    }
    Ok(())
}
