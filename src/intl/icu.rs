use std::rc::Rc;
#[derive(Clone)]
pub struct ICU(Rc<idna::uts46::Uts46>);
impl PartialEq for ICU {
    fn eq(&self, b: &Self) -> bool {
        Rc::ptr_eq(&self.0, &b.0)
    }
}
impl ICU {
    pub(crate) fn domains(&self) -> &idna::uts46::Uts46 {
        &self.0
    }
}
thread_local! {static SERVICE:ICU=ICU(Rc::new(idna::uts46::Uts46::new()));}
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
