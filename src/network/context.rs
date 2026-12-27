use foreign_types::ForeignType;
use openssl::{pkcs12::Pkcs12, pkey::PKey, ssl::*, x509::X509};
use std::{cell::RefCell, io, rc::Rc};

#[derive(Clone, Copy)]
pub(crate) struct Policy {
    pub server: bool,
    pub request: bool,
    pub strict: bool,
    pub min: i32,
    pub max: i32,
}
impl Policy {
    pub(crate) fn verify(self) -> SslVerifyMode {
        match (self.server, self.request, self.strict) {
            (true, false, _) | (false, _, false) => SslVerifyMode::NONE,
            (true, true, true) => SslVerifyMode::PEER | SslVerifyMode::FAIL_IF_NO_PEER_CERT,
            _ => SslVerifyMode::PEER,
        }
    }
}
pub(crate) fn version(v: i32) -> SslVersion {
    if v == 0x304 {
        SslVersion::TLS1_3
    } else {
        SslVersion::TLS1_2
    }
}
struct Config {
    session_id: openssl::sha::Sha256,
    builder: Option<SslContextBuilder>,
    context: Option<SslContext>,
    policy: Policy,
    names: Vec<u8>,
}
#[derive(Clone)]
pub struct NativeContext(Rc<RefCell<Config>>);
impl PartialEq for NativeContext {
    fn eq(&self, b: &Self) -> bool {
        Rc::ptr_eq(&self.0, &b.0)
    }
}
fn invalid() -> io::Error {
    io::Error::other("ERR_TLS_INVALID_PROTOCOL_VERSION: Require TLS 1.2 or TLS 1.3")
}
impl NativeContext {
    fn edit<T>(&self, f: impl FnOnce(&mut SslContextBuilder) -> io::Result<T>) -> io::Result<T> {
        let mut b = self.0.borrow_mut();
        f(b.builder
            .as_mut()
            .ok_or_else(|| io::Error::other("ERR_TLS_INVALID_STATE: TLS context in use"))?)
    }
    pub(crate) fn snapshot(&self) -> io::Result<(SslContext, Policy, Vec<u8>)> {
        let mut b = self.0.borrow_mut();
        if b.policy.min > b.policy.max {
            return Err(invalid());
        }
        if b.policy.server && b.builder.is_some() {
            let id = b.session_id.clone().finish();
            b.builder.as_mut().unwrap().set_session_id_context(&id)?;
        }
        if let Some(builder) = b.builder.take() {
            b.context = Some(builder.build())
        }
        Ok((
            b.context.as_ref().unwrap().clone(),
            b.policy,
            b.names.clone(),
        ))
    }
}
pub fn tlsContext(
    server: bool,
    request: bool,
    strict: bool,
    min: i32,
    max: i32,
) -> io::Result<NativeContext> {
    if !(0x301..=0x304).contains(&min) || !(0x301..=0x304).contains(&max) {
        return Err(invalid());
    }
    let policy = Policy {
        server,
        request,
        strict,
        min: min.max(0x303),
        max,
    };
    let mut b = SslContextBuilder::new(SslMethod::tls())?;
    b.set_min_proto_version(Some(version(policy.min)))?;
    b.set_max_proto_version(Some(version(max)))?;
    b.set_mode(SslMode::ACCEPT_MOVING_WRITE_BUFFER);
    b.set_options(SslOptions::NO_COMPRESSION | SslOptions::NO_RENEGOTIATION);
    if server {
        crate::network_tls::callbacks(&mut b)?;
    }
    b.set_verify_callback(policy.verify(), move |ok, _| ok || !strict);
    let mut session_id = openssl::sha::Sha256::new();
    session_id.update(&[request as u8, strict as u8]);
    Ok(NativeContext(Rc::new(RefCell::new(Config {
        session_id,
        builder: Some(b),
        context: None,
        policy,
        names: vec![],
    }))))
}
pub fn contextSystem(c: &NativeContext) -> io::Result<()> {
    c.edit(|b| Ok(b.set_default_verify_paths()?))
}
pub(crate) fn validate(mut names: &[u8]) -> io::Result<()> {
    let total = names.len();
    while let Some((&n, tail)) = names.split_first() {
        if n == 0 || tail.len() < n as usize {
            return Err(io::Error::other("ERR_INVALID_ARG_VALUE: Invalid ALPN list"));
        }
        names = &tail[n as usize..];
    }
    if total > 65535 {
        return Err(io::Error::other("ERR_OUT_OF_RANGE: ALPN list"));
    }
    Ok(())
}
pub fn contextAlpn(c: &NativeContext, names: Vec<u8>) -> io::Result<()> {
    validate(&names)?;
    c.0.borrow_mut().names = names;
    Ok(())
}
fn context_error(errors: openssl::error::ErrorStack) -> io::Error {
    for e in errors.errors() {
        let message = match (e.library_code(), e.reason_code()) {
            (20, 185) => "ERR_SSL_NO_CIPHER_MATCH: No cipher match",
            (11, 116) => "ERR_OSSL_X509_KEY_VALUES_MISMATCH: Key values mismatch",
            (9, 108) => "ERR_OSSL_PEM_NO_START_LINE: Invalid PEM text",
            _ => continue,
        };
        return io::Error::other(message);
    }
    io::Error::other(format!("ERR_TLS_CONTEXT: {errors}"))
}
fn check_passphrase(pass: &str) -> io::Result<()> {
    if pass.contains('\0') {
        return Err(io::Error::other("ERR_INVALID_ARG_VALUE: NUL in passphrase"));
    }
    Ok(())
}
pub fn contextCertificates(c: &NativeContext, text: &str, authority: bool) -> io::Result<()> {
    let server = c.0.borrow().policy.server;
    let mut digest = c.0.borrow().session_id.clone();
    c.edit(|b| {
        let mut certs = X509::stack_from_pem(text.as_bytes())
            .map_err(context_error)?
            .into_iter();
        if certs.len() == 0 {
            return Err(io::Error::other(
                "ERR_OSSL_PEM_NO_START_LINE: Invalid certificate",
            ));
        }
        if !authority {
            b.set_certificate(&certs.next().unwrap())
                .map_err(context_error)?
        }
        for cert in certs {
            if authority {
                if server {
                    b.add_client_ca(&cert)?;
                    digest.update(&cert.to_der()?);
                }
                b.cert_store_mut().add_cert(cert)?;
            } else {
                b.add_extra_chain_cert(cert)?;
            }
        }
        Ok(())
    })?;
    c.0.borrow_mut().session_id = digest;
    Ok(())
}
pub fn contextKey(c: &NativeContext, text: &str, pass: &str) -> io::Result<()> {
    check_passphrase(pass)?;
    // Always supply a password so OpenSSL never opens an interactive prompt.
    let key = PKey::private_key_from_pem_callback(text.as_bytes(), |buf| {
        let n = pass.len().min(buf.len());
        buf[..n].copy_from_slice(&pass.as_bytes()[..n]);
        Ok(n)
    })
    .map_err(context_error)?;
    c.edit(|b| {
        b.set_private_key(&key).map_err(context_error)?;
        Ok(())
    })
}
pub(crate) struct Bio<'a>(
    std::ptr::NonNull<openssl_sys::BIO>,
    std::marker::PhantomData<&'a [u8]>,
);
impl<'a> Bio<'a> {
    // OpenSSL supports a borrowed read buffer or an owned, growing buffer.
    pub(crate) fn memory(source: Option<&'a [u8]>) -> io::Result<Self> {
        let ptr = if let Some(data) = source {
            let len = i32::try_from(data.len()).map_err(io::Error::other)?;
            // The BIO borrows exactly these bytes until drop.
            let raw = unsafe { openssl_sys::BIO_new_mem_buf(data.as_ptr().cast(), len) };
            std::ptr::NonNull::new(raw)
                .ok_or_else(|| context_error(openssl::error::ErrorStack::get()))?
        } else {
            unsafe extern "C" {
                safe fn BIO_s_mem() -> *const openssl_sys::BIO_METHOD;
            }
            let method = BIO_s_mem();
            if method.is_null() {
                return Err(io::ErrorKind::OutOfMemory.into());
            }
            // BIO_new borrows the static method and transfers one BIO.
            let raw = unsafe { openssl_sys::BIO_new(method) };
            std::ptr::NonNull::new(raw).ok_or(io::ErrorKind::OutOfMemory)?
        };
        Ok(Self(ptr, std::marker::PhantomData))
    }
    pub(crate) fn ptr(&self) -> *mut openssl_sys::BIO {
        self.0.as_ptr()
    }
}
impl Drop for Bio<'_> {
    fn drop(&mut self) {
        // This owner releases the chain once, also on decoding errors.
        unsafe { openssl_sys::BIO_free_all(self.ptr()) }
    }
}
// The stream decoder preserves the file decoder's error for truncated bundles.
fn read_bundle(data: &[u8]) -> io::Result<Pkcs12> {
    use openssl_sys::{BIO, PKCS12};
    unsafe extern "C" {
        fn d2i_PKCS12_bio(input: *mut BIO, out: *mut *mut PKCS12) -> *mut PKCS12;
    }
    let input = Bio::memory(Some(data))?;
    // The decoder reads the live BIO and returns the sole owner of a new bundle.
    let value = unsafe { d2i_PKCS12_bio(input.ptr(), std::ptr::null_mut()) };
    if value.is_null() {
        return Err(context_error(openssl::error::ErrorStack::get()));
    }
    Ok(unsafe { Pkcs12::from_ptr(value) })
}

