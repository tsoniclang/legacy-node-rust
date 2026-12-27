use std::io;
pub fn maxLengthNative() -> u64 {
    u32::MAX as u64
}
pub fn stringMaxLengthNative() -> u32 {
    u32::MAX
}
pub fn isAsciiBytes(data: &[u8]) -> bool {
    data.is_ascii()
}
pub fn isUtf8Bytes(data: &[u8]) -> bool {
    str::from_utf8(data).is_ok()
}
fn name(s: &str) -> &'static str {
    for label in [
        "utf8",
        "utf16le",
        "ascii",
        "latin1",
        "hex",
        "base64",
        "base64url",
    ] {
        if s.eq_ignore_ascii_case(label) {
            return label;
        }
    }
    if s.eq_ignore_ascii_case("utf-8") {
        "utf8"
    } else if ["utf-16le", "ucs2", "ucs-2"]
        .iter()
        .any(|v| s.eq_ignore_ascii_case(v))
    {
        "utf16le"
    } else if s.eq_ignore_ascii_case("binary") {
        "latin1"
    } else {
        ""
    }
}
pub fn byteLengthText(text: &str, encoding: &str) -> u32 {
    (match name(encoding) {
        "ascii" | "latin1" => text.chars().count(),
        "utf16le" => text.encode_utf16().count() * 2,
        "hex" => text.len() / 2,
        "base64" | "base64url" => {
            let n = text.len()
                - text
                    .bytes()
                    .rev()
                    .take(2)
                    .take_while(|&c| c == b'=')
                    .count();
            n * 3 / 4
        }
        _ => text.len(),
    }) as u32
}
fn base64(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut pending, mut bits) = (0u16, 0);
    for b in text.bytes() {
        let d = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            _ => continue,
        };
        pending = pending << 6 | u16::from(d);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((pending >> bits) as u8);
            pending &= (1 << bits) - 1;
        }
    }
    out
}
pub fn encodeText(text: &str, encoding: &str) -> Vec<u8> {
    match encoding {
        "ascii" | "latin1" => text.chars().map(|c| c as u32 as u8).collect(),
        "utf16le" => text.encode_utf16().flat_map(u16::to_le_bytes).collect(),
        "hex" => text
            .as_bytes()
            .chunks_exact(2)
            .map_while(|p| {
                let a = (p[0] as char).to_digit(16)?;
                let b = (p[1] as char).to_digit(16)?;
                Some((16 * a + b) as u8)
            })
            .collect(),
        "base64" | "base64url" => base64(text),
        _ => text.as_bytes().to_vec(),
    }
}
fn invalid(s: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, s.to_owned())
}
pub fn transcodeBytes(data: &[u8], source: &str, destination: &str) -> io::Result<Vec<u8>> {
    if data.is_empty() {
        return Ok(Vec::new());
    }
    let from = name(source);
    let to = name(destination);
    let valid = ["utf8", "utf16le", "ascii", "latin1"];
    if !valid.contains(&from) || !valid.contains(&to) {
        return Err(invalid("U_ILLEGAL_ARGUMENT_ERROR: unsupported transcoding"));
    }
    let text = match from {
        "utf8" if to == "utf16le" => str::from_utf8(data)
            .map_err(|_| invalid("U_INVALID_CHAR_FOUND: invalid UTF-8 source"))?
            .to_owned(),
        "utf8" => String::from_utf8_lossy(data).into_owned(),
        "utf16le" => {
            let units: Vec<_> = data
                .chunks_exact(2)
                .map(|p| u16::from_le_bytes([p[0], p[1]]))
                .collect();
            if to == "utf8" {
                if units.is_empty() {
                    return Err(invalid("U_INVALID_CHAR_FOUND: incomplete UTF-16LE source"));
                }
                String::from_utf16(&units)
                    .map_err(|_| invalid("U_INVALID_CHAR_FOUND: invalid UTF-16LE source"))?
            } else {
                let mut s = String::from_utf16_lossy(&units);
                if to == "utf16le" && data.len() % 2 == 1 {
                    s.push(char::REPLACEMENT_CHARACTER)
                }
                s
            }
        }
        _ => data
            .iter()
            .map(|&b| {
                if from == "ascii" && to != "utf16le" && b >= 128 {
                    char::REPLACEMENT_CHARACTER
                } else {
                    b as char
                }
            })
            .collect(),
    };
    if to == "ascii" || to == "latin1" {
        let max = if to == "ascii" { 127 } else { 255 };
        return Ok(text
            .chars()
            .map(|c| if c as u32 > max { b'?' } else { c as u8 })
            .collect());
    }
    Ok(encodeText(&text, to))
}
