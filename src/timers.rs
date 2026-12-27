use crate::{
    timers_handles::NativeTimer,
    timers_tokens::{ImmediateHandle, TimeoutHandle},
};
use tsonic_runtime::Failure;
pub fn setTimeoutNative(
    callback: impl FnMut() -> Result<(), Failure> + 'static,
    delay: u32,
    repeat: bool,
) -> TimeoutHandle {
    TimeoutHandle(NativeTimer::schedule(callback, delay, repeat))
}
pub fn setImmediateNative(
    callback: impl FnMut() -> Result<(), Failure> + 'static,
) -> ImmediateHandle {
    ImmediateHandle(NativeTimer::schedule(callback, 0, false))
}
pub fn clearTimeoutNative(timer: &TimeoutHandle) {
    timer.0.cancel()
}
pub fn clearImmediateNative(timer: &ImmediateHandle) {
    timer.0.cancel()
}
pub fn refreshNativeTimer(timer: &TimeoutHandle) {
    timer.0.refresh()
}
pub fn refTimeoutNative(timer: &TimeoutHandle) {
    timer.0.set_ref(true)
}
pub fn unrefTimeoutNative(timer: &TimeoutHandle) {
    timer.0.set_ref(false)
}
pub fn refImmediateNative(timer: &ImmediateHandle) {
    timer.0.set_ref(true)
}
pub fn unrefImmediateNative(timer: &ImmediateHandle) {
    timer.0.set_ref(false)
}
pub fn hasRefTimeoutNative(timer: &TimeoutHandle) -> bool {
    timer.0.has_ref()
}
pub fn hasRefImmediateNative(timer: &ImmediateHandle) -> bool {
    timer.0.has_ref()
}
pub fn isClosedTimeoutNative(timer: &TimeoutHandle) -> bool {
    timer.0.closed()
}
pub fn isClosedImmediateNative(timer: &ImmediateHandle) -> bool {
    timer.0.closed()
}
