use std::cell::Cell;

thread_local! {
    static AUTOMATIC: Cell<bool> = const { Cell::new(true) };
    static LIMIT: Cell<Option<u32>> = const { Cell::new(None) };
}
pub fn defaultFamily() -> bool {
    AUTOMATIC.get()
}
pub fn selectFamily(automatic: bool) {
    AUTOMATIC.set(automatic);
}
pub fn defaultLimit() -> Option<u32> {
    LIMIT.get()
}
pub fn setLimit(limit: u32) {
    LIMIT.set(Some(limit));
}
