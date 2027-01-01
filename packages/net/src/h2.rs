use std::future::{pending, poll_fn};
use std::io::{self, IoSlice};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock, Weak};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use bytes::Bytes;
use h2::client::{ResponseFuture, SendRequest};
use h2::{Ping, PingPong, Reason, RecvStream, SendStream};
use http::header::{HeaderName, HeaderValue};
use http::{Method, Request, Uri};
use pirap_application::ports::SendError;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::watch;

use crate::body::{Feed, Tally};
use crate::h1::{AnyIo, Head, UploadFault, lost};
use crate::headers::{Headers, find, text_of};
use crate::wire::Target;

const STREAM_WINDOW: u32 = 4 * 1024 * 1024;
const CONNECTION_WINDOW: u32 = 16 * 1024 * 1024;
const LONGEST_HEAD: u32 = 1024 * 1024;
const LONGEST_PLACE: usize = 65_534;
const MOST_WAITING_TO_GO_OUT: usize = 64 * 1024;
const PROOF_OF_LIFE_TAKES: Duration = Duration::from_millis(250);
const NOT_TOLD_YET: usize = usize::MAX - 1;
const MAY_ALLOW_NO_STREAM_FOR: Duration = Duration::from_secs(5);
const LOOKS_AGAIN_AFTER: Duration = Duration::from_millis(100);
const ONLY_IN_HTTP_1: [&str; 7] = [
    "connection",
    "host",
    "keep-alive",
    "proxy-connection",
    "te",
    "transfer-encoding",
    "upgrade",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Life {
    Sound,
    InDoubt,
    Dead,
}

struct Shared {
    life: watch::Sender<Life>,
    streams: AtomicUsize,
    has_answered: AtomicBool,
    reasons: Reasons,
}

#[derive(Clone)]
pub struct Connection {
    sender: SendRequest<Bytes>,
    shared: Arc<Shared>,
}

impl Connection {
    pub fn is_the_same_as(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.shared, &other.shared)
    }

    fn most_streams(&self) -> usize {
        let told = self.sender.current_max_send_streams();
        if self.shared.has_answered.load(Ordering::Acquire) {
            told
        } else {
            told.min(1)
        }
    }

    fn explain(&self, error: h2::Error) -> Fault {
        self.shared.reasons.explain(error)
    }

    pub fn take_a_seat(&self) -> Option<Seat> {
        let most = self.most_streams();
        self.shared
            .streams
            .try_update(Ordering::AcqRel, Ordering::Acquire, |taken| {
                (taken < most).then_some(taken + 1)
            })
            .ok()
            .map(|_| Seat(self.clone()))
    }

    pub async fn is_usable(&self) -> bool {
        let mut sender = self.sender.clone();
        let is_open =
            poll_fn(|cx| Poll::Ready(!matches!(sender.poll_ready(cx), Poll::Ready(Err(_))))).await;
        let mut life = self.shared.life.subscribe();
        is_open
            && life
                .wait_for(|life| *life != Life::InDoubt)
                .await
                .is_ok_and(|life| *life == Life::Sound)
    }

    fn doubt(&self) {
        self.shared.life.send_if_modified(|life| {
            let was_sound = *life == Life::Sound;
            if was_sound {
                *life = Life::InDoubt;
            }
            was_sound
        });
    }
}

pub struct Seat(Connection);

impl Seat {
    pub fn connection(&self) -> &Connection {
        &self.0
    }
}

impl Drop for Seat {
    fn drop(&mut self) {
        self.0.shared.streams.fetch_sub(1, Ordering::AcqRel);
    }
}

async fn prove_when_in_doubt(
    mut pings: PingPong,
    mut life: watch::Receiver<Life>,
    tell: Weak<Shared>,
) {
    while life.wait_for(|life| *life == Life::InDoubt).await.is_ok() {
        let answered = tokio::time::timeout(PROOF_OF_LIFE_TAKES, pings.ping(Ping::opaque())).await;
        let Some(tell) = tell.upgrade() else { return };
        if !matches!(answered, Ok(Ok(_))) {
            tell.life.send_replace(Life::Dead);
            return;
        }
        tell.life.send_replace(Life::Sound);
    }
}

