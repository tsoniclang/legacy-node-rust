use crate::network_context::NativeContext;

#[derive(Clone, PartialEq)]
pub struct SecureContext(NativeContext);
impl SecureContext {
    pub fn new(context: NativeContext) -> Self {
        Self(context)
    }
}
pub fn prepared(c: &SecureContext) -> NativeContext {
    c.0.clone()
}
