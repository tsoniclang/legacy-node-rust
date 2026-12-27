use std::{cell::RefCell, rc::Rc};
use tsonic_runtime::Text;
#[derive(Clone)]
pub struct URLSearchParamsHandle(Rc<RefCell<(Vec<Text>, bool)>>);
impl URLSearchParamsHandle {
    pub fn new(entries: Vec<Text>) -> Self {
        Self(Rc::new(RefCell::new((entries, false))))
    }
    pub fn count(&self) -> u32 {
        (self.0.borrow().0.len() / 2) as u32
    }
    pub fn name(&self, index: u32) -> Text {
        self.0.borrow().0[index as usize * 2].clone()
    }
    pub fn value(&self, index: u32) -> Text {
        self.0.borrow().0[index as usize * 2 + 1].clone()
    }
    pub fn append(&self, name: &Text, value: &Text) {
        let mut p = self.0.borrow_mut();
        p.0.extend([name.clone(), value.clone()]);
        p.1 = true
    }
    pub fn replace(&self, entries: Vec<Text>, changed: bool) {
        self.0.replace((entries, changed));
    }
    pub fn changed(&self) -> bool {
        self.0.borrow().1
    }
}
pub struct Authority {
    scheme: Text,
    username: Text,
    password: Text,
    host: Option<Text>,
    port: Option<i32>,
}
impl Authority {
    pub fn new(
        scheme: &Text,
        username: &Text,
        password: &Text,
        host: Option<Text>,
        port: Option<i32>,
    ) -> Self {
        Self {
            scheme: scheme.clone(),
            username: username.clone(),
            password: password.clone(),
            host,
            port,
        }
    }
}
pub struct Location {
    path: Text,
    opaque: bool,
    query: Option<Text>,
    fragment: Option<Text>,
    entries: Vec<Text>,
}
impl Location {
    pub fn new(
        path: Text,
        opaque: bool,
        query: Option<Text>,
        fragment: Option<Text>,
        entries: Vec<Text>,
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
struct Url {
    a: Authority,
    l: Location,
    params: Option<URLSearchParamsHandle>,
}
#[derive(Clone)]
pub struct URLHandle(Rc<RefCell<Url>>);
impl PartialEq for URLHandle {
    fn eq(&self, b: &Self) -> bool {
        Rc::ptr_eq(&self.0, &b.0)
    }
}
impl URLHandle {
    pub fn new() -> Self {
        let empty = Text::literal("");
        Self(Rc::new(RefCell::new(Url {
            a: Authority::new(&empty, &empty, &empty, None, None),
            l: Location::new(empty, false, None, None, Vec::new()),
            params: None,
        })))
    }
    pub fn scheme(&self) -> Text {
        self.0.borrow().a.scheme.clone()
    }
    pub fn username(&self) -> Text {
        self.0.borrow().a.username.clone()
    }
    pub fn password(&self) -> Text {
        self.0.borrow().a.password.clone()
    }
    pub fn host(&self) -> Option<Text> {
        self.0.borrow().a.host.clone()
    }
    pub fn port(&self) -> Option<i32> {
        self.0.borrow().a.port
    }
    pub fn path(&self) -> Text {
        self.0.borrow().l.path.clone()
    }
    pub fn opaque(&self) -> bool {
        self.0.borrow().l.opaque
    }
    pub fn query(&self) -> Option<Text> {
        self.0.borrow().l.query.clone()
    }
    pub fn fragment(&self) -> Option<Text> {
        self.0.borrow().l.fragment.clone()
    }
    pub fn parameters(&self) -> Option<URLSearchParamsHandle> {
        self.0.borrow().params.clone()
    }
    pub fn attach(&self, entries: Vec<Text>) -> URLSearchParamsHandle {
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
    pub fn setPath(&self, path: Text) {
        self.0.borrow_mut().l.path = path
    }
    pub fn setQuery(&self, query: Option<Text>, entries: Vec<Text>) {
        let mut u = self.0.borrow_mut();
        u.l.query = query;
        if let Some(p) = &u.params {
            p.replace(entries, false)
        }
    }
    pub fn setFragment(&self, fragment: Option<Text>) {
        self.0.borrow_mut().l.fragment = fragment
    }
}
