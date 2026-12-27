use std::rc::Rc;
#[derive(Clone)]
pub struct ICU(Rc<()>);
impl PartialEq for ICU {
    fn eq(&self, b: &Self) -> bool {
        Rc::ptr_eq(&self.0, &b.0)
    }
}
thread_local! {static SERVICE:ICU=ICU(Rc::new(()));}
pub fn common() -> ICU {
    SERVICE.with(Clone::clone)
}
#[derive(Clone)]
pub struct NativeIntl(ICU);
impl PartialEq for NativeIntl {
    fn eq(&self, b: &Self) -> bool {
        self.0 == b.0
    }
}
pub fn intl() -> NativeIntl {
    NativeIntl(common())
}
