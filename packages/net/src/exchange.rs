use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ::h2::RecvStream;
use ::h2::client::ResponseFuture;
use bytes::Bytes;
use pirap_application::ports::SendError;
use tokio::io::WriteHalf;

use crate::body::{Feed, Outgoing, Tally};
use crate::connect::Link;
use crate::h1::{self, AnyIo, Head, UploadFault, Wire, request_head};
use crate::h2::{self, Lent};
use crate::headers::{Headers, find, is_chunked};
use crate::wire::{Body, Target};

const MOST_DRAINED: usize = 1024 * 1024;
const LOOKS_AGAIN_AFTER: Duration = Duration::from_millis(100);
const STILL_READS_WITHIN: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reached {
    Never,
    Maybe,
    Yes,
}

#[derive(Debug)]
pub struct Failure {
    pub error: SendError,
    pub reached: Reached,
    pub needs_http_1: bool,
}

impl Failure {
    pub fn new(error: SendError, reached: Reached) -> Self {
        Self {
            error,
            reached,
            needs_http_1: false,
        }
    }

    fn over_http_2(fault: h2::Fault, otherwise: Reached) -> Self {
        Self {
            reached: if fault.was_never_read {
                Reached::Never
            } else {
                otherwise
            },
            error: fault.error,
            needs_http_1: fault.needs_http_1,
        }
    }
}

type Upload = Pin<Box<dyn Future<Output = Result<Option<WriteHalf<AnyIo>>, UploadFault>>>>;

enum Sending {
    Running(Upload),
    Done(Option<WriteHalf<AnyIo>>),
    Failed,
}

impl Sending {
    fn after(sent: Result<Option<WriteHalf<AnyIo>>, UploadFault>) -> Result<Self, SendError> {
        match sent {
            Ok(write) => Ok(Self::Done(write)),
            Err(UploadFault::Wire) => Ok(Self::Failed),
            Err(UploadFault::Body(error)) => Err(error),
        }
    }
}

enum Receiving {
    One(h1::Reading),
    Two(Stream, Lent),
}

enum Stream {
    Asked(ResponseFuture),
    Answering(RecvStream),
}

pub struct Exchange {
    sending: Sending,
    receiving: Receiving,
    tally: Tally,
    has_the_right_length: bool,
    started: Instant,
    pub sent_headers: Headers,
}

pub struct Outline<'a> {
    pub method: &'a str,
    pub target: &'a Target,
    pub names_the_whole_url: bool,
    pub headers: Headers,
    pub body: &'a Arc<Outgoing>,
}

impl Exchange {
    pub async fn start(
        link: Link,
        outline: Outline<'_>,
        for_the_proxy: Option<(String, String)>,
    ) -> Result<Self, Failure> {
        let Outline {
            method,
            target,
            names_the_whole_url,
            headers,
            body,
        } = outline;
        let feed = Feed::of(body);
        let tally = Tally::default();
        let counted = tally.clone();
        let started = Instant::now();
        let has_the_right_length = is_chunked(&headers)
            || find(&headers, "Content-Length").map_or(body.is_empty(), |typed| {
                typed.trim() == body.size().to_string()
            });
        match link {
            Link::One(wire) => {
                let place = if names_the_whole_url {
                    target.url()
                } else {
                    target.path_and_query()
                };
                let on_the_wire: Headers = headers.iter().cloned().chain(for_the_proxy).collect();
                let head = request_head(method, &place, &on_the_wire);
                let is_chunked = is_chunked(&headers);
                let (write, reading) = wire.split();
                Ok(Self {
                    sending: Sending::Running(Box::pin(async move {
                        h1::upload(write, head, feed, is_chunked, counted)
                            .await
                            .map(Some)
                    })),
                    receiving: Receiving::One(reading),
                    tally,
                    has_the_right_length,
                    started,
                    sent_headers: headers,
                })
            }
            Link::Two(connection) => {
                let lent = Lent::of(connection.clone());
                let asked = h2::ask(&connection, method, target, &headers, body.is_empty())
                    .await
                    .map_err(|fault| Failure::over_http_2(fault, Reached::Maybe))?;
                let sending = match asked.upload {
                    Some(stream) => Sending::Running(Box::pin(async move {
                        h2::upload(stream, feed, counted).await.map(|()| None)
                    })),
                    None => Sending::Done(None),
                };
                Ok(Self {
                    sending,
                    receiving: Receiving::Two(Stream::Asked(asked.answer), lent),
                    tally,
                    has_the_right_length,
                    started,
                    sent_headers: asked.headers,
                })
            }
        }
    }

