use crate::crypto_state::*;
use openssl::{hash::Hasher, md::Md, md_ctx::MdCtx, pkey::PKey};
fn closed() -> std::io::Error {
    err("ERR_CRYPTO_HASH_FINALIZED: Digest already called")
}
pub fn createHashNative(name: &str) -> R<HashHandle> {
    Ok(HashHandle::wrap(Some(Hasher::new(md(name)?)?)))
}
pub fn hashUpdateNative(h: &HashHandle, b: &[u8]) -> R<()> {
    Ok(h.0.borrow_mut().as_mut().ok_or_else(closed)?.update(b)?)
}
pub fn hashUpdateTextNative(h: &HashHandle, s: &str, e: &str) -> R<()> {
    hashUpdateNative(h, &input(s, e))
}
pub fn hashDigestNative(h: &HashHandle) -> R<Vec<u8>> {
    Ok(h.0
        .borrow_mut()
        .take()
        .ok_or_else(closed)?
        .finish()?
        .to_vec())
}
pub fn hashDigestTextNative(h: &HashHandle, e: &str) -> R<String> {
    output(&hashDigestNative(h)?, e)
}
pub fn hashCopyNative(h: &HashHandle) -> R<HashHandle> {
    Ok(HashHandle::wrap(Some(
        h.0.borrow().as_ref().ok_or_else(closed)?.clone(),
    )))
}
pub fn createHmacNative(name: &str, key: &[u8]) -> R<HmacHandle> {
    let mut c = MdCtx::new()?;
    let p = PKey::hmac(key)?;
    c.digest_sign_init(
        Some(Md::from_nid(md(name)?.type_()).ok_or_else(closed)?),
        &p,
    )?;
    Ok(HmacHandle::wrap(Some(c)))
}
pub fn hmacUpdateNative(h: &HmacHandle, b: &[u8]) -> R<()> {
    Ok(h.0
        .borrow_mut()
        .as_mut()
        .ok_or_else(closed)?
        .digest_sign_update(b)?)
}
pub fn hmacUpdateTextNative(h: &HmacHandle, s: &str, e: &str) -> R<()> {
    hmacUpdateNative(h, &input(s, e))
}
pub fn hmacDigestNative(h: &HmacHandle) -> R<Vec<u8>> {
    let mut out = vec![];
    if let Some(mut c) = h.0.borrow_mut().take() {
        c.digest_sign_final_to_vec(&mut out)?;
    }
    Ok(out)
}
pub fn hmacDigestTextNative(h: &HmacHandle, e: &str) -> R<String> {
    output(&hmacDigestNative(h)?, e)
}
