use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ::h2::RecvStream;
use ::h2::client::ResponseFuture;
use bytes::Bytes;
use pirap_application::ports::SendError;
use tokio::io::WriteHalf;

use crate::body::{Feed, Outgoing};
use crate::connect::Link;
use crate::h1::{self, AnyIo, Head, UploadFault, Wire, request_head};
use crate::h2::{self, Sender};
use crate::headers::{Headers, find, is_chunked};
use crate::wire::{Body, Target};

const MOST_DRAINED: usize = 1024 * 1024;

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
}

type Upload = Pin<Box<dyn Future<Output = Result<Option<WriteHalf<AnyIo>>, UploadFault>>>>;

enum Sending {
    Running(Upload),
    Done(Option<WriteHalf<AnyIo>>),
    Failed,
}

enum Receiving {
    One(h1::Reading),
    Asked(ResponseFuture, Sender),
    Two(RecvStream, Sender),
}

pub struct Exchange {
    sending: Sending,
    receiving: Receiving,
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
                        h1::upload(write, head, feed, is_chunked).await.map(Some)
                    })),
                    receiving: Receiving::One(reading),
                    has_the_right_length,
                    started,
                    sent_headers: headers,
                })
            }
            Link::Two(sender) => {
                let asked = h2::ask(&sender, method, target, &headers, body.is_empty())
                    .await
                    .map_err(|fault| Failure {
                        reached: if fault.was_never_read {
                            Reached::Never
                        } else {
                            Reached::Maybe
                        },
                        error: fault.error,
                    })?;
                let sending = match asked.upload {
                    Some(stream) => Sending::Running(Box::pin(async move {
                        h2::upload(stream, feed).await.map(|()| None)
                    })),
                    None => Sending::Done(None),
                };
                Ok(Self {
                    sending,
                    receiving: Receiving::Asked(asked.answer, sender),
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
                    Failure {
                        reached: if is_silent {
                            Reached::Maybe
                        } else {
                            Reached::Yes
                        },
                        error: fault.into(),
                    }
                }),
                Receiving::Asked(answer, sender) => {
                    let (head, body) = h2::head(answer).await.map_err(|fault| Failure {
                        reached: match (fault.was_never_read, &fault.error) {
                            (true, _) => Reached::Never,
                            (false, SendError::ConnectionLost) => Reached::Maybe,
                            (false, _) => Reached::Yes,
                        },
                        error: fault.error,
                    })?;
                    let sender = sender.clone();
                    *receiving = Receiving::Two(body, sender);
                    Ok(head)
                }
                Receiving::Two(..) => Err(Failure {
                    error: SendError::ConnectionLost,
                    reached: Reached::Yes,
                }),
            }
        };
        let head = alongside(&mut self.sending, reading)
            .await
            .map_err(|error| Failure {
                error,
                reached: Reached::Yes,
            })??;
        Ok((head, self.started.elapsed()))
    }

    pub async fn next(&mut self) -> Result<Option<Bytes>, SendError> {
        let receiving = &mut self.receiving;
        alongside(&mut self.sending, async {
            match receiving {
                Receiving::One(reading) => reading.next().await.map_err(SendError::from),
                Receiving::Two(body, _) => h2::next(body).await.map_err(|fault| fault.error),
                Receiving::Asked(..) => Ok(None),
            }
        })
        .await?
    }

    pub async fn drain(&mut self) -> bool {
        let mut left = MOST_DRAINED;
        loop {
            match self.next().await {
                Ok(None) => return true,
                Ok(Some(bytes)) if bytes.len() <= left => left -= bytes.len(),
                Ok(Some(_)) | Err(_) => return false,
            }
        }
    }

    pub fn into_link(self) -> Option<Link> {
        match (self.receiving, self.sending) {
            (Receiving::Two(_, sender) | Receiving::Asked(_, sender), _) => Some(Link::Two(sender)),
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
            sent = upload => *sending = match sent {
                Ok(write) => Sending::Done(write),
                Err(UploadFault::Wire) => Sending::Failed,
                Err(UploadFault::Body(error)) => return Err(error),
            },
            received = &mut receiving => return Ok(received),
        }
    }
}
