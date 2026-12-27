use openssl::hash::{MessageDigest, hash};
use std::{fmt::Write, io};

pub fn digestBytes(name: &str, data: &[u8]) -> io::Result<String> {
    let digest = (!name.contains('\0'))
        .then(|| MessageDigest::from_name(name))
        .flatten()
        .ok_or_else(|| io::Error::other("Unknown digest"))?;
    let bytes = hash(digest, data)?;
    Ok(crate::string_decoder::decode(&bytes, "hex"))
}
pub fn digestText(name: &str, data: &str) -> io::Result<String> {
    digestBytes(name, data.as_bytes())
}
use crate::crypto_state::{err, work};
pub use crate::{crypto_hash::*, crypto_kdf::*, crypto_keys::*, crypto_transform::*};
use openssl::rand::rand_bytes;
use std::ffi::{CStr, c_char, c_void};
pub fn randomFillSyncNative(data: &mut [u8]) -> io::Result<()> {
    for chunk in data.chunks_mut(i32::MAX as usize) {
        rand_bytes(chunk)?;
    }
    Ok(())
}
pub async fn randomFillNative(mut data: Vec<u8>) -> io::Result<Vec<u8>> {
    work(move || {
        randomFillSyncNative(&mut data)?;
        Ok(data)
    })
    .await
}
pub fn randomList(n: u32) -> io::Result<Vec<u8>> {
    let mut b = vec![0; n as usize];
    randomFillSyncNative(&mut b)?;
    Ok(b)
}
pub fn nodeRandomInt(min: u32, max: u32) -> io::Result<u32> {
    if min >= max {
        return Err(err("ERR_OUT_OF_RANGE: Invalid random range"));
    }
    let mut n = openssl::bn::BigNum::new()?;
    openssl::bn::BigNum::from_u32(max - min)?.rand_range(&mut n)?;
    Ok(min + u32::from_be_bytes(n.to_vec_padded(4)?.try_into().unwrap()))
}
pub fn uuidText() -> io::Result<String> {
    let mut b = [0; 16];
    rand_bytes(&mut b)?;
    b[6] = b[6] & 15 | 64;
    b[8] = b[8] & 63 | 128;
    let mut s = String::new();
    for (i, v) in b.iter().enumerate() {
        if matches!(i, 4 | 6 | 8 | 10) {
            s.push('-')
        }
        let _ = write!(s, "{v:02x}");
    }
    Ok(s)
}
pub fn nodeTimingSafeEqual(a: &[u8], b: &[u8]) -> io::Result<bool> {
    if a.len() != b.len() {
        return Err(err(
            "ERR_CRYPTO_TIMING_SAFE_EQUAL_LENGTH: Input buffers must have the same byte length",
        ));
    }
    Ok(openssl::memcmp::eq(a, b))
}
#[repr(C)]
struct Name {
    kind: i32,
    alias: i32,
    name: *const c_char,
    data: *const c_void,
}
unsafe extern "C" {
    fn OBJ_NAME_do_all_sorted(
        kind: i32,
        visit: unsafe extern "C" fn(&Name, *mut c_void),
        ctx: *mut c_void,
    );
}
// OpenSSL passes a live terminated label and the exclusive enumeration context.
unsafe extern "C" fn collect(label: &Name, ctx: *mut c_void) {
    // The library lends the terminated label for this call. The caller owns the output vector.
    let _ = std::panic::catch_unwind(|| {
        let Some(out) = (unsafe { ctx.cast::<Vec<String>>().as_mut() }) else {
            return;
        };
        if !label.name.is_null() {
            out.push(
                unsafe { CStr::from_ptr(label.name) }
                    .to_string_lossy()
                    .into_owned(),
            );
        }
    });
}
fn names(hash: bool) -> Vec<String> {
    openssl::init();
    let mut out: Vec<String> = vec![];
    // Synchronous enumeration borrows out exclusively until the visitor returns.
    unsafe {
        OBJ_NAME_do_all_sorted(
            if hash { 1 } else { 2 },
            collect,
            std::ptr::from_mut(&mut out).cast(),
        )
    }
    out.retain(|n| {
        if hash {
            openssl::md::Md::fetch(None, n, None).is_ok()
        } else {
            openssl::cipher::Cipher::fetch(None, n, None).is_ok()
        }
    });
    out
}
pub fn nodeGetHashes() -> io::Result<Vec<String>> {
    Ok(names(true))
}
pub fn nodeGetCiphers() -> io::Result<Vec<String>> {
    Ok(names(false))
}