pub struct Lent {
    connection: Connection,
    seat: Option<Seat>,
}

impl Lent {
    pub fn of(seat: Seat) -> Self {
        Self {
            connection: seat.connection().clone(),
            seat: Some(seat),
        }
    }

    pub fn connection(&self) -> &Connection {
        &self.connection
    }

    pub fn give_back(mut self) -> Option<Seat> {
        self.seat.take()
    }
}

impl Drop for Lent {
    fn drop(&mut self) {
        if self.seat.is_some() {
            self.connection.doubt();
        }
    }
}

#[derive(Debug)]
pub struct Fault {
    pub error: SendError,
    pub was_never_read: bool,
    pub needs_http_1: bool,
}

#[derive(Clone, Default)]
struct Reasons(Arc<OnceLock<SendError>>);

impl Reasons {
    fn note<T>(&self, done: Poll<io::Result<T>>) -> Poll<io::Result<T>> {
        if let Poll::Ready(Err(error)) = &done
            && let reason @ SendError::Tls(_) = lost(error)
        {
            let _ = self.0.set(reason);
        }
        done
    }

    fn explain(&self, error: h2::Error) -> Fault {
        let fault = Fault::from(error);
        match self.0.get() {
            Some(reason) if fault.error == SendError::ConnectionLost => Fault {
                error: reason.clone(),
                ..fault
            },
            Some(_) | None => fault,
        }
    }
}

struct Overheard {
    io: AnyIo,
    reasons: Reasons,
}

impl AsyncRead for Overheard {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let done = Pin::new(&mut self.io).poll_read(cx, buffer);
        self.reasons.note(done)
    }
}

impl AsyncWrite for Overheard {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        let done = Pin::new(&mut self.io).poll_write(cx, bytes);
        self.reasons.note(done)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let done = Pin::new(&mut self.io).poll_flush(cx);
        self.reasons.note(done)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let done = Pin::new(&mut self.io).poll_shutdown(cx);
        self.reasons.note(done)
    }

    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        blocks: &[IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        let done = Pin::new(&mut self.io).poll_write_vectored(cx, blocks);
        self.reasons.note(done)
    }

    fn is_write_vectored(&self) -> bool {
        self.io.is_write_vectored()
    }
}

impl From<h2::Error> for Fault {
    fn from(error: h2::Error) -> Self {
        let needs_http_1 = error.is_remote() && error.reason() == Some(Reason::HTTP_1_1_REQUIRED);
        let was_never_read = needs_http_1
            || error.reason() == Some(Reason::REFUSED_STREAM)
            || (error.is_go_away()
                && error.is_remote()
                && error.reason() == Some(Reason::NO_ERROR));
        let reason = error.reason();
        let sent = match (error.get_io(), reason) {
            (Some(io), _) => lost(io),
            (None, Some(reason)) if error.is_remote() => {
                SendError::BadAnswer(format!("the server ended the stream with {reason:?}"))
            }
            (None, Some(reason)) => SendError::BadAnswer(format!("HTTP/2 failed with {reason:?}")),
            (None, None) => SendError::ConnectionLost,
        };
        Self {
            error: sent,
            was_never_read,
            needs_http_1,
        }
    }
}

pub async fn open(io: AnyIo) -> Result<Seat, SendError> {
    let reasons = Reasons::default();
    let io = Overheard {
        io,
        reasons: reasons.clone(),
    };
    let (sender, mut connection) = h2::client::Builder::new()
        .enable_push(false)
        .initial_window_size(STREAM_WINDOW)
        .initial_connection_window_size(CONNECTION_WINDOW)
        .max_header_list_size(LONGEST_HEAD)
        .max_send_buffer_size(MOST_WAITING_TO_GO_OUT)
        .initial_max_send_streams(NOT_TOLD_YET)
        .handshake(io)
        .await
        .map_err(|error| reasons.explain(error).error)?;
    let shared = Arc::new(Shared {
        life: watch::Sender::new(Life::Sound),
        streams: AtomicUsize::new(1),
        has_answered: AtomicBool::new(false),
        reasons,
    });
    if let Some(pings) = connection.ping_pong() {
        tokio::spawn(prove_when_in_doubt(
            pings,
            shared.life.subscribe(),
            Arc::downgrade(&shared),
        ));
    }
    tokio::spawn(connection);
    Ok(Seat(Connection { sender, shared }))
}

