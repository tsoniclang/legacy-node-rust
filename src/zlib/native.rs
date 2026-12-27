#[path = "deflate.rs"]
mod deflate;
#[path = "filters.rs"]
mod filters;
use filters::Engine;
use std::io::{Error, Result};
pub struct Options {
    method: String,
    chunk: usize,
    maximum: usize,
    level: Option<i32>,
    strategy: Option<i32>,
    window: Option<i32>,
    memory: Option<i32>,
    quality: Option<i32>,
    mode: Option<i32>,
    finish: Option<i32>,
    flush: Option<i32>,
}
impl Options {
    pub fn new(method: &str, chunk: Option<u32>, maximum: Option<i64>) -> Self {
        Self {
            method: method.into(),
            chunk: chunk.unwrap_or(16384) as usize,
            maximum: maximum.unwrap_or(u32::MAX as i64).clamp(0, u32::MAX as i64) as usize,
            level: None,
            strategy: None,
            window: None,
            memory: None,
            quality: None,
            mode: None,
            finish: None,
            flush: None,
        }
    }
    pub fn tune(&mut self, l: Option<i32>, s: Option<i32>, w: Option<i32>, m: Option<i32>) {
        self.level = l;
        self.strategy = s;
        self.window = w;
        self.memory = m
    }
    pub fn framing(&mut self, q: Option<i32>, m: Option<i32>, f: Option<i32>, flush: Option<i32>) {
        self.quality = q;
        self.mode = m;
        self.finish = f;
        self.flush = flush
    }
}
pub fn crc32Native(data: &[u8], value: u32) -> u32 {
    data.chunks(u32::MAX as usize).fold(value, |v, b| {
        // Each slice is live for the call and its length fits zlib's uInt.
        unsafe { libz_sys::crc32(v.into(), b.as_ptr(), b.len() as u32) as u32 }
    })
}
struct Cursor {
    offset: usize,
    finish: bool,
    done: bool,
}
pub struct NativeCodec {
    engine: Engine,
    chunk: usize,
    data: Vec<u8>,
    cursor: Cursor,
    output: Option<Vec<u8>>,
}
impl NativeCodec {
    pub fn new(o: &Options, supplied: bool, dictionary: Vec<u8>) -> Result<Self> {
        if o.chunk == 0 {
            return Err(Error::other("ERR_OUT_OF_RANGE: Invalid chunk size"));
        }
        Ok(Self {
            engine: Engine::new(o, supplied.then_some(dictionary))?,
            chunk: o.chunk,
            data: vec![],
            cursor: Cursor {
                offset: 0,
                finish: false,
                done: true,
            },
            output: None,
        })
    }
    pub fn take(&mut self) -> Option<Vec<u8>> {
        self.output.take()
    }
    fn next(&mut self, data: &[u8]) -> Result<Option<Vec<u8>>> {
        if self.cursor.done {
            return Ok(None);
        }
        let mut block = Vec::with_capacity(self.chunk);
        loop {
            let before = self.cursor.offset;
            let written = self.engine.process(data, &mut self.cursor, &mut block, self.chunk)?;
            if written != 0 {
                block.truncate(written);
                return Ok(Some(block));
            }
            if self.cursor.done {
                return Ok(None);
            }
            if before == self.cursor.offset {
                return Err(Error::other("Z_BUF_ERROR: unexpected end of file"));
            }
        }
    }
}
pub fn sync(o: &Options, data: &[u8], supplied: bool, dictionary: &[u8]) -> Result<Vec<u8>> {
    let mut state = NativeCodec::new(o, supplied, dictionary.to_vec())?;
    state.cursor = Cursor {
        offset: 0,
        finish: true,
        done: false,
    };
    let mut output = Vec::new();
    while let Some(block) = state.next(data)? {
        if block.len() > o.maximum - output.len() {
            return Err(Error::other(
                "ERR_BUFFER_TOO_LARGE: The buffer exceeds maxOutputLength",
            ));
        }
        if output.is_empty() {
            output = block
        } else {
            output.extend(block)
        }
    }
    Ok(output)
}
pub async fn task(
    o: Options,
    data: Vec<u8>,
    supplied: bool,
    dictionary: Vec<u8>,
) -> Result<Vec<u8>> {
    tsonic_runtime::wait::work(move || sync(&o, &data, supplied, &dictionary))
        .map_err(Error::other)?
        .await
}
pub async fn step(
    mut state: NativeCodec,
    data: Option<Vec<u8>>,
    finish: bool,
) -> Result<NativeCodec> {
    tsonic_runtime::wait::work(move || {
        if let Some(input) = data {
            state.data = input;
            state.cursor = Cursor {
                offset: 0,
                finish,
                done: false,
            }
        }
        let input = std::mem::take(&mut state.data);
        state.output = state.next(&input)?;
        if state.output.is_some() {
            state.data = input
        }
        Ok(state)
    })
    .map_err(Error::other)?
    .await
}
