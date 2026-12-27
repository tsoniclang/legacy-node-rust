pub fn encodeBytes(data: &[u8], url: bool) -> String {
    let alphabet = if url {
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_"
    } else {
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
    };
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let n = u32::from_be_bytes([
            0,
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(alphabet[((n >> (18 - i * 6)) & 63) as usize] as char)
            } else if !url {
                out.push('=')
            }
        }
    }
    out
}
pub fn decodeText(text: &str, url: bool) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut bits, mut pending, mut pad) = (0, 0u16, 0);
    for b in text.bytes() {
        let digit = match b {
            9 | 10 | 12 | 13 | 32 if !url => continue,
            b'=' if !url && pad < 2 => {
                pad += 1;
                continue;
            }
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' if !url => 62,
            b'-' if url => 62,
            b'/' if !url => 63,
            b'_' if url => 63,
            _ => return None,
        };
        if pad != 0 {
            return None;
        }
        pending = pending << 6 | u16::from(digit);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((pending >> bits) as u8);
            pending &= (1 << bits) - 1;
        }
    }
    (bits != 6 && (pad == 0 || bits == pad * 2) && (!url || pending == 0)).then_some(out)
}
