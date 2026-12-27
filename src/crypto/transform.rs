use crate::crypto_state::*;
use openssl::symm::{Cipher, Crypter, Mode};
fn state() -> std::io::Error {
    err("ERR_CRYPTO_INVALID_STATE: Invalid state")
}
fn create(name: &str, key: &[u8], iv: &[u8], enc: bool) -> R<Transform> {
    let label = std::ffi::CString::new(name)?;
    // This lookup returns a static OpenSSL descriptor. Reject null before wrapping.
    let c = {
        let p = unsafe { openssl_sys::EVP_get_cipherbyname(label.as_ptr()) };
        if p.is_null() {
            return Err(err(&format!("ERR_CRYPTO_UNKNOWN_CIPHER: {name}")));
        }
        unsafe { Cipher::from_ptr(p) }
    };
    if key.len() != c.key_len() {
        return Err(err("ERR_CRYPTO_INVALID_KEYLEN: Invalid key length"));
    }
    // c holds the static descriptor returned by EVP_get_cipherbyname.
    const EVP_CIPH_FLAG_AEAD_CIPHER: u64 = 0x200000;
    let auth =
        unsafe { openssl_sys::EVP_CIPHER_get_flags(c.as_ptr()) } & EVP_CIPH_FLAG_AEAD_CIPHER != 0;
    if (!auth && iv.len() != c.iv_len().unwrap_or(0)) || (auth && iv.is_empty()) {
        return Err(err("ERR_CRYPTO_INVALID_IV: Invalid initialization vector"));
    }
    let mode = if enc { Mode::Encrypt } else { Mode::Decrypt };
    let ctx = Crypter::new(c, mode, key, c.iv_len().map(|_| iv))?;
    Ok(Transform {
        ctx: Some(ctx),
        size: c.block_size(),
        auth,
        tag: None,
        tagged: false,
    })
}
impl Transform {
    fn live(&mut self) -> R<&mut Crypter> {
        self.ctx.as_mut().ok_or_else(state)
    }
    fn update(&mut self, b: &[u8]) -> R<Vec<u8>> {
        let ctx = self
            .ctx
            .as_mut()
            .ok_or_else(|| err("Trying to add data in unsupported state"))?;
        let mut out = vec![0; b.len() + self.size];
        let n = ctx.update(b, &mut out)?;
        out.truncate(n);
        Ok(out)
    }
    fn finish(&mut self, enc: bool) -> R<Vec<u8>> {
        let mut ctx = self.ctx.take().ok_or_else(state)?;
        if self.auth && !enc && !self.tagged {
            return Err(err("Unsupported state or unable to authenticate data"));
        }
        let mut out = vec![0; self.size];
        let n = ctx.finalize(&mut out).map_err(|e| {
            if self.auth && !enc {
                err("Unsupported state or unable to authenticate data")
            } else {
                e.into()
            }
        })?;
        out.truncate(n);
        if enc && self.auth {
            let mut tag = vec![0; 16];
            ctx.get_tag(&mut tag)?;
            self.tag = Some(tag)
        }
        Ok(out)
    }
}
pub fn cipherGetAuthTagNative(h: &CipherHandle) -> R<Vec<u8>> {
    h.0.borrow().tag.clone().ok_or_else(state)
}
pub fn decipherSetAuthTagNative(h: &DecipherHandle, tag: &[u8]) -> R<()> {
    let mut t = h.0.borrow_mut();
    if !t.auth || t.tagged {
        return Err(state());
    }
    if tag.len() != 16 {
        return Err(err("ERR_CRYPTO_INVALID_AUTH_TAG: Expected a 16 byte tag"));
    }
    t.live()?.set_tag(tag)?;
    t.tagged = true;
    Ok(())
}

pub fn cipher(name: &str, key: &[u8], iv: &[u8]) -> R<CipherHandle> {
    Ok(CipherHandle::wrap(create(name, key, iv, true)?))
}
pub fn cipherUpdateDataNative(h: &CipherHandle, b: &[u8]) -> R<Vec<u8>> {
    h.0.borrow_mut().update(b)
}
pub fn cipherUpdateTextNative(h: &CipherHandle, s: &str) -> R<Vec<u8>> {
    cipherUpdateDataNative(h, s.as_bytes())
}
pub fn cipherUpdateTextEncodingNative(h: &CipherHandle, s: &str, e: &str) -> R<Vec<u8>> {
    cipherUpdateDataNative(h, &input(s, e))
}
pub fn cipherFinalNative(h: &CipherHandle) -> R<Vec<u8>> {
    h.0.borrow_mut().finish(true)
}
pub fn cipherFinalTextNative(h: &CipherHandle, e: &str) -> R<String> {
    output(&cipherFinalNative(h)?, e)
}
pub fn cipherSetAADNative(h: &CipherHandle, d: &[u8]) -> R<()> {
    let mut t = h.0.borrow_mut();
    if !t.auth {
        return Err(state());
    }
    Ok(t.live()?.aad_update(d)?)
}
pub fn cipherSetAutoPaddingNative(h: &CipherHandle, on: bool) -> R<()> {
    h.0.borrow_mut().live()?.pad(on);
    Ok(())
}

pub fn decipher(name: &str, key: &[u8], iv: &[u8]) -> R<DecipherHandle> {
    Ok(DecipherHandle::wrap(create(name, key, iv, false)?))
}
pub fn decipherUpdateDataNative(h: &DecipherHandle, b: &[u8]) -> R<Vec<u8>> {
    h.0.borrow_mut().update(b)
}
pub fn decipherUpdateTextNative(h: &DecipherHandle, s: &str) -> R<Vec<u8>> {
    decipherUpdateDataNative(h, s.as_bytes())
}
pub fn decipherUpdateTextEncodingNative(h: &DecipherHandle, s: &str, e: &str) -> R<Vec<u8>> {
    decipherUpdateDataNative(h, &input(s, e))
}
pub fn decipherFinalNative(h: &DecipherHandle) -> R<Vec<u8>> {
    h.0.borrow_mut().finish(false)
}
pub fn decipherFinalTextNative(h: &DecipherHandle, e: &str) -> R<String> {
    output(&decipherFinalNative(h)?, e)
}
pub fn decipherSetAADNative(h: &DecipherHandle, d: &[u8]) -> R<()> {
    let mut t = h.0.borrow_mut();
    if !t.auth {
        return Err(state());
    }
    Ok(t.live()?.aad_update(d)?)
}
pub fn decipherSetAutoPaddingNative(h: &DecipherHandle, on: bool) -> R<()> {
    h.0.borrow_mut().live()?.pad(on);
    Ok(())
}