    pub async fn head(
        &mut self,
        method: &str,
        is_strict: bool,
    ) -> Result<(Head, Duration), Failure> {
        let receiving = &mut self.receiving;
        let reading = async {
            match receiving {
                Receiving::One(reading) => reading.head(method, is_strict).await.map_err(|fault| {
                    let is_silent = matches!(fault, h1::Fault::Ended { is_silent: true });
                    let reached = if is_silent {
                        Reached::Maybe
                    } else {
                        Reached::Yes
                    };
                    Failure::new(fault.into(), reached)
                }),
                Receiving::Two(stream, _) => {
                    let Stream::Asked(answer) = stream else {
                        return Err(Failure::new(SendError::ConnectionLost, Reached::Yes));
                    };
                    let (head, body) = h2::head(answer).await.map_err(|fault| {
                        let reached = if fault.error == SendError::ConnectionLost {
                            Reached::Maybe
                        } else {
                            Reached::Yes
                        };
                        Failure::over_http_2(fault, reached)
                    })?;
                    *stream = Stream::Answering(body);
                    Ok(head)
                }
            }
        };
        let head = alongside(&mut self.sending, reading)
            .await
            .map_err(|error| Failure::new(error, Reached::Yes))??;
        Ok((head, self.started.elapsed()))
    }

    pub async fn next(&mut self) -> Result<Option<Bytes>, SendError> {
        let receiving = &mut self.receiving;
        alongside(&mut self.sending, async {
            match receiving {
                Receiving::One(reading) => reading.next().await.map_err(SendError::from),
                Receiving::Two(Stream::Answering(body), _) => {
                    h2::next(body).await.map_err(|fault| fault.error)
                }
                Receiving::Two(Stream::Asked(_), _) => Ok(None),
            }
        })
        .await?
    }

    pub async fn read_the_rest_of_a_kept_connection(&mut self) {
        let mut left = MOST_DRAINED;
        while let Receiving::One(reading) = &self.receiving
            && reading.may_be_kept_later()
            && let Ok(Some(bytes)) = self.next().await
            && let Some(still_left) = left.checked_sub(bytes.len())
        {
            left = still_left;
        }
    }

    pub async fn finish_the_upload(&mut self) -> Result<(), SendError> {
        let mut last_sum = self.tally.sum();
        let mut last_step = Instant::now();
        while let Sending::Running(upload) = &mut self.sending {
            if let Ok(sent) = tokio::time::timeout(LOOKS_AGAIN_AFTER, upload).await {
                self.sending = Sending::after(sent)?;
            } else if self.tally.sum() != last_sum {
                last_sum = self.tally.sum();
                last_step = Instant::now();
            } else if last_step.elapsed() >= STILL_READS_WITHIN {
                self.sending = Sending::Failed;
            }
        }
        Ok(())
    }

    pub fn ended_without_a_goodbye(&self) -> bool {
        matches!(&self.receiving, Receiving::One(reading) if reading.ended_without_a_goodbye())
    }

    pub fn body_sent(&self) -> u64 {
        self.tally.sum()
    }

    pub fn into_link(self) -> Option<Link> {
        match (self.receiving, self.sending) {
            (Receiving::Two(_, lent), _) => lent.give_back().map(Link::Two),
            (Receiving::One(reading), Sending::Done(Some(write))) => {
                let is_asked_to_close =
                    crate::headers::has_word(&self.sent_headers, "Connection", "close");
                (reading.can_be_kept() && self.has_the_right_length && !is_asked_to_close)
                    .then(|| Link::One(Box::new(Wire::join(write, reading))))
            }
            (Receiving::One(_), _) => None,
        }
    }
}

async fn alongside<T>(
    sending: &mut Sending,
    receiving: impl Future<Output = T>,
) -> Result<T, SendError> {
    let mut receiving = std::pin::pin!(receiving);
    loop {
        let Sending::Running(upload) = sending else {
            return Ok(receiving.await);
        };
        tokio::select! {
            biased;
            sent = upload => *sending = Sending::after(sent)?,
            received = &mut receiving => return Ok(received),
        }
    }
}
