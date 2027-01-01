use std::io;
use std::ops::Range;
use std::pin::Pin;
use std::task::Poll;

use bytes::{Bytes, BytesMut};
use httparse::{EMPTY_HEADER, ParserConfig, Status};
use pirap_application::ports::SendError;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf, ReadHalf, WriteHalf};

use crate::body::{Feed, Tally};
use crate::headers::{Headers, all, find, has_word, is_chunked, text_of};

const BLOCK: usize = 64 * 1024;
const LONGEST_HEAD: usize = 1024 * 1024;
const LONGEST_LINE: usize = 16 * 1024;
const MOST_HEADERS: usize = 1024;

pub trait Io: AsyncRead + AsyncWrite + Send + Unpin {}

impl<T: AsyncRead + AsyncWrite + Send + Unpin> Io for T {}

pub type AnyIo = Box<dyn Io>;

pub struct Wire {
    read: ReadHalf<AnyIo>,
    write: WriteHalf<AnyIo>,
    buffer: BytesMut,
}

impl Wire {
    pub fn new(io: AnyIo) -> Self {
        let (read, write) = tokio::io::split(io);
        Self {
            read,
            write,
            buffer: BytesMut::new(),
        }
    }

    pub async fn is_quiet(&mut self) -> bool {
        if !self.buffer.is_empty() {
            return false;
        }
        let mut byte = [0; 1];
        let read = &mut self.read;
        std::future::poll_fn(move |cx| {
            let mut byte = ReadBuf::new(&mut byte);
            Poll::Ready(Pin::new(&mut *read).poll_read(cx, &mut byte).is_pending())
        })
        .await
    }

    pub fn into_io(self) -> Option<AnyIo> {
        self.buffer
            .is_empty()
            .then(|| self.read.unsplit(self.write))
    }

    pub async fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.write.write_all(bytes).await?;
        self.write.flush().await
    }

    pub async fn read_head(&mut self, is_strict: bool) -> Result<Head, Fault> {
        read_head(&mut self.read, &mut self.buffer, is_strict).await
    }

    pub fn split(self) -> (WriteHalf<AnyIo>, Reading) {
        let reading = Reading {
            read: self.read,
            buffer: self.buffer,
            framing: Framing::Nothing,
            is_strict: false,
            can_be_kept: false,
            ended_without_a_goodbye: false,
        };
        (self.write, reading)
    }

    pub fn join(write: WriteHalf<AnyIo>, reading: Reading) -> Self {
        Self {
            read: reading.read,
            write,
            buffer: reading.buffer,
        }
    }
}

#[derive(Debug)]
pub enum Fault {
    Lost(io::Error),
    Ended { is_silent: bool },
    Broken(String),
}

impl From<Fault> for SendError {
    fn from(fault: Fault) -> Self {
        match fault {
            Fault::Lost(error) => lost(&error),
            Fault::Ended { .. } => Self::ConnectionLost,
            Fault::Broken(reason) => Self::BadAnswer(reason),
        }
    }
}

fn broken(reason: &str) -> Fault {
    Fault::Broken(reason.to_owned())
}

fn tls_reasons(error: &io::Error) -> Option<String> {
    error
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<openssl::ssl::Error>())
        .and_then(openssl::ssl::Error::ssl_error)
        .and_then(crate::tls::known_reasons)
}

fn is_a_tls_end_without_goodbye(error: &io::Error) -> bool {
    tls_reasons(error).is_some_and(|reasons| reasons.contains("unexpected eof"))
}

pub fn lost(error: &io::Error) -> SendError {
    match tls_reasons(error) {
        Some(reasons) if !is_a_tls_end_without_goodbye(error) => SendError::Tls(reasons),
        Some(_) | None => SendError::ConnectionLost,
    }
}

pub fn request_head(method: &str, target: &str, headers: &[(String, String)]) -> Vec<u8> {
    let mut head = format!("{method} {target} HTTP/1.1\r\n");
    for (name, value) in headers {
        head.push_str(name);
        head.push_str(": ");
        head.push_str(value);
        head.push_str("\r\n");
    }
    head.push_str("\r\n");
    head.into_bytes()
}

pub enum UploadFault {
    Body(SendError),
    Wire,
}