pub fn contextPfx(c: &NativeContext, data: &[u8], pass: &str) -> io::Result<()> {
    check_passphrase(pass)?;
    let p = read_bundle(data)?.parse2(pass)?;
    c.edit(|b| {
        if let Some(cert) = p.cert {
            b.set_certificate(&cert).map_err(context_error)?;
        }
        if let Some(key) = p.pkey {
            b.set_private_key(&key).map_err(context_error)?;
        }
        if let Some(chain) = p.ca {
            for cert in chain {
                b.add_extra_chain_cert(cert)?;
            }
        }
        Ok(())
    })
}
pub fn contextAlgorithms(
    c: &NativeContext,
    ciphers: &str,
    suites: &str,
    sigs: &str,
    groups: &str,
) -> io::Result<()> {
    if [ciphers, suites, sigs, groups]
        .iter()
        .any(|v| v.contains('\0'))
    {
        return Err(io::Error::other(
            "ERR_INVALID_ARG_VALUE: NUL in TLS configuration",
        ));
    }
    let only13 = !suites.is_empty() && ciphers.is_empty();
    c.edit(|b| {
        if !suites.is_empty() {
            b.set_ciphersuites(suites).map_err(context_error)?;
        }
        if only13 {
            b.set_min_proto_version(Some(SslVersion::TLS1_3))?;
        }
        if !ciphers.is_empty() {
            b.set_cipher_list(ciphers).map_err(context_error)?;
        }
        if !sigs.is_empty() {
            b.set_sigalgs_list(sigs).map_err(context_error)?;
        }
        if !groups.is_empty() && groups != "auto" {
            b.set_groups_list(groups).map_err(context_error)?;
        }
        Ok(())
    })?;
    if only13 {
        c.0.borrow_mut().policy.min = 0x304;
    }
    Ok(())
}
fn tickets(c: &NativeContext, set: Option<&[u8]>) -> io::Result<Vec<u8>> {
    let b = c.0.borrow();
    let ptr = if let Some(builder) = &b.builder {
        builder.as_ptr()
    } else {
        b.context.as_ref().unwrap().as_ptr()
    };
    // OpenSSL's GET/SET_TLSEXT_TICKET_KEYS macros use SSL_CTX_ctrl. Hold the
    // context borrow and an exact-size owned buffer for the synchronous call.
    let size = unsafe { openssl_sys::SSL_CTX_ctrl(ptr, 58, 0, std::ptr::null_mut()) };
    if size <= 0 {
        return Err(io::Error::other("ERR_TLS_CONTEXT: ticket size"));
    }
    let mut bytes = vec![0; size as usize];
    if let Some(input) = set {
        if input.len() != bytes.len() {
            return Err(io::Error::other(format!(
                "ERR_INVALID_ARG_VALUE: Expected {size} bytes for ticket keys"
            )));
        }
        bytes.copy_from_slice(input);
    }
    if unsafe {
        openssl_sys::SSL_CTX_ctrl(
            ptr,
            if set.is_some() { 59 } else { 58 },
            size,
            bytes.as_mut_ptr().cast(),
        )
    } != 1
    {
        return Err(io::Error::other("ERR_TLS_CONTEXT: ticket keys"));
    }
    Ok(bytes)
}
pub fn contextTickets(c: &NativeContext) -> io::Result<Vec<u8>> {
    tickets(c, None)
}
pub fn setContextTickets(c: &NativeContext, b: &[u8]) -> io::Result<()> {
    tickets(c, Some(b)).map(drop)
}
