use super::{Cursor, Error, Options, Result, deflate::Deflate};
use brotli::{
    BrotliDecompressStream, BrotliResult, BrotliState,
    enc::{
        StandardAlloc,
        encode::{BrotliEncoderOperation::*, BrotliEncoderParameter::*, BrotliEncoderStateStruct},
    },
};
use zstd_safe::{CCtx, CParameter, DCtx, InBuffer, OutBuffer, zstd_sys::ZSTD_EndDirective::*};
type Alloc = StandardAlloc;
pub(super) enum Engine {
    Z(Deflate),
    Br(Box<BrotliEncoderStateStruct<Alloc>>),
    Unbr(Box<BrotliState<Alloc, Alloc, Alloc>>, usize, bool),
    Zstd(CCtx<'static>),
    Unzstd(DCtx<'static>, bool),
}
fn zerror(code: usize) -> Error {
    Error::other(zstd_safe::get_error_name(code))
}
impl Engine {
    pub(super) fn new(o: &Options, d: Option<Vec<u8>>) -> Result<Self> {
        Ok(match o.method.as_str() {
            "brotliCompress" => {
                let mut b = BrotliEncoderStateStruct::new(Alloc::default());
                for (p, v) in [
                    (BROTLI_PARAM_QUALITY, o.quality),
                    (BROTLI_PARAM_MODE, o.mode),
                    (BROTLI_PARAM_LGWIN, o.window),
                ] {
                    if let Some(v) = v
                        && !b.set_parameter(p, v as u32)
                    {
                        return Err(Error::other("Invalid Brotli parameter"));
                    }
                }
                Self::Br(Box::new(b))
            }
            "brotliDecompress" => Self::Unbr(
                Box::new(BrotliState::new_strict(
                    Alloc::default(),
                    Alloc::default(),
                    Alloc::default(),
                )),
                0,
                false,
            ),
            "zstdCompress" => {
                let mut z = CCtx::try_create()
                    .ok_or_else(|| Error::other("Cannot allocate Zstd encoder"))?;
                if let Some(l) = o.level {
                    z.set_parameter(CParameter::CompressionLevel(l))
                        .map_err(zerror)?;
                }
                Self::Zstd(z)
            }
            "zstdDecompress" => Self::Unzstd(
                DCtx::try_create().ok_or_else(|| Error::other("Cannot allocate Zstd decoder"))?,
                false,
            ),
            _ => Self::Z(Deflate::open(o, d)?),
        })
    }
    pub(super) fn process(&mut self, data: &[u8], c: &mut Cursor, out: &mut [u8]) -> Result<usize> {
        let mut n = data.len() - c.offset;
        let mut space = out.len();
        let mut written = 0;
        match self {
            Self::Z(z) => return z.process(data, c, out),
            Self::Br(b) => {
                let op = if c.finish {
                    BROTLI_OPERATION_FINISH
                } else {
                    BROTLI_OPERATION_PROCESS
                };
                if !b.compress_stream(
                    op,
                    &mut n,
                    data,
                    &mut c.offset,
                    &mut space,
                    out,
                    &mut written,
                    &mut None,
                    &mut |_, _, _, _| {},
                ) {
                    return Err(Error::other("Brotli compression failed"));
                }
                c.done = if c.finish {
                    b.is_finished()
                } else {
                    n == 0 && !b.has_more_output()
                }
            }
            Self::Unbr(b, total, end) => {
                if *end {
                    c.done = true;
                    return Ok(0);
                }
                match BrotliDecompressStream(
                    &mut n,
                    &mut c.offset,
                    data,
                    &mut space,
                    &mut written,
                    out,
                    total,
                    b,
                ) {
                    BrotliResult::ResultSuccess => {
                        *end = true;
                        c.done = true
                    }
                    BrotliResult::NeedsMoreInput if !c.finish => c.done = true,
                    BrotliResult::NeedsMoreOutput => (),
                    _ => return Err(Error::other("Brotli decompression failed")),
                }
            }
            _ => return self.zstd(data, c, out),
        }
        Ok(written)
    }
    fn zstd(&mut self, data: &[u8], c: &mut Cursor, out: &mut [u8]) -> Result<usize> {
        let mut input = InBuffer {
            src: data,
            pos: c.offset,
        };
        let length = out.len();
        let mut output = OutBuffer::around(out);
        match self {
            Self::Zstd(z) => {
                let op = if c.finish {
                    ZSTD_e_end
                } else {
                    ZSTD_e_continue
                };
                let left = z
                    .compress_stream2(&mut output, &mut input, op)
                    .map_err(zerror)?;
                c.done = input.pos == data.len() && (!c.finish || left == 0)
            }
            Self::Unzstd(z, boundary) => {
                if *boundary && input.pos == data.len() {
                    c.done = true;
                    return Ok(0);
                }
                *boundary = z
                    .decompress_stream(&mut output, &mut input)
                    .map_err(zerror)?
                    == 0;
                if input.pos == data.len() {
                    c.done = *boundary || (!c.finish && output.pos() < length);
                    if !c.done && output.pos() < length {
                        return Err(Error::other("Z_BUF_ERROR: unexpected end of file"));
                    }
                }
            }
            _ => unreachable!(),
        }
        c.offset = input.pos;
        Ok(output.pos())
    }
}