pub struct Question {
    answer: ResponseFuture,
    turn: SendRequest<Bytes>,
}

pub struct Asked {
    pub headers: Headers,
    pub question: Question,
    pub upload: Option<SendStream<Bytes>>,
}

pub async fn ask(
    connection: &Connection,
    method: &str,
    target: &Target,
    headers: &[(String, String)],
    is_empty: bool,
) -> Result<Asked, Fault> {
    let refused = |error| Fault {
        error,
        was_never_read: false,
        needs_http_1: false,
    };
    let authority = find(headers, "Host").map_or_else(|| target.authority(), str::to_owned);
    let place = target.path_and_query();
    if place.len() > LONGEST_PLACE {
        return Err(refused(SendError::BadUrl(format!(
            "its path and query have {} bytes, and HTTP/2 carries at most {LONGEST_PLACE} here",
            place.len()
        ))));
    }
    let uri = Uri::builder()
        .scheme(target.scheme())
        .authority(authority.as_str())
        .path_and_query(place)
        .build()
        .map_err(|_| {
            refused(SendError::BadUrl(
                "it holds a character that HTTP/2 does not carry".to_owned(),
            ))
        })?;
    let method = Method::from_bytes(method.as_bytes())
        .map_err(|_| refused(SendError::BadMethod(method.to_owned())))?;
    let mut request = Request::new(());
    *request.method_mut() = method;
    *request.uri_mut() = uri;
    *request.version_mut() = http::Version::HTTP_2;
    let mut sent = vec![(":authority".to_owned(), authority)];
    for (name, value) in headers {
        let lower = name.to_ascii_lowercase();
        let is_trailers = lower == "te" && value.trim().eq_ignore_ascii_case("trailers");
        if ONLY_IN_HTTP_1.contains(&lower.as_str()) && !is_trailers {
            continue;
        }
        let bad = |_| refused(SendError::BadHeader(name.clone()));
        let key = HeaderName::from_bytes(lower.as_bytes()).map_err(|_| bad(()))?;
        let content = HeaderValue::from_bytes(value.trim().as_bytes()).map_err(|_| bad(()))?;
        request.headers_mut().append(key, content);
        sent.push((lower, value.clone()));
    }
    let mut ready = connection
        .sender
        .clone()
        .ready()
        .await
        .map_err(|error| Fault {
            was_never_read: true,
            ..connection.explain(error)
        })?;
    let (answer, upload) = ready
        .send_request(request, is_empty)
        .map_err(|error| connection.explain(error))?;
    Ok(Asked {
        headers: sent,
        question: Question {
            answer,
            turn: ready,
        },
        upload: (!is_empty).then_some(upload),
    })
}

pub async fn upload(
    mut stream: SendStream<Bytes>,
    mut feed: Feed,
    tally: Tally,
) -> Result<(), UploadFault> {
    loop {
        let next = feed.next().await.map_err(|error| {
            stream.send_reset(Reason::CANCEL);
            UploadFault::Body(error)
        })?;
        let Some(mut bytes) = next else {
            break;
        };
        while !bytes.is_empty() {
            stream.reserve_capacity(bytes.len());
            let free = match poll_fn(|cx| stream.poll_capacity(cx)).await {
                Some(Ok(free)) => free,
                Some(Err(_)) | None => return Err(UploadFault::Wire),
            };
            let block = bytes.split_to(free.min(bytes.len()));
            let size = block.len() as u64;
            stream
                .send_data(block, false)
                .map_err(|_| UploadFault::Wire)?;
            tally.add(size);
        }
    }
    stream
        .send_data(Bytes::new(), true)
        .map_err(|_| UploadFault::Wire)
}

