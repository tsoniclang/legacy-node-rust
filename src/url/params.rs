use std::{cell::RefCell, rc::Rc};
#[derive(Clone)]
pub struct URLSearchParamsHandle(Rc<RefCell<(Vec<String>, bool)>>);
impl URLSearchParamsHandle {
    pub fn new(entries: Vec<String>) -> Self {
        Self(Rc::new(RefCell::new((entries, false))))
    }
    pub fn count(&self) -> u32 {
        (self.0.borrow().0.len() / 2) as u32
    }
    pub fn name(&self, index: u32) -> String {
        self.0.borrow().0[index as usize * 2].clone()
    }
    pub fn value(&self, index: u32) -> String {
        self.0.borrow().0[index as usize * 2 + 1].clone()
    }
    pub fn append(&self, name: &str, value: &str) {
        let mut p = self.0.borrow_mut();
        p.0.extend([name.into(), value.into()]);
        p.1 = true
    }
    pub fn replace(&self, entries: Vec<String>, changed: bool) {
        self.0.replace((entries, changed));
    }
    pub fn changed(&self) -> bool {
        self.0.borrow().1
    }
}
#[derive(Default)]
pub struct Authority {
    scheme: String,
    username: String,
    password: String,
    host: Option<String>,
    port: Option<i32>,
}
impl Authority {
    pub fn new(
        scheme: &str,
        username: &str,
        password: &str,
        host: Option<String>,
        port: Option<i32>,
    ) -> Self {
        Self {
            scheme: scheme.into(),
            username: username.into(),
            password: password.into(),
            host,
            port,
        }
    }
}
#[derive(Default)]
pub struct Location {
    path: String,
    opaque: bool,
    query: Option<String>,
    fragment: Option<String>,
    entries: Vec<String>,
}
impl Location {
    pub fn new(
        path: String,
        opaque: bool,
        query: Option<String>,
        fragment: Option<String>,
        entries: Vec<String>,
    ) -> Self {
        Self {
            path,
            opaque,
            query,
            fragment,
            entries,
        }
    }
}
#[derive(Default)]
struct Url {
    a: Authority,
    l: Location,
    params: Option<URLSearchParamsHandle>,
}
#[derive(Clone, Default)]
pub struct URLHandle(Rc<RefCell<Url>>);
impl PartialEq for URLHandle {
    fn eq(&self, b: &Self) -> bool {
        Rc::ptr_eq(&self.0, &b.0)
    }
}
impl URLHandle {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn scheme(&self) -> String {
        self.0.borrow().a.scheme.clone()
    }
    pub fn username(&self) -> String {
        self.0.borrow().a.username.clone()
    }
    pub fn password(&self) -> String {
        self.0.borrow().a.password.clone()
    }
    pub fn host(&self) -> Option<String> {
        self.0.borrow().a.host.clone()
    }
    pub fn port(&self) -> Option<i32> {
        self.0.borrow().a.port
    }
    pub fn path(&self) -> String {
        self.0.borrow().l.path.clone()
    }
    pub fn opaque(&self) -> bool {
        self.0.borrow().l.opaque
    }
    pub fn query(&self) -> Option<String> {
        self.0.borrow().l.query.clone()
    }
    pub fn fragment(&self) -> Option<String> {
        self.0.borrow().l.fragment.clone()
    }
    pub fn parameters(&self) -> Option<URLSearchParamsHandle> {
        self.0.borrow().params.clone()
    }
    pub fn attach(&self, entries: Vec<String>) -> URLSearchParamsHandle {
        let p = URLSearchParamsHandle::new(entries);
        self.0.borrow_mut().params = Some(p.clone());
        p
    }
    pub fn replace(&self, origin: Authority, mut location: Location) {
        let mut u = self.0.borrow_mut();
        u.a = origin;
        let entries = std::mem::take(&mut location.entries);
        if let Some(p) = &u.params {
            p.replace(entries, false)
        }
        u.l = location
    }
    pub fn setAuthority(&self, origin: Authority) {
        self.0.borrow_mut().a = origin
    }
    pub fn setPath(&self, path: String) {
        self.0.borrow_mut().l.path = path
    }
    pub fn setQuery(&self, query: Option<String>, entries: Vec<String>) {
        let mut u = self.0.borrow_mut();
        u.l.query = query;
        if let Some(p) = &u.params {
            p.replace(entries, false)
        }
    }
    pub fn setFragment(&self, fragment: Option<String>) {
        self.0.borrow_mut().l.fragment = fragment
    }
}
