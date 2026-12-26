use crate::network_tls::NativeSession;
use foreign_types::{ForeignType, ForeignTypeRef};
use openssl::{
    hash::MessageDigest,
    ssl::{NameType, Ssl, SslContext, SslMethod},
    x509::{GeneralNameRef, X509NameRef},
};
use std::{
    ffi::{CStr, c_char},
    fmt::Write,
    io,
};

fn quote(text: &str, alt: bool) -> String {
    let mut value = String::new();
    for c in text.chars() {
        match c {
            '"' | '\\' => {
                value.push('\\');
                value.push(c)
            }
            c if c < ' ' || alt && matches!(c, ',' | '\x7f') => {
                let _ = write!(value, "\\u{:04x}", c as u32);
            }
            _ => value.push(c),
        }
    }
    if alt && value.len() == text.len() {
        value
    } else {
        format!("\u{22}{value}\u{22}")
    }
}
fn name(n: &X509NameRef) -> io::Result<String> {
    let mut groups: Vec<(String, Vec<String>)> = vec![];
    for entry in n.entries() {
        let obj = entry.object();
        let key = obj
            .nid()
            .short_name()
            .map(str::to_owned)
            .unwrap_or_else(|_| obj.to_string());
        let text = quote(&entry.data().to_string()?, false);
        if let Some((_, v)) = groups.iter_mut().find(|(k, _)| *k == key) {
            v.push(text)
        } else {
            groups.push((key, vec![text]))
        }
    }
    let fields = groups
        .into_iter()
        .map(|(k, v)| {
            let key = quote(&k, false);
            if v.len() == 1 {
                format!("{key}:{}", v[0])
            } else {
                format!("{key}:[{}]", v.join(","))
            }
        })
        .collect::<Vec<_>>();
    Ok(format!("{{{}}}", fields.join(",")))
}
unsafe extern "C" {
    fn SSL_get_cipher_list(s: *const openssl_sys::SSL, idx: i32) -> *const c_char;
    fn GENERAL_NAME_print(b: *mut openssl_sys::BIO, n: *const openssl_sys::GENERAL_NAME) -> i32;
}
fn alternative(n: &GeneralNameRef) -> io::Result<String> {
    for (label, value) in [("email", n.email()), ("DNS", n.dnsname()), ("URI", n.uri())] {
        if let Some(text) = value {
            return Ok(format!("{label}:{}", quote(text, true)));
        }
    }
    // OpenSSL owns the general name. Copy the printed memory BIO before releasing it.
    unsafe {
        let bio = openssl_sys::BIO_new(openssl_sys::BIO_s_mem());
        if bio.is_null() {
            return Err(io::ErrorKind::OutOfMemory.into());
        }
        let mut data = std::ptr::null_mut();
        let ok = GENERAL_NAME_print(bio, n.as_ptr());
        let len = openssl_sys::BIO_get_mem_data(bio, &mut data);
        let result = if ok == 1 && len > 0 {
            let text =
                String::from_utf8_lossy(std::slice::from_raw_parts(data.cast(), len as usize));
            Ok(if n.ipaddress().is_some() {
                text.into_owned()
            } else {
                quote(&text, true)
            })
        } else {
            Err(io::Error::other(
                "ERR_TLS_CERTIFICATE: Invalid alternative name",
            ))
        };
        openssl_sys::BIO_free_all(bio);
        result
    }
}
pub fn peerCertificate(s: &NativeSession) -> io::Result<Option<Vec<String>>> {
    let Some(cert) = s.inspect(|ssl| ssl.peer_certificate()) else {
        return Ok(None);
    };
    let mut names = vec![];
    if let Some(alt) = cert.subject_alt_names() {
        for n in alt.iter() {
            names.push(alternative(n)?)
        }
    }
    let fp = cert
        .digest(MessageDigest::sha256())?
        .iter()
        .map(|v| format!("{v:02X}"))
        .collect::<Vec<_>>()
        .join(":");
    Ok(Some(vec![
        name(cert.subject_name())?,
        name(cert.issuer_name())?,
        names.join(", "),
        cert.not_before().to_string(),
        cert.not_after().to_string(),
        fp,
    ]))
}
pub fn cipherName(s: &NativeSession) -> io::Result<Option<String>> {
    Ok(s.inspect(|ssl| ssl.current_cipher().map(|c| c.name().into())))
}
pub fn protocol(s: &NativeSession) -> io::Result<Option<String>> {
    Ok(s.inspect(|ssl| Some(ssl.version_str().into())))
}
pub fn servername(s: &NativeSession) -> io::Result<Option<String>> {
    Ok(s.inspect(|ssl| ssl.servername(NameType::HOST_NAME).map(str::to_owned)))
}
pub fn nativeCiphers() -> io::Result<Vec<String>> {
    let mut b = SslContext::builder(SslMethod::tls())?;
    b.set_ciphersuites("TLS_AES_256_GCM_SHA384:TLS_CHACHA20_POLY1305_SHA256:TLS_AES_128_GCM_SHA256:TLS_AES_128_CCM_SHA256:TLS_AES_128_CCM_8_SHA256")?;
    let ssl = Ssl::new(&b.build())?;
    let mut out = vec![];
    // OpenSSL returns borrowed, terminated names until the first out-of-range index.
    unsafe {
        for i in 0..i32::MAX {
            let ptr = SSL_get_cipher_list(ssl.as_ptr(), i);
            if ptr.is_null() {
                break;
            }
            out.push(CStr::from_ptr(ptr).to_string_lossy().to_ascii_lowercase());
        }
    }
    out.sort();
    out.dedup();
    Ok(out)
}