async fn no_stream_is_allowed(connection: &Connection, turn: &mut SendRequest<Bytes>) -> Fault {
    let mut since = None;
    loop {
        let is_on_its_way = poll_fn(|cx| Poll::Ready(turn.poll_ready(cx).is_ready())).await;
        let most = turn.current_max_send_streams();
        let had_room = connection.shared.has_answered.load(Ordering::Acquire)
            || !matches!(most, 0 | NOT_TOLD_YET);
        if is_on_its_way && had_room {
            return pending().await;
        }
        if most != 0 {
            since = None;
        } else if since.get_or_insert_with(Instant::now).elapsed() >= MAY_ALLOW_NO_STREAM_FOR {
            return Fault {
                error: SendError::BadAnswer(
                    "the server allows no request on its HTTP/2 connection".to_owned(),
                ),
                was_never_read: !is_on_its_way,
                needs_http_1: false,
            };
        }
        tokio::time::sleep(LOOKS_AGAIN_AFTER).await;
    }
}

pub async fn head(
    connection: &Connection,
    question: &mut Question,
) -> Result<(Head, RecvStream), Fault> {
    let answered = tokio::select! {
        biased;
        answered = &mut question.answer => answered,
        fault = no_stream_is_allowed(connection, &mut question.turn) => return Err(fault),
    };
    let (parts, body) = answered
        .map_err(|error| connection.explain(error))?
        .into_parts();
    connection
        .shared
        .has_answered
        .store(true, Ordering::Release);
    let head = Head {
        status: parts.status.as_u16(),
        reason: parts
            .status
            .canonical_reason()
            .unwrap_or_default()
            .to_owned(),
        http: "HTTP/2",
        headers: parts
            .headers
            .iter()
            .map(|(name, value)| (name.as_str().to_owned(), text_of(value.as_bytes())))
            .collect(),
    };
    Ok((head, body))
}

pub async fn next(connection: &Connection, body: &mut RecvStream) -> Result<Option<Bytes>, Fault> {
    match body.data().await {
        None => Ok(None),
        Some(Ok(bytes)) => {
            body.flow_control()
                .release_capacity(bytes.len())
                .map_err(|error| connection.explain(error))?;
            Ok(Some(bytes))
        }
        Some(Err(error)) => Err(connection.explain(error)),
    }
}

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    use super::*;
    use crate::url::{Spelling, read};

    const ALLOWS_NO_STREAM: &[u8] = &[0, 0, 6, 4, 0, 0, 0, 0, 0, 0, 3, 0, 0, 0, 0];

    #[test]
    fn a_request_that_waits_for_its_turn_was_never_read() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        runtime.block_on(async {
            let (ours, mut theirs) = tokio::io::duplex(64 * 1024);
            theirs.write_all(ALLOWS_NO_STREAM).await.unwrap();
            let seat = open(Box::new(ours)).await.unwrap();
            let connection = seat.connection();
            let started = Instant::now();
            while connection.sender.current_max_send_streams() != 0 {
                assert!(started.elapsed() < Duration::from_secs(10));
                tokio::task::yield_now().await;
            }
            let target = read("http://a.test/", Spelling::Encode).unwrap().target;
            let asked = ask(connection, "GET", &target, &[], true).await;
            let Ok(Asked { mut question, .. }) = asked else {
                panic!("the request is queued");
            };
            let answered =
                tokio::time::timeout(2 * MAY_ALLOW_NO_STREAM_FOR, head(connection, &mut question));
            let Ok(Err(fault)) = answered.await else {
                panic!("it waits without end");
            };
            assert!(fault.was_never_read);
            let mut sent = [0; 4096];
            let size = theirs.read(&mut sent).await.unwrap();
            assert!(!sent[..size].windows(6).any(|text| text == b"a.test"));
        });
    }
}
