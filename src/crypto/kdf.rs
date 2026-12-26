use crate::crypto_state::*;
use openssl::{md::Md, pkcs5, pkey::Id, pkey_ctx::PkeyCtx};
use zeroize::Zeroizing;
pub struct Cost(u64, u64, u64, u64);
impl Cost {
    pub fn new(n: Option<u32>, r: Option<u32>, p: Option<u32>, max: Option<u32>) -> Self {
        Self(
            n.unwrap_or(16384).into(),
            r.unwrap_or(8).into(),
            p.unwrap_or(1).into(),
            max.unwrap_or(33554432).into(),
        )
    }
}
fn size(n: u32) -> R<usize> {
    if n > i32::MAX as u32 {
        return Err(err("ERR_OUT_OF_RANGE: Key too long"));
    }
    Ok(n as usize)
}
pub fn scryptBytes(password: &[u8], salt: &[u8], len: u32, cost: Cost) -> R<Vec<u8>> {
    let mut out = vec![0; size(len)?];
    pkcs5::scrypt(password, salt, cost.0, cost.1, cost.2, cost.3, &mut out)
        .map_err(|_| err("ERR_CRYPTO_INVALID_SCRYPT_PARAMS: Invalid scrypt parameters"))?;
    Ok(out)
}
pub async fn scryptJob(pass: Vec<u8>, salt: Vec<u8>, len: u32, cost: Cost) -> R<Vec<u8>> {
    let p = Zeroizing::new(pass);
    work(move || scryptBytes(&p, &salt, len, cost)).await
}
pub fn pbkdf2SyncNative(p: &[u8], s: &[u8], n: u32, len: u32, name: &str) -> R<Vec<u8>> {
    if n == 0 || n > i32::MAX as u32 {
        return Err(err("ERR_OUT_OF_RANGE: Invalid iteration count"));
    }
    let hash = md(name)?;
    if hash.type_() == openssl::hash::MessageDigest::shake_128().type_()
        || hash.type_() == openssl::hash::MessageDigest::shake_256().type_()
    {
        return Err(err("ERR_OSSL_XOF_DIGESTS_NOT_ALLOWED: XOF digests not allowed"));
    }
    let mut out = vec![0; size(len)?];
    pkcs5::pbkdf2_hmac(p, s, n as usize, hash, &mut out)?;
    Ok(out)
}
pub fn pbkdf2Native(
    p: Vec<u8>,
    s: Vec<u8>,
    n: u32,
    len: u32,
    name: &str,
) -> impl Future<Output = R<Vec<u8>>> + use<> {
    let p = Zeroizing::new(p);
    let name = name.to_owned();
    work(move || pbkdf2SyncNative(&p, &s, n, len, &name))
}
pub fn hkdfSyncNative(name: &str, key: &[u8], salt: &[u8], info: &[u8], len: u32) -> R<Vec<u8>> {
    let hash = md(name)?;
    if len as usize > 255 * hash.size() || info.len() > 1024 {
        return Err(err("ERR_OUT_OF_RANGE: Invalid HKDF length"));
    }
    let mut c = PkeyCtx::new_id(Id::HKDF)?;
    c.derive_init()?;
    c.set_hkdf_md(Md::from_nid(hash.type_()).ok_or_else(|| err("ERR_CRYPTO_INVALID_DIGEST"))?)?;
    c.set_hkdf_salt(salt)?;
    c.set_hkdf_key(key)?;
    c.add_hkdf_info(info)?;
    let mut out = vec![0; len as usize];
    if len > 0 {
        c.derive(Some(&mut out))?;
    }
    Ok(out)
}
pub fn hkdfNative(
    name: &str,
    key: Vec<u8>,
    salt: Vec<u8>,
    info: Vec<u8>,
    len: u32,
) -> impl Future<Output = R<Vec<u8>>> + use<> {
    let name = name.to_owned();
    let key = Zeroizing::new(key);
    work(move || hkdfSyncNative(&name, &key, &salt, &info, len))
}
