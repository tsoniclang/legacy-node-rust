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
    Unzstd(DCtx<'static>, Frame),
}
// Zstd permits another frame after an end marker. Once non-frame
// trailing data starts, ignore the tail, including any later chunks.
pub(super) enum Frame {
    Reading,
    Next([u8; 4], usize),
    Tail,
}

impl Frame {
    fn start(
        &mut self,
        z: &mut DCtx<'_>,
        input: &mut InBuffer<'_>,
        out: &mut [u8],
    ) -> Result<bool> {
        use zstd_safe::zstd_sys::{
            ZSTD_MAGIC_SKIPPABLE_MASK, ZSTD_MAGIC_SKIPPABLE_START, ZSTD_MAGICNUMBER,
        };
        let (prefix, len) = match self {
            Frame::Reading => return Ok(true),
            Frame::Tail => return Ok(false),
            Frame::Next(prefix, len) => (prefix, len),
        };
        let take = (4 - *len).min(input.src.len() - input.pos);
        prefix[*len..*len + take].copy_from_slice(&input.src[input.pos..input.pos + take]);
        *len += take;
        input.pos += take;
        if *len != 4 {
            return Ok(false);
        }
        let magic = u32::from_le_bytes(*prefix);
        if magic != ZSTD_MAGICNUMBER
            && magic & ZSTD_MAGIC_SKIPPABLE_MASK != ZSTD_MAGIC_SKIPPABLE_START
        {
            *self = Frame::Tail;
            return Ok(false);
        }
        // No complete frame fits in four bytes. Feed the saved magic first,
        // leaving the rest of this chunk in the caller's buffer.
        let mut header = InBuffer::around(prefix);
        z.decompress_stream(&mut OutBuffer::around(out), &mut header)
            .map_err(zerror)?;
        if header.pos != 4 {
            return Err(Error::other("Zstd frame header was not consumed"));
        }
        *self = Frame::Reading;
        Ok(true)
    }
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
                Frame::Reading,
            ),
            _ => Self::Z(Deflate::open(o, d)?),
        })
    }
    pub(super) fn process(
        &mut self,
        data: &[u8],
        c: &mut Cursor,
        block: &mut Vec<u8>,
        chunk: usize,
    ) -> Result<usize> {
        if let Self::Z(z) = self {
            let written = z.process(data, c, &mut block.spare_capacity_mut()[..chunk])?;
            // zlib initializes exactly chunk - avail_out bytes on success.
            // The caller supplies an empty block and retries only after zero output.
            unsafe { block.set_len(written) };
            return Ok(written);
        }
        // The Rust codecs require initialized slices.
        block.resize(chunk, 0);
        self.initialized(data, c, block.as_mut_slice())
    }

    fn initialized(&mut self, data: &[u8], c: &mut Cursor, out: &mut [u8]) -> Result<usize> {
        let mut n = data.len() - c.offset;
        let mut space = out.len();
        let mut written = 0;
        match self {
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
            Self::Unbr(..) => return self.decompress_brotli(data, c, out),
            _ => return self.zstd(data, c, out),
        }
        Ok(written)
    }
    fn decompress_brotli(&mut self, data: &[u8], c: &mut Cursor, out: &mut [u8]) -> Result<usize> {
        let Self::Unbr(b, total, end) = self else {
            unreachable!()
        };
        let mut n = data.len() - c.offset;
        let mut space = out.len();
        let mut written = 0;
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
        Ok(written)
    }

    fn zstd(&mut self, data: &[u8], c: &mut Cursor, out: &mut [u8]) -> Result<usize> {
        let mut input = InBuffer {
            src: data,
            pos: c.offset,
        };
        if let Self::Unzstd(z, frame) = self
            && !frame.start(z, &mut input, out)?
        {
            c.offset = data.len();
            c.done = true;
            return Ok(0);
        }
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
            Self::Unzstd(z, frame) => {
                let boundary = z
                    .decompress_stream(&mut output, &mut input)
                    .map_err(zerror)?
                    == 0;
                if boundary {
                    *frame = Frame::Next([0; 4], 0);
                }
                if input.pos == data.len() {
                    c.done = boundary || (!c.finish && output.pos() < length);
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
