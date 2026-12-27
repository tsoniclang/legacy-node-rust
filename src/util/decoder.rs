use encoding_rs::{CoderResult, Decoder, DecoderResult, Encoding};
use std::{
    cell::RefCell,
    io::{Error, Result},
    rc::Rc,
};
struct State {
    encoding: &'static Encoding,
    decoder: Decoder,
    fatal: bool,
}
#[derive(Clone)]
pub struct LegacyDecoder(Rc<RefCell<State>>);
impl PartialEq for LegacyDecoder {
    fn eq(&self, b: &Self) -> bool {
        Rc::ptr_eq(&self.0, &b.0)
    }
}
pub fn converter(_: &crate::intl_icu::ICU, label: &str, fatal: bool) -> Result<LegacyDecoder> {
    let encoding = Encoding::for_label_no_replacement(label.as_bytes())
        .ok_or_else(|| Error::other(format!("ERR_ENCODING_NOT_SUPPORTED: {label}")))?;
    Ok(LegacyDecoder(Rc::new(RefCell::new(State {
        encoding,
        decoder: encoding.new_decoder_without_bom_handling(),
        fatal,
    }))))
}
pub fn convert(h: &LegacyDecoder, mut data: &[u8], stream: bool) -> Result<String> {
    let mut state = h.0.borrow_mut();
    let mut out = String::new();
    loop {
        out.reserve(
            state
                .decoder
                .max_utf8_buffer_length(data.len())
                .ok_or_else(|| Error::other("ERR_BUFFER_TOO_LARGE"))?,
        );
        let (done, n) = if state.fatal {
            let (r, n) = state
                .decoder
                .decode_to_string_without_replacement(data, &mut out, !stream);
            if matches!(r, DecoderResult::Malformed(..)) {
                state.decoder = state.encoding.new_decoder_without_bom_handling();
                return Err(Error::other(
                    "ERR_ENCODING_INVALID_ENCODED_DATA: The encoded data was not valid",
                ));
            }
            (r == DecoderResult::InputEmpty, n)
        } else {
            let (r, n, _) = state.decoder.decode_to_string(data, &mut out, !stream);
            (r == CoderResult::InputEmpty, n)
        };
        if done {
            break;
        }
        data = &data[n..];
    }
    if !stream {
        state.decoder = state.encoding.new_decoder_without_bom_handling()
    }
    Ok(out)
}