pub async fn upload(
    mut write: WriteHalf<AnyIo>,
    head: Vec<u8>,
    mut feed: Feed,
    is_chunked: bool,
    tally: Tally,
) -> Result<WriteHalf<AnyIo>, UploadFault> {
    let mut block = head;
    let is_lost = |_: io::Error| UploadFault::Wire;
    while let Some(bytes) = feed.next().await.map_err(UploadFault::Body)? {
        if is_chunked {
            block.extend_from_slice(format!("{:x}\r\n", bytes.len()).as_bytes());
        }
        let start = block.len();
        block.extend_from_slice(&bytes);
        let of_the_body = start..block.len();
        if is_chunked {
            block.extend_from_slice(b"\r\n");
        }
        write_counting(&mut write, &block, of_the_body, &tally)
            .await
            .map_err(is_lost)?;
        block.clear();
    }
    if is_chunked {
        block.extend_from_slice(b"0\r\n\r\n");
    }
    write.write_all(&block).await.map_err(is_lost)?;
    write.flush().await.map_err(is_lost)?;
    Ok(write)
}

async fn write_counting(
    write: &mut WriteHalf<AnyIo>,
    block: &[u8],
    of_the_body: Range<usize>,
    tally: &Tally,
) -> io::Result<()> {
    let body_in = |written: usize| written.clamp(of_the_body.start, of_the_body.end);
    let mut written = 0;
    while written < block.len() {
        let more = write.write(&block[written..]).await?;
        if more == 0 {
            return Err(io::ErrorKind::WriteZero.into());
        }
        tally.add((body_in(written + more) - body_in(written)) as u64);
        written += more;
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Head {
    pub status: u16,
    pub reason: String,
    pub http: &'static str,
    pub headers: Headers,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Framing {
    Nothing,
    Length(u64),
    ChunkSize,
    Chunk(u64),
    ChunkEnd,
    Trailers,
    UntilClose,
}

pub struct Reading {
    read: ReadHalf<AnyIo>,
    buffer: BytesMut,
    framing: Framing,
    is_strict: bool,
    can_be_kept: bool,
    ended_without_a_goodbye: bool,
}

async fn read_more(read: &mut ReadHalf<AnyIo>, buffer: &mut BytesMut) -> Result<usize, Fault> {
    buffer.reserve(BLOCK);
    read.read_buf(buffer).await.map_err(Fault::Lost)
}

async fn read_head(
    read: &mut ReadHalf<AnyIo>,
    buffer: &mut BytesMut,
    is_strict: bool,
) -> Result<Head, Fault> {
    let mut is_silent = buffer.is_empty();
    loop {
        if let Some((head, size)) = parse_head(buffer, is_strict).map_err(Fault::Broken)? {
            let _ = buffer.split_to(size);
            is_silent = false;
            if head.status >= 200 || head.status == 101 {
                return Ok(head);
            }
            continue;
        }
        if buffer.len() > LONGEST_HEAD {
            return Err(broken("the headers are longer than 1 MB"));
        }
        match read_more(read, buffer).await {
            Ok(0) => return Err(Fault::Ended { is_silent }),
            Ok(_) => is_silent = false,
            Err(Fault::Lost(error)) if is_silent && lost(&error) == SendError::ConnectionLost => {
                return Err(Fault::Ended { is_silent });
            }
            Err(fault) => return Err(fault),
        }
    }
}

impl Reading {
    pub async fn head(&mut self, method: &str, is_strict: bool) -> Result<Head, Fault> {
        self.is_strict = is_strict;
        let head = read_head(&mut self.read, &mut self.buffer, is_strict).await?;
        self.framing = framing(method, &head).map_err(Fault::Broken)?;
        self.can_be_kept = head.status != 101
            && self.framing != Framing::UntilClose
            && !says_twice_where_the_body_ends(&head.headers)
            && !has_word(&head.headers, "Connection", "close")
            && (head.http == "HTTP/1.1" || has_word(&head.headers, "Connection", "keep-alive"));
        Ok(head)
    }

    pub fn ended_without_a_goodbye(&self) -> bool {
        self.ended_without_a_goodbye
    }

    pub fn may_be_kept_later(&self) -> bool {
        self.can_be_kept
    }

    pub fn is_at_the_end_of_the_answer(&self) -> bool {
        self.framing == Framing::Nothing && self.buffer.is_empty()
    }

    pub async fn next(&mut self) -> Result<Option<Bytes>, Fault> {
        loop {
            match self.framing {
                Framing::Nothing | Framing::Length(0) => {
                    self.framing = Framing::Nothing;
                    return Ok(None);
                }
                Framing::Length(left) => {
                    let bytes = self.take(left).await?;
                    self.framing = Framing::Length(left - bytes.len() as u64);
                    return Ok(Some(bytes));
                }
                Framing::Chunk(0) => self.framing = Framing::ChunkEnd,
                Framing::Chunk(left) => {
                    let bytes = self.take(left).await?;
                    self.framing = Framing::Chunk(left - bytes.len() as u64);
                    return Ok(Some(bytes));
                }
                Framing::ChunkEnd => {
                    if !self.line().await?.is_empty() {
                        return Err(broken("a chunk is longer than it says"));
                    }
                    self.framing = Framing::ChunkSize;
                }
                Framing::ChunkSize => {
                    let line = self.line().await?;
                    self.framing = match chunk_size(&line, self.is_strict) {
                        Some(0) => Framing::Trailers,
                        Some(size) => Framing::Chunk(size),
                        None => return Err(broken("the size of a chunk is not a number")),
                    };
                }
                Framing::Trailers => {
                    let mut left = LONGEST_HEAD;
                    loop {
                        let size = self.line().await?.len();
                        if size == 0 {
                            break;
                        }
                        left = left
                            .checked_sub(size)
                            .ok_or_else(|| broken("the trailers are longer than 1 MB"))?;
                    }
                    self.framing = Framing::Nothing;
                }
                Framing::UntilClose => {
                    if self.buffer.is_empty() && self.is_at_the_end().await? {
                        self.framing = Framing::Nothing;
                        return Ok(None);
                    }
                    return Ok(Some(self.buffer.split().freeze()));
                }
            }
        }
    }

    async fn is_at_the_end(&mut self) -> Result<bool, Fault> {
        match read_more(&mut self.read, &mut self.buffer).await {
            Ok(read) => Ok(read == 0),
            Err(Fault::Lost(error)) if !self.is_strict && is_a_tls_end_without_goodbye(&error) => {
                self.ended_without_a_goodbye = true;
                Ok(true)
            }
            Err(fault) => Err(fault),
        }
    }

    async fn take(&mut self, most: u64) -> Result<Bytes, Fault> {
        if self.buffer.is_empty() {
            self.read_on().await?;
        }
        let most = usize::try_from(most).unwrap_or(usize::MAX);
        let size = self.buffer.len().min(most);
        Ok(self.buffer.split_to(size).freeze())
    }

    async fn read_on(&mut self) -> Result<(), Fault> {
        match read_more(&mut self.read, &mut self.buffer).await? {
            0 => Err(Fault::Ended { is_silent: false }),
            _ => Ok(()),
        }
    }

    async fn line(&mut self) -> Result<Bytes, Fault> {
        loop {
            if let Some(end) = self.buffer.iter().position(|&byte| byte == b'\n') {
                let mut line = self.buffer.split_to(end + 1).freeze();
                line.truncate(end);
                if line.last() == Some(&b'\r') {
                    line.truncate(end - 1);
                } else if self.is_strict {
                    return Err(broken("a line of the body ends without a carriage return"));
                }
                return Ok(line);
            }
            if self.buffer.len() > LONGEST_LINE {
                return Err(broken("a line of the body is longer than 16 KB"));
            }
            self.read_on().await?;
        }
    }
}

fn chunk_size(line: &[u8], is_strict: bool) -> Option<u64> {
    let line = std::str::from_utf8(line).ok()?;
    let digits = line.split_once(';').map_or(line, |(digits, _)| digits);
    let digits = if is_strict { digits } else { digits.trim() };
    let is_a_number = !digits.is_empty() && digits.bytes().all(|digit| digit.is_ascii_hexdigit());
    is_a_number
        .then(|| u64::from_str_radix(digits, 16).ok())
        .flatten()
}

fn framing(method: &str, head: &Head) -> Result<Framing, String> {
    if method == "HEAD" || matches!(head.status, 100..=199 | 204 | 304) {
        return Ok(Framing::Nothing);
    }
    if is_chunked(&head.headers) {
        return Ok(Framing::ChunkSize);
    }
    if changes_the_transfer(&head.headers) {
        return Ok(Framing::UntilClose);
    }
    Ok(lengths(&head.headers)?.map_or(Framing::UntilClose, Framing::Length))
}

fn changes_the_transfer(headers: &[(String, String)]) -> bool {
    all(headers, "Transfer-Encoding")
        .flat_map(|value| value.split(','))
        .map(str::trim)
        .any(|coding| !coding.is_empty() && !coding.eq_ignore_ascii_case("identity"))
}

fn says_twice_where_the_body_ends(headers: &[(String, String)]) -> bool {
    find(headers, "Transfer-Encoding").is_some() && find(headers, "Content-Length").is_some()
}

fn lengths(headers: &[(String, String)]) -> Result<Option<u64>, String> {
    let mut found = None;
    for value in all(headers, "Content-Length").flat_map(|value| value.split(',')) {
        let value = value.trim();
        let length = value
            .bytes()
            .all(|digit| digit.is_ascii_digit())
            .then(|| value.parse::<u64>().ok())
            .flatten()
            .ok_or("Content-Length is not a number")?;
        if found.is_some_and(|earlier| earlier != length) {
            return Err("two Content-Length headers do not agree".to_owned());
        }
        found = Some(length);
    }
    Ok(found)
}

pub fn parse_head(bytes: &[u8], is_strict: bool) -> Result<Option<(Head, usize)>, String> {
    let mut config = ParserConfig::default();
    config
        .allow_spaces_after_header_name_in_responses(!is_strict)
        .allow_obsolete_multiline_headers_in_responses(!is_strict)
        .allow_multiple_spaces_in_response_status_delimiters(!is_strict)
        .allow_space_before_first_header_name(!is_strict)
        .ignore_invalid_headers_in_responses(!is_strict);
    let mut lines = vec![EMPTY_HEADER; MOST_HEADERS];
    let mut parsed = httparse::Response::new(&mut lines);
    let size = match config.parse_response(&mut parsed, bytes) {
        Ok(Status::Complete(size)) => size,
        Ok(Status::Partial) => return Ok(None),
        Err(error) => return Err(error.to_string()),
    };
    let head = Head {
        status: parsed.code.unwrap_or_default(),
        reason: reason_in(&bytes[..size]),
        http: if parsed.version == Some(0) {
            "HTTP/1.0"
        } else {
            "HTTP/1.1"
        },
        headers: parsed
            .headers
            .iter()
            .map(|header| (header.name.to_owned(), on_one_line(&text_of(header.value))))
            .collect(),
    };
    if head.status < 100 {
        return Err("the status is below 100".to_owned());
    }
    if is_strict {
        refuse_what_is_loose(&bytes[..size], &head)?;
    }
    Ok(Some((head, size)))
}

fn reason_in(head: &[u8]) -> String {
    let line = head
        .split(|&byte| byte == b'\n')
        .map(<[u8]>::trim_ascii)
        .find(|line| !line.is_empty())
        .unwrap_or_default();
    let after_version = text_of(line)
        .split_once(' ')
        .map(|(_, rest)| rest.trim_start().to_owned())
        .unwrap_or_default();
    after_version
        .split_once(' ')
        .map(|(_, reason)| reason.trim().to_owned())
        .unwrap_or_default()
}

fn on_one_line(value: &str) -> String {
    if value.contains(['\r', '\n']) {
        value
            .split(['\r', '\n'])
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    } else {
        value.to_owned()
    }
}

fn refuse_what_is_loose(bytes: &[u8], head: &Head) -> Result<(), String> {
    let refused = |reason: &str| Err(reason.to_owned());
    if !bytes.starts_with(b"HTTP/") {
        return refused("there is something before the status line");
    }
    let has_a_bare_line_feed = bytes
        .iter()
        .enumerate()
        .any(|(index, &byte)| byte == b'\n' && (index == 0 || bytes[index - 1] != b'\r'));
    if has_a_bare_line_feed {
        return refused("a header line ends without a carriage return");
    }
    if head.status > 599 {
        return refused("the status is above 599");
    }
    if says_twice_where_the_body_ends(&head.headers) {
        return refused("Content-Length and Transfer-Encoding are both there");
    }
    if all(&head.headers, "Content-Length").count() > 1 {
        return refused("Content-Length is there twice");
    }
    Ok(())
}
