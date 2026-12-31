use std::future::poll_fn;
use std::task::Poll;

use bytes::Bytes;
use h2::client::{ResponseFuture, SendRequest};
use h2::{Reason, RecvStream, SendStream};
use http::header::{HeaderName, HeaderValue};
use http::{Method, Request, Uri};
use pirap_application::ports::SendError;

use crate::body::Feed;
use crate::h1::{AnyIo, Head, UploadFault, lost};
use crate::headers::{Headers, find, text_of};
use crate::wire::Target;

const STREAM_WINDOW: u32 = 4 * 1024 * 1024;
const CONNECTION_WINDOW: u32 = 16 * 1024 * 1024;
const LONGEST_HEAD: u32 = 1024 * 1024;
const ONLY_IN_HTTP_1: [&str; 7] = [
    "connection",
    "host",
    "keep-alive",
    "proxy-connection",
    "te",
    "transfer-encoding",
    "upgrade",
];

pub type Sender = SendRequest<Bytes>;

#[derive(Debug)]
pub struct Fault {
    pub error: SendError,
    pub was_never_read: bool,
}

impl From<h2::Error> for Fault {
    fn from(error: h2::Error) -> Self {
        let was_never_read = error.reason() == Some(Reason::REFUSED_STREAM)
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
        }
    }
}

pub async fn open(io: AnyIo) -> Result<Sender, SendError> {
    let (sender, connection) = h2::client::Builder::new()
        .enable_push(false)
        .initial_window_size(STREAM_WINDOW)
        .initial_connection_window_size(CONNECTION_WINDOW)
        .max_header_list_size(LONGEST_HEAD)
        .handshake(io)
        .await
        .map_err(|error| Fault::from(error).error)?;
    tokio::spawn(connection);
    Ok(sender)
}

pub async fn is_open(sender: &Sender) -> bool {
    let mut sender = sender.clone();
    poll_fn(|cx| Poll::Ready(!matches!(sender.poll_ready(cx), Poll::Ready(Err(_))))).await
}

pub struct Asked {
    pub headers: Headers,
    pub answer: ResponseFuture,
    pub upload: Option<SendStream<Bytes>>,
}

pub async fn ask(
    sender: &Sender,
    method: &str,
    target: &Target,
    headers: &[(String, String)],
    is_empty: bool,
) -> Result<Asked, Fault> {
    let refused = |error| Fault {
        error,
        was_never_read: false,
    };
    let authority = find(headers, "Host").map_or_else(|| target.authority(), str::to_owned);
    let uri = Uri::builder()
        .scheme(target.scheme())
        .authority(authority.as_str())
        .path_and_query(target.path_and_query())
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
    let mut ready = sender.clone().ready().await.map_err(|error| Fault {
        was_never_read: true,
        ..Fault::from(error)
    })?;
    let (answer, upload) = ready.send_request(request, is_empty)?;
    Ok(Asked {
        headers: sent,
        answer,
        upload: (!is_empty).then_some(upload),
    })
}

pub async fn upload(mut stream: SendStream<Bytes>, mut feed: Feed) -> Result<(), UploadFault> {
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
            stream
                .send_data(block, false)
                .map_err(|_| UploadFault::Wire)?;
        }
    }
    stream
        .send_data(Bytes::new(), true)
        .map_err(|_| UploadFault::Wire)
}

pub async fn head(answer: &mut ResponseFuture) -> Result<(Head, RecvStream), Fault> {
    let (parts, body) = answer.await?.into_parts();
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

pub async fn next(body: &mut RecvStream) -> Result<Option<Bytes>, Fault> {
    match body.data().await {
        None => Ok(None),
        Some(Ok(bytes)) => {
            body.flow_control().release_capacity(bytes.len())?;
            Ok(Some(bytes))
        }
        Some(Err(error)) if error.is_reset() && error.reason() == Some(Reason::NO_ERROR) => {
            Ok(None)
        }
        Some(Err(error)) => Err(error.into()),
    }
}
