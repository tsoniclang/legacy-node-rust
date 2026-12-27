use std::cell::Cell;
thread_local! {static MARKS:[Cell<u32>;2]=[Cell::new(65536),Cell::new(16)];}
pub fn hostGetDefaultHighWaterMark(objectMode: bool) -> u32 {
    MARKS.with(|m| m[objectMode as usize].get())
}
pub fn hostSetDefaultHighWaterMark(objectMode: bool, value: u32) {
    MARKS.with(|m| m[objectMode as usize].set(value))
}
