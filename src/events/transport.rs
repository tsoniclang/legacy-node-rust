use std::time::Duration;
use tsonic_runtime::{Failure, wait};

#[derive(Clone, PartialEq)]
pub struct NativeTurn(wait::Timer);

/// tsonic:loop
pub fn nativeTurn(handler: impl FnMut() -> Result<(), Failure> + 'static) -> NativeTurn {
    NativeTurn(wait::program_turn(handler))
}
/// tsonic:loop
pub fn nativeRefresh(turn: &NativeTurn) {
    turn.0.refresh(Duration::ZERO);
}
pub fn nativeCancel(turn: &NativeTurn) {
    turn.0.cancel();
}
/// tsonic:loop
pub fn uncaught(error: &Failure) {
    tsonic_runtime::start::unhandled(error.clone())
}
