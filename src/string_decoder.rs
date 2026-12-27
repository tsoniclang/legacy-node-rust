pub struct NativeDecoder {
    encoding: String,
    carry: Vec<u8>,
}
impl NativeDecoder {
    pub fn new(encoding: &str) -> Self {
        Self {
            encoding: encoding.into(),
            carry: Vec::new(),
        }
    }
    pub fn read(&mut self, data: &[u8], finish: bool) -> String {
        let mut joined = std::mem::take(&mut self.carry);
        let bytes = if joined.is_empty() {
            data
        } else {
            joined.extend_from_slice(data);
            &joined
        };
        let end = if finish {
            bytes.len()
        } else {
            self.complete(bytes)
        };
        self.carry.extend_from_slice(&bytes[end..]);
        decode(&bytes[..end], &self.encoding)
    }
    fn complete(&self, b: &[u8]) -> usize {
        match self.encoding.as_str() {
            "base64" | "base64url" => b.len() / 3 * 3,
            "utf16le" => {
                let end = b.len() / 2 * 2;
                if end >= 2 && (0xd8..=0xdb).contains(&b[end - 1]) {
                    end - 2
                } else {
                    end
                }
            }
            "utf8" => {
                let start = b.len().saturating_sub(3);
                for i in start..b.len() {
                    if b[i] >= 0xc2
                        && str::from_utf8(&b[i..]).is_err_and(|e| e.error_len().is_none())
                    {
                        return i;
                    }
                }
                b.len()
            }
            _ => b.len(),
        }
    }
}
pub(crate) fn decode(data: &[u8], encoding: &str) -> String {
    match encoding {
        "hex" => {
            let mut out = String::with_capacity(data.len() * 2);
            for b in data {
                const HEX: &[u8] = b"0123456789abcdef";
                out.push(HEX[(b >> 4) as usize] as char);
                out.push(HEX[(b & 15) as usize] as char);
            }
            out
        }
        "ascii" => data.iter().map(|b| (b & 127) as char).collect(),
        "latin1" => data.iter().map(|&b| b as char).collect(),
        "utf16le" => char::decode_utf16(
            data.chunks_exact(2)
                .map(|p| u16::from_le_bytes([p[0], p[1]])),
        )
        .map(|r| r.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect(),
        "base64" | "base64url" => crate::text_base64::encodeBytes(data, encoding == "base64url"),
        _ => String::from_utf8_lossy(data).into_owned(),
    }
}
