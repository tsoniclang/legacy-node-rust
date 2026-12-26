use crate::timers_handles::NativeTimer;
#[derive(Clone, PartialEq)]
pub struct TimeoutHandle(pub(crate) NativeTimer);
#[derive(Clone, PartialEq)]
pub struct ImmediateHandle(pub(crate) NativeTimer);
