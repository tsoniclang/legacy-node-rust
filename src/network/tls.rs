use crate::network_context::{NativeContext, Policy, validate, version};
use foreign_types::{ForeignType, ForeignTypeRef};
use openssl::{error::ErrorStack, ex_data::Index, ssl::*, x509::X509VerifyResult};
use std::{
    cell::RefCell,
    collections::VecDeque,
    io::{self, Read, Write},
    rc::Rc,
    sync::OnceLock,
};

#[derive(Default)]
struct Hello {
    pause: bool,
    reject: std::sync::atomic::AtomicBool,
    required: bool,
    name: String,
    offered: Vec<u8>,
    protocols: Vec<u8>,
    selection: std::sync::Mutex<Option<(SslContext, Policy, Option<Vec<u8>>)>>,
}
fn slot() -> Index<Ssl, Hello> {
    static INDEX: OnceLock<Index<Ssl, Hello>> = OnceLock::new();
    *INDEX.get_or_init(|| Ssl::new_ex_index().expect("TLS selection index"))
}
fn extension(ssl: &SslRef, kind: u32) -> Result<Vec<u8>, ErrorStack> {
    let mut ptr = std::ptr::null();
    let mut len = 0;
    // Inside the ClientHello callback OpenSSL owns the extension for this call.

    if unsafe { openssl_sys::SSL_client_hello_get0_ext(ssl.as_ptr(), kind, &mut ptr, &mut len) }
        != 1
    {
        return Ok(vec![]);
    }
    if ptr.is_null() || !(2..=65535).contains(&len) {
        return Err(ErrorStack::get());
    }
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
    if u16::from_be_bytes([bytes[0], bytes[1]]) as usize != len - 2 {
        return Err(ErrorStack::get());
    }
    if kind != 0 {
        return Ok(bytes[2..].to_vec());
    }
    if len < 6
        || bytes[2] != 0
        || u16::from_be_bytes([bytes[3], bytes[4]]) as usize != len - 5
        || bytes[5..].iter().any(|b| !b.is_ascii() || *b == 0)
    {
        return Err(ErrorStack::get());
    }
    Ok(bytes[5..].to_vec())
}
fn choose(ssl: &mut SslRef) -> Result<ClientHelloResponse, ErrorStack> {
    let h = ssl.ex_data_mut(slot()).ok_or_else(ErrorStack::get)?;
    if h.reject.load(std::sync::atomic::Ordering::Relaxed) {
        return Err(ErrorStack::get());
    }
    if h.pause {
        h.pause = false;
        let name = extension(ssl, 0)?;
        let offered = extension(ssl, 16)?;
        let h = ssl.ex_data_mut(slot()).unwrap();
        h.name = String::from_utf8_lossy(&name).into_owned();
        h.offered = offered;
        return Ok(ClientHelloResponse::RETRY);
    }
    let choice = h.selection.lock().unwrap().take();
    if let Some((context, p, selection)) = choice {
        // Choosing a certificate by SNI leaves the server's ALPN list intact.
        if let Some(names) = selection {
            h.protocols = names;
            h.required = true;
        }
        ssl.set_ssl_context(&context)?;
        ssl.set_min_proto_version(Some(version(p.min)))?;
        ssl.set_max_proto_version(Some(version(p.max)))?;
        ssl.set_verify_callback(p.verify(), move |ok, _| ok || !p.strict);
    }
    Ok(ClientHelloResponse::SUCCESS)
}
pub(crate) fn callbacks(b: &mut SslContextBuilder) -> io::Result<()> {
    b.set_client_hello_callback(|ssl, _| choose(ssl));
    b.set_alpn_select_callback(|ssl, peer| {
        let h = ssl.ex_data(slot()).ok_or(AlpnError::ALERT_FATAL)?;
        let mut local = h.protocols.as_slice();
        while let Some((&n, rest)) = local.split_first() {
            let (name, remaining) = rest.split_at(n as usize);
            local = remaining;
            let mut input = peer;
            while let Some((&len, tail)) = input.split_first() {
                if len == 0 || len as usize > tail.len() {
                    return Err(AlpnError::ALERT_FATAL);
                }
                let (offer, rest) = tail.split_at(len as usize);
                if offer == name {
                    return Ok(offer);
                }
                input = rest;
            }
        }
        Err(if h.required {
            AlpnError::ALERT_FATAL
        } else {
            AlpnError::NOACK
        })
    });
    Ok(())
}
#[derive(Default)]
struct Wire {
    input: VecDeque<u8>,
    output: Vec<u8>,
    eof: bool,
}
impl Read for Wire {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        if self.input.is_empty() && !self.eof {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        self.input.read(b)
    }
}
impl Write for Wire {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        self.output.extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
struct Session {
    initial: NativeContext,
    policy: Policy,
    ssl: Option<Ssl>,
    wire: Option<Wire>,
    stream: Option<SslStream<Wire>>,
    identity: String,
    numeric: bool,
    mismatch: bool,
    finished: bool,
    failed: bool,
    shutdown: bool,
    status: i32,
}
#[derive(Clone)]
pub struct NativeSession(Rc<RefCell<Session>>);
impl PartialEq for NativeSession {
    fn eq(&self, b: &Self) -> bool {
        Rc::ptr_eq(&self.0, &b.0)
    }
}
fn invalid() -> io::Error {
    io::Error::other("ERR_TLS_INVALID_STATE: Invalid TLS session state")
}
fn verification(code: i32) -> io::Error {
    let name = match code {
        9 => "CERT_NOT_YET_VALID",
        10 => "CERT_HAS_EXPIRED",
        18 => "DEPTH_ZERO_SELF_SIGNED_CERT",
        19 => "SELF_SIGNED_CERT_IN_CHAIN",
        20 => "UNABLE_TO_GET_ISSUER_CERT_LOCALLY",
        21 => "UNABLE_TO_VERIFY_LEAF_SIGNATURE",
        62 | 64 => "ERR_TLS_CERT_ALTNAME_INVALID",
        _ => {
            return io::Error::other(format!(
                "ERR_TLS_CERTIFICATE_{code}: TLS peer verification failed"
            ));
        }
    };
    io::Error::other(format!("{name}: TLS peer verification failed"))
}
impl Session {
    fn ssl(&self) -> &SslRef {
        if let Some(stream) = &self.stream {
            stream.ssl()
        } else {
            self.ssl.as_ref().unwrap()
        }
    }
    fn wire(&mut self) -> &mut Wire {
        if let Some(stream) = &mut self.stream {
            stream.get_mut()
        } else {
            self.wire.as_mut().unwrap()
        }
    }
    fn hello(&self) -> &Hello {
        self.ssl().ex_data(slot()).unwrap()
    }
    fn application(&mut self) -> io::Result<&mut SslStream<Wire>> {
        if !self.finished || self.failed {
            return Err(invalid());
        }
        self.status = 0;
        self.stream.as_mut().ok_or_else(invalid)
    }
    fn classify(&mut self, e: openssl::ssl::Error) -> io::Result<()> {
        self.status = e.code().as_raw();
        if matches!(self.status, 2 | 3 | 6 | 11) {
            return Ok(());
        }
        self.failed = true;
        let result = self.ssl().verify_result();
        if self.policy.strict && result != X509VerifyResult::OK {
            return Err(verification(result.as_raw()));
        }
        if self.status == 5
            || e.ssl_error()
                .is_some_and(|s| s.errors().iter().any(|e| e.reason_code() == 294))
        {
            return Err(io::Error::other(
                "ECONNRESET: Connection ended without close_notify",
            ));
        }
        Err(io::Error::other(format!("ERR_TLS_PROTOCOL: {e}")))
    }
    fn matches(&self) -> bool {
        let Some(cert) = self.ssl().peer_certificate() else {
            return false;
        };
        // The certificate and identity are live throughout each synchronous OpenSSL check.
        if self.numeric {
            let Ok(name) = std::ffi::CString::new(self.identity.as_str()) else {
                return false;
            };
            (unsafe { openssl_sys::X509_check_ip_asc(cert.as_ptr(), name.as_ptr(), 0) }) == 1
        } else {
            (unsafe {
                openssl_sys::X509_check_host(
                    cert.as_ptr(),
                    self.identity.as_ptr().cast(),
                    self.identity.len(),
                    0,
                    std::ptr::null_mut(),
                )
            }) == 1
        }
    }
}
pub fn tlsSession(c: &NativeContext, pause: bool) -> io::Result<NativeSession> {
    let (ctx, policy, names) = c.snapshot()?;
    let mut ssl = Ssl::new(&ctx)?;
    if policy.server {
        ssl.set_accept_state()
    } else {
        ssl.set_connect_state();
        if !names.is_empty() {
            ssl.set_alpn_protos(&names)?;
        }
    }
    ssl.set_ex_data(
        slot(),
        Hello {
            pause,
            protocols: names,
            ..Default::default()
        },
    );
    Ok(NativeSession(Rc::new(RefCell::new(Session {
        initial: c.clone(),
        policy,
        ssl: Some(ssl),
        wire: Some(Wire::default()),
        stream: None,
        identity: String::new(),
        numeric: false,
        mismatch: false,
        finished: false,
        failed: false,
        shutdown: false,
        status: 0,
    }))))
}
pub fn tlsName(s: &NativeSession, identity: String, numeric: bool, sni: &str) -> io::Result<()> {
    let mut state = s.0.borrow_mut();
    if state.policy.server {
        return Err(invalid());
    }
    if identity.is_empty() || identity.contains('\0') || sni.contains('\0') {
        return Err(io::Error::other("ERR_INVALID_ARG_VALUE: Invalid TLS name"));
    }
    let ssl = state.ssl.as_mut().ok_or_else(invalid)?;
    if !sni.is_empty() {
        ssl.set_hostname(sni)?;
    }
    if numeric {
        ssl.param_mut()
            .set_ip(identity.parse().map_err(io::Error::other)?)?;
    } else {
        ssl.param_mut().set_host(&identity)?;
    }
    state.identity = identity;
    state.numeric = numeric;
    Ok(())
}
pub fn resume_from(s: &NativeSession, old: &NativeSession) -> io::Result<()> {
    if s == old {
        return Err(invalid());
    }
    let mut state = s.0.borrow_mut();
    let old = old.0.borrow();
    if !old.finished || state.policy.server || state.initial != old.initial {
        return Err(invalid());
    }
    let ticket = old.ssl().session().ok_or_else(invalid)?;
    // The session comes from the very same frozen client SSL_CTX, checked above.
    unsafe {
        state
            .ssl
            .as_mut()
            .ok_or_else(invalid)?
            .set_session(ticket)?;
    }
    Ok(())
}
pub fn tlsHandshake(s: &NativeSession) -> io::Result<bool> {
    let mut state = s.0.borrow_mut();
    if state.failed || (!state.policy.server && state.policy.strict && state.identity.is_empty()) {
        return Err(invalid());
    }
    if state.stream.is_none() {
        let ssl = state.ssl.take().ok_or_else(invalid)?;
        state.stream = Some(SslStream::new(ssl, state.wire.take().unwrap())?);
    }
    state.status = 0;
    if let Err(e) = state.stream.as_mut().unwrap().do_handshake() {
        state.classify(e)?;
        return Ok(false);
    }
    if !state.policy.server {
        state.mismatch =
            state.identity.is_empty() || (state.ssl().session_reused() && !state.matches());
        if state.policy.strict && state.mismatch {
            state.failed = true;
            return Err(verification(62));
        }
    }
    state.finished = true;
    Ok(true)
}
pub fn tlsStatus(s: &NativeSession) -> i32 {
    s.0.borrow().status
}
pub fn tlsOfferedName(s: &NativeSession) -> String {
    s.0.borrow().hello().name.clone()
}
pub fn tlsOfferedProtocols(s: &NativeSession) -> Vec<u8> {
    s.0.borrow().hello().offered.clone()
}
pub fn tlsSelect(
    s: &NativeSession,
    c: &NativeContext,
    protocols: Vec<u8>,
    required: bool,
) -> io::Result<()> {
    let mut state = s.0.borrow_mut();
    let (ctx, p, _) = c.snapshot()?;
    if state.status != 11 || !p.server {
        return Err(invalid());
    }
    validate(&protocols)?;
    state.policy = p;
    let h = state.hello();
    *h.selection.lock().unwrap() = Some((ctx, p, required.then_some(protocols)));
    Ok(())
}
pub fn tlsReject(s: &NativeSession) {
    s.0.borrow()
        .hello()
        .reject
        .store(true, std::sync::atomic::Ordering::Relaxed)
}
pub fn tlsRead(s: &NativeSession, n: u32) -> io::Result<Option<Vec<u8>>> {
    if n == 0 {
        return Err(io::Error::other(
            "ERR_OUT_OF_RANGE: TLS read size must be positive",
        ));
    }
    let mut state = s.0.borrow_mut();
    let mut b = vec![0; n.min(16384) as usize];
    match state.application()?.ssl_read(&mut b) {
        Ok(n) => {
            b.truncate(n);
            Ok(Some(b))
        }
        Err(e) => {
            state.classify(e)?;
            Ok((state.status == 6).then(Vec::new))
        }
    }
}
pub fn tlsWrite(s: &NativeSession, data: &[u8], off: u32) -> io::Result<u32> {
    if off as usize >= data.len() {
        return Err(io::Error::other("ERR_OUT_OF_RANGE: Empty TLS write"));
    }
    let data = &data[off as usize..];
    let mut state = s.0.borrow_mut();
    match state
        .application()?
        .ssl_write(&data[..data.len().min(16384)])
    {
        Ok(n) => Ok(n as u32),
        Err(e) => {
            state.classify(e)?;
            Ok(0)
        }
    }
}
pub fn tlsTake(s: &NativeSession) -> io::Result<Vec<u8>> {
    Ok(std::mem::take(&mut s.0.borrow_mut().wire().output))
}
pub fn tlsFeed(s: &NativeSession, data: &[u8]) -> io::Result<()> {
    let mut state = s.0.borrow_mut();
    let wire = state.wire();
    if data.is_empty() {
        wire.eof = true
    } else {
        wire.input.extend(data)
    }
    Ok(())
}
pub fn tlsShutdown(s: &NativeSession) -> io::Result<bool> {
    let mut state = s.0.borrow_mut();
    state.shutdown = true;
    match state.application()?.shutdown() {
        Ok(ShutdownResult::Received) => Ok(true),
        Ok(ShutdownResult::Sent) => {
            state.status = 2;
            Ok(false)
        }
        Err(e) => {
            state.classify(e)?;
            Ok(false)
        }
    }
}
pub fn tlsIdle(s: &NativeSession) -> bool {
    let state = s.0.borrow();
    state.finished
        && !state.failed
        && !state.shutdown
        && state.status != 6
        && state.ssl().pending() == 0
        && state
            .stream
            .as_ref()
            .is_some_and(|v| v.get_ref().input.is_empty() && v.get_ref().output.is_empty())
}
pub fn tlsAuthorized(s: &NativeSession) -> bool {
    let state = s.0.borrow();
    state.finished
        && !state.mismatch
        && state.ssl().peer_certificate().is_some()
        && state.ssl().verify_result() == X509VerifyResult::OK
}
pub fn tlsAlpn(s: &NativeSession) -> io::Result<String> {
    Ok(String::from_utf8_lossy(
        s.0.borrow()
            .ssl()
            .selected_alpn_protocol()
            .unwrap_or_default(),
    )
    .into_owned())
}

impl NativeSession {
    pub fn inspect<T>(&self, read: impl FnOnce(&SslRef) -> T) -> T {
        read(self.0.borrow().ssl())
    }
}
