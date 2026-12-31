use std::fmt::Write as _;
use std::fs;
use std::io::{self, ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use bytes::Bytes;
use openssl::hash::{Hasher, MessageDigest};
use pirap_application::ports::{Part, PartContent, Payload, SendError};
use tokio::io::AsyncReadExt;

use crate::headers::quoted_when_needed;
use crate::watch::Watch;
use crate::wire::Body;

const BLOCK: usize = 64 * 1024;
const UNKNOWN_CONTENT: &str = "application/octet-stream";
const FORM_CONTENT: &str = "application/x-www-form-urlencoded";

#[derive(Debug, Clone)]
enum Piece {
    Bytes(Bytes),
    File { path: PathBuf, size: u64 },
}

impl Piece {
    fn size(&self) -> u64 {
        match self {
            Self::Bytes(bytes) => bytes.len() as u64,
            Self::File { size, .. } => *size,
        }
    }
}

#[derive(Debug)]
pub struct Outgoing {
    pieces: Vec<Piece>,
    content_type: Option<String>,
    form: Option<Vec<(String, String)>>,
    watch: Watch,
}

impl Outgoing {
    pub fn nothing(watch: &Watch) -> Self {
        Self {
            pieces: Vec::new(),
            content_type: None,
            form: None,
            watch: watch.clone(),
        }
    }

    pub async fn of(payload: &Payload, boundary: &str, watch: &Watch) -> Result<Self, SendError> {
        let nothing = Self::nothing(watch);
        Ok(match payload {
            Payload::Empty => nothing,
            Payload::Bytes {
                content_type,
                bytes,
            } => Self {
                pieces: vec![Piece::Bytes(Bytes::copy_from_slice(bytes))],
                content_type: content_type.clone(),
                ..nothing
            },
            Payload::Form(rows) => Self {
                pieces: vec![Piece::Bytes(Bytes::from(form_text(rows)))],
                content_type: Some(FORM_CONTENT.to_owned()),
                form: Some(rows.clone()),
                ..nothing
            },
            Payload::Multipart(parts) => Self {
                pieces: multipart(parts, boundary).await?,
                content_type: Some(format!(
                    "multipart/form-data; boundary={}",
                    quoted_when_needed(boundary)
                )),
                ..nothing
            },
            Payload::Attached(path) => Self {
                pieces: vec![attached(path).await?],
                content_type: Some(content_type_of(path).to_owned()),
                ..nothing
            },
        })
    }

    pub fn is_empty(&self) -> bool {
        self.size() == 0
    }

    fn read_pieces(
        &self,
        mut take: impl FnMut(&[u8]) -> Result<bool, SendError>,
    ) -> Result<(), SendError> {
        for piece in &self.pieces {
            match piece {
                Piece::Bytes(bytes) => {
                    for block in bytes.chunks(BLOCK) {
                        self.watch.check()?;
                        if !take(block)? {
                            return Ok(());
                        }
                    }
                }
                Piece::File { path, size } => {
                    let mut file = fs::File::open(path).map_err(unreadable(path))?;
                    let mut block = vec![0; BLOCK];
                    let mut left = *size;
                    loop {
                        self.watch.check()?;
                        let read = file.read(&mut block).map_err(unreadable(path))?;
                        left = still_left(path, left, read)?;
                        if read == 0 {
                            break;
                        }
                        if !take(&block[..read])? {
                            return Ok(());
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

impl Body for Outgoing {
    fn size(&self) -> u64 {
        self.pieces.iter().map(Piece::size).sum()
    }

    fn content_type(&self) -> Option<&str> {
        self.content_type.as_deref()
    }

    fn digest(&self, kind: MessageDigest) -> Result<Vec<u8>, SendError> {
        self.digest_between(b"", b"", kind)
    }

    fn digest_between(
        &self,
        before: &[u8],
        after: &[u8],
        kind: MessageDigest,
    ) -> Result<Vec<u8>, SendError> {
        let failed = |_| SendError::BadCredentials("the body could not be hashed".to_owned());
        let mut hasher = Hasher::new(kind).map_err(failed)?;
        hasher.update(before).map_err(failed)?;
        self.read_pieces(|block| {
            hasher.update(block).map_err(failed)?;
            Ok(true)
        })?;
        hasher.update(after).map_err(failed)?;
        Ok(hasher.finish().map_err(failed)?.to_vec())
    }

    fn first_bytes(&self, most: usize) -> Result<Vec<u8>, SendError> {
        let mut first = Vec::new();
        self.read_pieces(|block| {
            let wanted = most - first.len();
            first.extend_from_slice(&block[..block.len().min(wanted)]);
            Ok(first.len() < most)
        })?;
        Ok(first)
    }

    fn form(&self) -> Option<&[(String, String)]> {
        self.form.as_deref()
    }
}

pub fn unreadable(path: &Path) -> impl Fn(io::Error) -> SendError + '_ {
    |error| changed(path, error.kind())
}

pub fn changed(path: &Path, kind: ErrorKind) -> SendError {
    SendError::Unreadable {
        path: path.to_owned(),
        kind,
    }
}

fn still_left(path: &Path, left: u64, read: usize) -> Result<u64, SendError> {
    if read == 0 && left > 0 {
        return Err(changed(path, ErrorKind::UnexpectedEof));
    }
    left.checked_sub(read as u64)
        .ok_or_else(|| changed(path, ErrorKind::InvalidData))
}

#[derive(Clone, Default)]
pub struct Tally(Arc<AtomicU64>);

impl Tally {
    pub fn add(&self, bytes: u64) {
        self.0.fetch_add(bytes, Ordering::Relaxed);
    }

    pub fn sum(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }
}

pub struct Feed {
    body: Arc<Outgoing>,
    piece: usize,
    offset: usize,
    file: Option<(tokio::fs::File, u64)>,
}

impl Feed {
    pub fn of(body: &Arc<Outgoing>) -> Self {
        Self {
            body: Arc::clone(body),
            piece: 0,
            offset: 0,
            file: None,
        }
    }

    pub async fn next(&mut self) -> Result<Option<Bytes>, SendError> {
        while let Some(piece) = self.body.pieces.get(self.piece) {
            let block = match piece {
                Piece::Bytes(bytes) => {
                    let end = bytes.len().min(self.offset + BLOCK);
                    let block = bytes.slice(self.offset..end);
                    self.offset = end;
                    block
                }
                Piece::File { path, size } => next_of_file(path, *size, &mut self.file).await?,
            };
            if !block.is_empty() {
                return Ok(Some(block));
            }
            self.piece += 1;
            self.offset = 0;
            self.file = None;
        }
        Ok(None)
    }
}

async fn next_of_file(
    path: &Path,
    size: u64,
    open: &mut Option<(tokio::fs::File, u64)>,
) -> Result<Bytes, SendError> {
    let (file, left) = match open {
        Some(open) => open,
        None => {
            let file = tokio::fs::File::open(path)
                .await
                .map_err(unreadable(path))?;
            open.insert((file, size))
        }
    };
    let mut block = Vec::with_capacity(BLOCK);
    let read = file.read_buf(&mut block).await.map_err(unreadable(path))?;
    *left = still_left(path, *left, read)?;
    if read > 0 && *left == 0 {
        let more = file.read(&mut [0; 1]).await.map_err(unreadable(path))?;
        still_left(path, 0, more)?;
    }
    Ok(Bytes::from(block))
}

pub fn refuse_what_is_not_a_file(path: &Path, facts: &fs::Metadata) -> Result<(), SendError> {
    if facts.is_dir() {
        Err(changed(path, ErrorKind::IsADirectory))
    } else if facts.is_file() {
        Ok(())
    } else {
        Err(changed(path, ErrorKind::InvalidInput))
    }
}

async fn attached(path: &Path) -> Result<Piece, SendError> {
    let facts = tokio::fs::metadata(path).await.map_err(unreadable(path))?;
    refuse_what_is_not_a_file(path, &facts)?;
    Ok(Piece::File {
        path: path.to_owned(),
        size: facts.len(),
    })
}

async fn multipart(parts: &[Part], boundary: &str) -> Result<Vec<Piece>, SendError> {
    let mut pieces = Vec::new();
    let mut text = String::new();
    for part in parts {
        let name = quoted(&part.name);
        let _ = write!(
            text,
            "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\""
        );
        let content_type = match (&part.content_type, &part.content) {
            (Some(typed), _) => Some(typed.as_str()),
            (None, PartContent::Attached(path)) => Some(content_type_of(path)),
            (None, PartContent::Text(_)) => None,
        };
        if let PartContent::Attached(path) = &part.content {
            let file_name = path.file_name().unwrap_or_default().to_string_lossy();
            let _ = write!(text, "; filename=\"{}\"", quoted(&file_name));
        }
        if let Some(content_type) = content_type {
            if content_type.contains(char::is_control) {
                return Err(SendError::BadHeader("Content-Type".to_owned()));
            }
            let _ = write!(text, "\r\nContent-Type: {content_type}");
        }
        text.push_str("\r\n\r\n");
        match &part.content {
            PartContent::Text(value) => text.push_str(value),
            PartContent::Attached(path) => {
                pieces.push(Piece::Bytes(Bytes::from(std::mem::take(&mut text))));
                pieces.push(attached(path).await?);
            }
        }
        text.push_str("\r\n");
    }
    let _ = write!(text, "--{boundary}--\r\n");
    pieces.push(Piece::Bytes(Bytes::from(text)));
    Ok(pieces)
}

fn quoted(name: &str) -> String {
    name.replace('"', "%22")
        .replace('\r', "%0D")
        .replace('\n', "%0A")
}

pub fn form_text(rows: &[(String, String)]) -> String {
    let mut text = String::new();
    for (index, (key, value)) in rows.iter().enumerate() {
        if index > 0 {
            text.push('&');
        }
        form_word(key, &mut text);
        text.push('=');
        form_word(value, &mut text);
    }
    text
}

fn form_word(word: &str, text: &mut String) {
    for byte in word.bytes() {
        match byte {
            b' ' => text.push('+'),
            _ if byte.is_ascii_alphanumeric() || b"*-._".contains(&byte) => {
                text.push(char::from(byte));
            }
            _ => {
                let _ = write!(text, "%{byte:02X}");
            }
        }
    }
}

pub fn content_type_of(path: &Path) -> &'static str {
    let ending = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    match ending.as_str() {
        "json" => "application/json",
        "xml" => "application/xml",
        "pdf" => "application/pdf",
        "zip" => "application/zip",
        "gz" => "application/gzip",
        "js" => "text/javascript",
        "yaml" | "yml" => "application/yaml",
        "txt" | "log" => "text/plain",
        "md" => "text/markdown",
        "csv" => "text/csv",
        "html" | "htm" => "text/html",
        "css" => "text/css",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "mp4" => "video/mp4",
        _ => UNKNOWN_CONTENT,
    }
}
