use encoding_rs::Encoding;
use std::io::{Error, Result};

pub fn legacyLabel(label: &str) -> Result<String> {
    Encoding::for_label_no_replacement(label.as_bytes())
        .map(|encoding| encoding.name().to_ascii_lowercase())
        .ok_or_else(|| {
            Error::other(format!(
                "ERR_ENCODING_NOT_SUPPORTED: The \"{label}\" encoding is not supported"
            ))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        intl_icu::common,
        util_decoder::{convert, converter},
    };

    #[test]
    fn canonical_labels_open_the_corresponding_decoder() -> Result<()> {
        for (input, name, byte, expected) in [
            (" ISO-8859-16 ", "iso-8859-16", 0xa4, "€"),
            ("X-User-Defined", "x-user-defined", 0x80, "\u{f780}"),
            ("sjis", "shift_jis", 0x41, "A"),
        ] {
            let resolved = legacyLabel(input)?;
            assert_eq!(resolved, name);
            let decoder = converter(&common(), &resolved, true)?;
            assert_eq!(convert(&decoder, &[byte], false)?, expected);
        }
        Ok(())
    }

    #[test]
    fn unknown_and_replacement_labels_preserve_the_input_in_the_error() {
        for label in ["", " Unknown ", "replacement", "iso-2022-cn"] {
            assert_eq!(
                legacyLabel(label).unwrap_err().to_string(),
                format!("ERR_ENCODING_NOT_SUPPORTED: The \"{label}\" encoding is not supported")
            );
        }
    }
}
