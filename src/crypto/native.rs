use openssl::hash::{MessageDigest, hash};
use std::{fmt::Write, io};

pub fn digestBytes(name: &str, data: &[u8]) -> io::Result<String> {
    let digest = (!name.contains('\0'))
        .then(|| MessageDigest::from_name(name))
        .flatten()
        .ok_or_else(|| io::Error::other("Unknown digest"))?;
    let bytes = hash(digest, data)?;
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes.iter() {
        let _ = write!(out, "{b:02x}");
    }
    Ok(out)
}
pub fn digestText(name: &str, data: &str) -> io::Result<String> {
    digestBytes(name, data.as_bytes())
}
