use std::io::{self, Write};

use brotli_decompressor::DecompressorWriter;
use flate2::write::{DeflateDecoder, MultiGzDecoder, ZlibDecoder};
use pirap_application::ports::SendError;
use zstd::stream::raw::{Decoder as Zstd, InBuffer, Operation, OutBuffer};

use crate::headers::all;
use crate::watch::Watch;

pub const MOST_KEPT: usize = 100 * 1024 * 1024;

const BLOCK: usize = 32 * 1024;
const MOST_ENCODINGS: usize = 5;

pub struct Kept {
    pub body: Vec<u8>,
    pub size: u64,
}

struct Shelf {
    kept: Kept,
    watch: Watch,
}

impl Write for Shelf {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.watch.check().map_err(io::Error::other)?;
        let free = MOST_KEPT - self.kept.body.len();
        self.kept
            .body
            .extend_from_slice(&bytes[..bytes.len().min(free)]);
        self.kept.size += bytes.len() as u64;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

trait Stage: Write {
    fn finish(self: Box<Self>) -> io::Result<Kept>;
}

type Next = Box<dyn Stage>;

impl Stage for Shelf {
    fn finish(self: Box<Self>) -> io::Result<Kept> {
        Ok(self.kept)
    }
}

impl Stage for MultiGzDecoder<Next> {
    fn finish(self: Box<Self>) -> io::Result<Kept> {
        (*self).finish()?.finish()
    }
}

struct Brotli(DecompressorWriter<Next>);

impl Write for Brotli {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

impl Stage for Brotli {
    fn finish(mut self: Box<Self>) -> io::Result<Kept> {
        self.0.close()?;
        self.0
            .into_inner()
            .map_err(|_| io::Error::from(io::ErrorKind::UnexpectedEof))?
            .finish()
    }
}

struct ZstdStage {
    decoder: Zstd<'static>,
    next: Next,
    is_between_frames: bool,
}

impl Write for ZstdStage {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let mut input = InBuffer::around(bytes);
        let mut block = [0; BLOCK];
        loop {
            let mut output = OutBuffer::around(&mut block[..]);
            let hint = self.decoder.run(&mut input, &mut output)?;
            let made = output.pos();
            self.is_between_frames = hint == 0;
            self.next.write_all(&block[..made])?;
            if input.pos() == bytes.len() && (made < BLOCK || self.is_between_frames) {
                return Ok(bytes.len());
            }
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Stage for ZstdStage {
    fn finish(self: Box<Self>) -> io::Result<Kept> {
        if self.is_between_frames {
            self.next.finish()
        } else {
            Err(io::ErrorKind::UnexpectedEof.into())
        }
    }
}

enum Deflate {
    Unknown { first: Vec<u8>, next: Option<Next> },
    Zlib(ZlibDecoder<Next>),
    Raw(DeflateDecoder<Next>),
}

fn starts_like_zlib(first: u8, second: u8) -> bool {
    first & 0x0f == 8 && u16::from_be_bytes([first, second]).is_multiple_of(31)
}

impl Write for Deflate {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        match self {
            Self::Zlib(decoder) => decoder.write(bytes),
            Self::Raw(decoder) => decoder.write(bytes),
            Self::Unknown { first, next } => {
                first.extend_from_slice(bytes);
                if let [one, two, ..] = first[..]
                    && let Some(next) = next.take()
                {
                    let start = std::mem::take(first);
                    *self = if starts_like_zlib(one, two) {
                        Self::Zlib(ZlibDecoder::new(next))
                    } else {
                        Self::Raw(DeflateDecoder::new(next))
                    };
                    self.write_all(&start)?;
                }
                Ok(bytes.len())
            }
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Stage for Deflate {
    fn finish(self: Box<Self>) -> io::Result<Kept> {
        match *self {
            Self::Zlib(decoder) => decoder.finish()?.finish(),
            Self::Raw(decoder) => decoder.finish()?.finish(),
            Self::Unknown { .. } => Err(io::ErrorKind::UnexpectedEof.into()),
        }
    }
}

pub struct Reader {
    stages: Option<Next>,
    encodings: Vec<Encoding>,
    watch: Watch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Encoding {
    Gzip,
    Brotli,
    Zstd,
    Deflate,
}

fn encodings(headers: &[(String, String)]) -> Option<Vec<Encoding>> {
    all(headers, "Content-Encoding")
        .flat_map(|value| value.split(','))
        .map(|word| word.trim().to_ascii_lowercase())
        .filter(|word| !word.is_empty() && word != "identity")
        .map(|word| match word.as_str() {
            "gzip" | "x-gzip" => Some(Encoding::Gzip),
            "br" => Some(Encoding::Brotli),
            "zstd" => Some(Encoding::Zstd),
            "deflate" => Some(Encoding::Deflate),
            _ => None,
        })
        .collect()
}

impl Reader {
    pub fn new(headers: &[(String, String)], watch: &Watch) -> Result<Self, SendError> {
        let encodings = encodings(headers).unwrap_or_default();
        if encodings.len() > MOST_ENCODINGS {
            return Err(SendError::BadAnswer(
                "the body is compressed more than five times".to_owned(),
            ));
        }
        Ok(Self {
            stages: None,
            encodings,
            watch: watch.clone(),
        })
    }

    fn shelf(&self) -> Next {
        Box::new(Shelf {
            kept: Kept {
                body: Vec::new(),
                size: 0,
            },
            watch: self.watch.clone(),
        })
    }

    fn open(&self) -> io::Result<Next> {
        self.encodings
            .iter()
            .try_fold(self.shelf(), |next, encoding| {
                Ok(match encoding {
                    Encoding::Gzip => Box::new(MultiGzDecoder::new(next)) as Next,
                    Encoding::Brotli => Box::new(Brotli(DecompressorWriter::new(next, BLOCK))),
                    Encoding::Zstd => Box::new(ZstdStage {
                        decoder: Zstd::new()?,
                        next,
                        is_between_frames: true,
                    }),
                    Encoding::Deflate => Box::new(Deflate::Unknown {
                        first: Vec::new(),
                        next: Some(next),
                    }),
                })
            })
    }

    pub fn take(&mut self, bytes: &[u8]) -> Result<(), SendError> {
        if bytes.is_empty() {
            return Ok(());
        }
        let mut stages = match self.stages.take() {
            Some(stages) => stages,
            None => self.open().map_err(why)?,
        };
        stages.write_all(bytes).map_err(why)?;
        self.stages = Some(stages);
        Ok(())
    }

    pub fn finish(mut self) -> Result<Kept, SendError> {
        let stages = self.stages.take().unwrap_or_else(|| self.shelf());
        stages.finish().map_err(why)
    }
}

fn why(error: io::Error) -> SendError {
    error.downcast::<SendError>().unwrap_or_else(|_| {
        SendError::BadAnswer("the compressed body is broken or ends early".to_owned())
    })
}
