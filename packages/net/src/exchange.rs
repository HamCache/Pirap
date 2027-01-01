use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ::h2::RecvStream;
use bytes::Bytes;
use pirap_application::ports::SendError;
use tokio::io::WriteHalf;

use crate::body::{Feed, Outgoing, Tally};
use crate::connect::Link;
use crate::h1::{self, AnyIo, Head, UploadFault, Wire, request_head};
use crate::h2::{self, Lent};
use crate::headers::{Headers, find, has_word, is_chunked};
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
    fn end(
        &mut self,
        sent: Result<Option<WriteHalf<AnyIo>>, UploadFault>,
    ) -> Result<(), SendError> {
        *self = Self::Failed;
        match sent {
            Ok(write) => *self = Self::Done(write),
            Err(UploadFault::Wire) => {}
            Err(UploadFault::Body(error)) => return Err(error),
        }
        Ok(())
    }
}

struct Pace {
    moved: u64,
    since: Instant,
}

impl Pace {
    fn from(moved: u64) -> Self {
        Self {
            moved,
            since: Instant::now(),
        }
    }

    fn has_stopped(&mut self, moved: u64) -> bool {
        if moved != self.moved {
            *self = Self::from(moved);
        }
        self.since.elapsed() >= STILL_READS_WITHIN
    }
}

enum Receiving {
    One(h1::Reading),
    Two(Stream, Lent),
}

enum Stream {
    Asked(h2::Question),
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
            Link::Two(seat) => {
                let lent = Lent::of(seat);
                let asked = h2::ask(lent.connection(), method, target, &headers, body.is_empty())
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
                    receiving: Receiving::Two(Stream::Asked(asked.question), lent),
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
                Receiving::Two(stream, lent) => {
                    let Stream::Asked(question) = stream else {
                        return Err(Failure::new(SendError::ConnectionLost, Reached::Yes));
                    };
                    let (head, body) =
                        h2::head(lent.connection(), question)
                            .await
                            .map_err(|fault| {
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
                Receiving::Two(Stream::Answering(body), lent) => h2::next(lent.connection(), body)
                    .await
                    .map_err(|fault| fault.error),
                Receiving::Two(Stream::Asked(_), _) => Ok(None),
            }
        })
        .await?
    }

    pub async fn read_the_rest_of_a_kept_connection(&mut self) {
        let mut left = MOST_DRAINED;
        while self.may_be_kept_later()
            && let Ok(Some(bytes)) = self.next().await
            && let Some(still_left) = left.checked_sub(bytes.len())
        {
            left = still_left;
        }
    }

    pub async fn finish_the_upload(&mut self) -> Result<(), SendError> {
        let mut pace = Pace::from(self.tally.sum());
        while let Sending::Running(upload) = &mut self.sending {
            if let Ok(sent) = tokio::time::timeout(LOOKS_AGAIN_AFTER, upload).await {
                self.sending.end(sent)?;
            } else if pace.has_stopped(self.tally.sum()) {
                self.sending = Sending::Failed;
            }
        }
        Ok(())
    }

    pub async fn finish_both_ways(&mut self) -> Result<(), SendError> {
        let mut received = 0;
        let mut pace = Pace::from(self.tally.sum());
        while self.may_be_kept_later() && received <= MOST_DRAINED {
            if let Ok(next) = tokio::time::timeout(LOOKS_AGAIN_AFTER, self.next()).await {
                match next? {
                    Some(bytes) => received += bytes.len(),
                    None => return self.finish_the_upload().await,
                }
            } else if pace.has_stopped(self.tally.sum() + received as u64) {
                break;
            }
        }
        Ok(())
    }

    fn may_be_kept_later(&self) -> bool {
        let is_asked_to_close = has_word(&self.sent_headers, "Connection", "close");
        let is_left_open =
            matches!(&self.receiving, Receiving::One(reading) if reading.may_be_kept_later());
        is_left_open && self.has_the_right_length && !is_asked_to_close
    }

    pub fn ended_without_a_goodbye(&self) -> bool {
        matches!(&self.receiving, Receiving::One(reading) if reading.ended_without_a_goodbye())
    }

    pub fn body_sent(&self) -> u64 {
        self.tally.sum()
    }

    pub fn into_link(self) -> Option<Link> {
        let may_be_kept = self.may_be_kept_later();
        match (self.receiving, self.sending) {
            (Receiving::Two(_, lent), _) => lent.give_back().map(Link::Two),
            (Receiving::One(reading), Sending::Done(Some(write))) => (may_be_kept
                && reading.is_at_the_end_of_the_answer())
            .then(|| Link::One(Box::new(Wire::join(write, reading)))),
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
            sent = upload => sending.end(sent)?,
            received = &mut receiving => return Ok(received),
        }
    }
}
