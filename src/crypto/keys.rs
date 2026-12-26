use crate::crypto_state::*;
use openssl::{
    derive::Deriver,
    ec::{EcGroup, EcKey},
    nid::Nid,
    pkey::{Id, PKey, Private, Public},
    rsa::Rsa,
    sign::{Signer, Verifier},
};
use zeroize::Zeroizing;
fn private(data: &[u8]) -> R<PKey<Private>> {
    Ok(PKey::private_key_from_pem_callback(data, |_| Ok(0))?)
}
fn public(k: &Key) -> R<PKey<Public>> {
    match k {
        Key::Private(p) => Ok(PKey::public_key_from_der(&p.public_key_to_der()?)?),
        Key::Public(p) => Ok(p.clone()),
        _ => Err(err(
            "ERR_CRYPTO_INVALID_KEY_OBJECT_TYPE: Expected asymmetric key",
        )),
    }
}
pub fn createPrivateKeyNative(s: &str) -> R<KeyObjectHandle> {
    Ok(KeyObjectHandle::wrap(Key::Private(private(s.as_bytes())?)))
}
pub fn createPublicKeyFromKeyNative(k: &KeyObjectHandle) -> R<KeyObjectHandle> {
    Ok(KeyObjectHandle::wrap(Key::Public(public(&k.0.borrow())?)))
}
pub fn createPublicKeyPemNative(s: &str) -> R<KeyObjectHandle> {
    let p = match PKey::public_key_from_pem(s.as_bytes()) {
        Ok(p) => p,
        Err(_) => public(&Key::Private(private(s.as_bytes())?))?,
    };
    Ok(KeyObjectHandle::wrap(Key::Public(p)))
}
pub fn createSecretKeyNative(b: &[u8]) -> KeyObjectHandle {
    KeyObjectHandle::wrap(Key::Secret(Zeroizing::new(b.to_vec())))
}
pub fn keyObjectTypeNative(k: &KeyObjectHandle) -> String {
    match &*k.0.borrow() {
        Key::Private(_) => "private",
        Key::Public(_) => "public",
        Key::Secret(_) => "secret",
    }
    .into()
}
pub fn keyObjectSymmetricKeySizeNative(k: &KeyObjectHandle) -> Option<u32> {
    if let Key::Secret(b) = &*k.0.borrow() {
        Some(b.len() as u32)
    } else {
        None
    }
}
pub fn keyObjectAsymmetricTypeNative(k: &KeyObjectHandle) -> Option<String> {
    let id = match &*k.0.borrow() {
        Key::Private(p) => p.id(),
        Key::Public(p) => p.id(),
        _ => return None,
    };
    Some(
        match id {
            Id::RSA => "rsa",
            Id::RSA_PSS => "rsa-pss",
            Id::EC => "ec",
            Id::ED25519 => "ed25519",
            Id::ED448 => "ed448",
            Id::X25519 => "x25519",
            Id::X448 => "x448",
            Id::DSA => "dsa",
            Id::DH => "dh",
            _ => return None,
        }
        .into(),
    )
}
fn invalid() -> std::io::Error {
    err("ERR_CRYPTO_INVALID_KEY_OBJECT_TYPE: Expected private key")
}
pub fn diffieHellmanNative(a: &KeyObjectHandle, b: &KeyObjectHandle) -> R<Vec<u8>> {
    let k = a.0.borrow();
    let Key::Private(p) = &*k else {
        return Err(invalid());
    };
    let other = public(&b.0.borrow())?;
    let mut op = Deriver::new(p)?;
    op.set_peer(&other)?;
    Ok(op.derive_to_vec()?)
}
pub fn signDataKeyNative(
    algorithm: Option<String>,
    data: &[u8],
    k: &KeyObjectHandle,
) -> R<Vec<u8>> {
    let key = k.0.borrow();
    let Key::Private(p) = &*key else {
        return Err(invalid());
    };
    let mut ctx = match algorithm {
        Some(a) => Signer::new(md(&a)?, p)?,
        None => Signer::new_without_digest(p)?,
    };
    Ok(ctx.sign_oneshot_to_vec(data)?)
}
pub fn verifyDataKeyNative(
    algorithm: Option<String>,
    data: &[u8],
    k: &KeyObjectHandle,
    sig: &[u8],
) -> R<bool> {
    let p = public(&k.0.borrow())?;
    let mut ctx = match algorithm {
        Some(a) => Verifier::new(md(&a)?, &p)?,
        None => Verifier::new_without_digest(&p)?,
    };
    Ok(ctx.verify_oneshot(sig, data)?)
}
pub struct Pair(PKey<Private>);
impl Pair {
    pub fn publicPem(&self) -> R<String> {
        String::from_utf8(self.0.public_key_to_pem()?).map_err(std::io::Error::other)
    }
    pub fn privatePem(&self) -> R<String> {
        String::from_utf8(self.0.private_key_to_pem_pkcs8()?).map_err(std::io::Error::other)
    }
}
unsafe extern "C" {
    fn OBJ_txt2nid(s: *const std::ffi::c_char) -> i32;
}
pub fn pair(kind: &str, n: Option<u32>, curve: Option<String>) -> R<Pair> {
    Ok(Pair(match kind {
        "rsa" => {
            let bits = n.ok_or_else(|| err("ERR_INVALID_ARG_TYPE: Expected a modulus length"))?;
            if bits < 512 {
                return Err(err("ERR_OSSL_KEY_SIZE_TOO_SMALL: Key size too small"));
            }
            if bits > i32::MAX as u32 {
                return Err(err("ERR_OUT_OF_RANGE: Invalid modulus length"));
            }
            PKey::from_rsa(Rsa::generate(bits)?)?
        }
        "ec" => {
            let name = std::ffi::CString::new(
                curve.ok_or_else(|| err("ERR_INVALID_ARG_TYPE: Expected a named curve"))?,
            )?;
            // OpenSSL reads the terminated curve label only during lookup.
            let id = unsafe { OBJ_txt2nid(name.as_ptr()) };
            let g = EcGroup::from_curve_name(Nid::from_raw(id))?;
            PKey::from_ec_key(EcKey::generate(&g)?)?
        }
        "ed25519" => PKey::generate_ed25519()?,
        "ed448" => PKey::generate_ed448()?,
        "x25519" => PKey::generate_x25519()?,
        "x448" => PKey::generate_x448()?,
        _ => return Err(err("ERR_INVALID_ARG_VALUE: Unsupported key type")),
    }))
}
pub fn pairTask(
    kind: &str,
    n: Option<u32>,
    curve: Option<String>,
) -> impl Future<Output = R<Pair>> + use<> {
    let kind = kind.to_owned();
    work(move || pair(&kind, n, curve))
}
fn ended() -> std::io::Error {
    err("ERR_CRYPTO_INVALID_STATE: Signature finalized")
}
pub fn signBytesWithKey(h: &SignHandle, pem: &[u8]) -> R<Vec<u8>> {
    let p = private(pem)?;
    let mut s = h.0.borrow_mut();
    let digest = s.1.take().ok_or_else(ended)?.finish()?;
    let mut ctx = openssl::pkey_ctx::PkeyCtx::new(&p)?;
    ctx.sign_init()?;
    ctx.set_signature_md(openssl::md::Md::from_nid(s.0.type_()).ok_or_else(ended)?)?;
    let mut out = vec![];
    ctx.sign_to_vec(&digest, &mut out)?;
    Ok(out)
}
pub fn signTextWithKey(h: &SignHandle, pem: &[u8], e: &str) -> R<String> {
    output(&signBytesWithKey(h, pem)?, e)
}
pub fn verifyBytesWithKey(h: &VerifyHandle, pem: &[u8], sig: &[u8]) -> R<bool> {
    let p = PKey::public_key_from_pem(pem)?;
    let mut s = h.0.borrow_mut();
    let digest = s.1.take().ok_or_else(ended)?.finish()?;
    let mut ctx = openssl::pkey_ctx::PkeyCtx::new(&p)?;
    ctx.verify_init()?;
    ctx.set_signature_md(openssl::md::Md::from_nid(s.0.type_()).ok_or_else(ended)?)?;
    Ok(ctx.verify(&digest, sig)?)
}
pub fn verifyTextWithKey(h: &VerifyHandle, pem: &[u8], sig: &str, e: &str) -> R<bool> {
    verifyBytesWithKey(h, pem, &input(sig, e))
}

pub fn createSignNative(name: &str) -> R<SignHandle> {
    Ok(SignHandle::wrap(Signing(
        md(name)?,
        Some(openssl::hash::Hasher::new(md(name)?)?),
    )))
}
pub fn signUpdateDataNative(h: &SignHandle, b: &[u8]) -> R<()> {
    h.0.borrow_mut().1.as_mut().ok_or_else(ended)?.update(b)?;
    Ok(())
}
pub fn signUpdateTextNative(h: &SignHandle, s: &str, e: &str) -> R<()> {
    signUpdateDataNative(h, &input(s, e))
}

pub fn createVerifyNative(name: &str) -> R<VerifyHandle> {
    Ok(VerifyHandle::wrap(Signing(
        md(name)?,
        Some(openssl::hash::Hasher::new(md(name)?)?),
    )))
}
pub fn verifyUpdateDataNative(h: &VerifyHandle, b: &[u8]) -> R<()> {
    h.0.borrow_mut().1.as_mut().ok_or_else(ended)?.update(b)?;
    Ok(())
}
pub fn verifyUpdateTextNative(h: &VerifyHandle, s: &str, e: &str) -> R<()> {
    verifyUpdateDataNative(h, &input(s, e))
}
