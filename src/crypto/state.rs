use openssl::{
    hash::{Hasher, MessageDigest},
    md_ctx::MdCtx,
    pkey::{PKey, Private, Public},
    symm::Crypter,
};
use std::{cell::RefCell, io, rc::Rc};
use zeroize::Zeroizing;
pub(crate) type R<T> = io::Result<T>;
pub(crate) fn err(s: &str) -> io::Error {
    io::Error::other(s.to_owned())
}
pub(crate) fn md(s: &str) -> R<MessageDigest> {
    (!s.contains('\0'))
        .then(|| MessageDigest::from_name(s))
        .flatten()
        .ok_or_else(|| err(&format!("ERR_CRYPTO_INVALID_DIGEST: {s}")))
}
pub(crate) async fn work<T: Send + 'static>(f: impl FnOnce() -> R<T> + Send + 'static) -> R<T> {
    tsonic_runtime::wait::work(f)
        .map_err(io::Error::other)?
        .await
}
pub(crate) struct Transform {
    pub ctx: Option<Crypter>,
    pub size: usize,
    pub auth: bool,
    pub tag: Option<Vec<u8>>,
    pub tagged: bool,
}
pub(crate) enum Key {
    Secret(Zeroizing<Vec<u8>>),
    Public(PKey<Public>),
    Private(PKey<Private>),
}
pub(crate) struct Signing(pub MessageDigest, pub Option<Hasher>);
macro_rules! handle {
    ($name:ident,$ty:ty) => {
        #[derive(Clone)]
        pub struct $name(pub(crate) Rc<RefCell<$ty>>);
        impl PartialEq for $name {
            fn eq(&self, b: &Self) -> bool {
                Rc::ptr_eq(&self.0, &b.0)
            }
        }
        impl $name {
            pub(crate) fn wrap(v: $ty) -> Self {
                Self(Rc::new(RefCell::new(v)))
            }
        }
    };
}
handle!(HashHandle, Option<Hasher>);
handle!(HmacHandle, Option<MdCtx>);
handle!(CipherHandle, Transform);
handle!(DecipherHandle, Transform);
handle!(SignHandle, Signing);
handle!(VerifyHandle, Signing);
handle!(KeyObjectHandle, Key);
pub(crate) fn input(s: &str, e: &str) -> Vec<u8> {
    crate::buffer::encodeText(s, &e.to_ascii_lowercase().replace('-', ""))
}
pub(crate) fn output(b: &[u8], e: &str) -> R<String> {
    Ok(match e.to_ascii_lowercase().replace('-', "").as_str() {
        "hex" => b.iter().map(|v| format!("{v:02x}")).collect(),
        "base64" => crate::text_base64::encodeBytes(b, false),
        "base64url" => crate::text_base64::encodeBytes(b, true),
        "binary" | "latin1" => b.iter().map(|&v| char::from(v)).collect(),
        "ascii" => b.iter().map(|&v| char::from(v & 127)).collect(),
        "utf16le" | "ucs2" => String::from_utf16_lossy(
            &b.chunks_exact(2)
                .map(|v| u16::from_le_bytes([v[0], v[1]]))
                .collect::<Vec<_>>(),
        ),
        "utf8" | "" => String::from_utf8_lossy(b).into_owned(),
        _ => return Err(err("ERR_UNKNOWN_ENCODING: Unknown encoding")),
    })
}
