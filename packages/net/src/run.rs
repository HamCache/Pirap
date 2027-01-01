use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use pirap_application::ports::{
    Answer, Credentials, Hop, Leg, SendError, SendOrder, Sent, Timings, TripWatch,
};
use pirap_domain::request::HttpChoice;

use crate::auth::{Moment, Next, Signer, writes_authorization};
use crate::body::Outgoing;
use crate::connect::{Facts, Link, Setup, needs_a_tunnel, open};
use crate::decode::{MOST_KEPT, Reader};
use crate::exchange::{Exchange, Failure, Outline, Reached};
use crate::h1::Head;
use crate::headers::{self, Draft, Headers, Version, all, find};
use crate::pool::{Key, Pool};
use crate::proxy::{Route, basic, route};
use crate::system::System;
use crate::tls::Rules;
use crate::url::{Spelling, names_a_place, read, resolve};
use crate::watch::{Watch, off_the_task};
use crate::wire::{Target, Unsigned};

const MOST_CHALLENGES: u32 = 5;
const THE_REST_COMES_WITHIN: Duration = Duration::from_millis(50);
const SAFE_TO_REPEAT: [&str; 4] = ["GET", "HEAD", "OPTIONS", "TRACE"];

pub struct Shared {
    pub pool: Pool,
    pub system: Arc<dyn System>,
}

struct Live {
    key: Key,
    link: Link,
    facts: Facts,
    setup: Setup,
    is_reused: bool,
}

struct Trip<'a> {
    shared: &'a Shared,
    order: &'a SendOrder,
    watch: &'a Watch,
    method: String,
    target: Target,
    typed: Headers,
    signer: Signer,
    body: Arc<Outgoing>,
    referer: Option<String>,
    http: HttpChoice,
    trusts_the_origin: bool,
    is_bound: bool,
    hops: Vec<Hop>,
    seen: &'a dyn TripWatch,
    leg_began: Instant,
}

struct Reply {
    exchange: Exchange,
    head: Head,
    sent: Sent,
    key: Key,
    facts: Facts,
    timings: Timings,
}

pub async fn run(
    shared: &Shared,
    order: &SendOrder,
    watch: &Watch,
    seen: &dyn TripWatch,
) -> Result<Answer, SendError> {
    let started = Instant::now();
    let mut trip = Trip::plan(shared, order, watch, seen).await?;
    trip.leaves();
    let mut redirects = 0;
    loop {
        let reply = trip.ask_until_accepted().await?;
        let Some(next) = trip.redirect_of(&reply.head)? else {
            return trip.finish(reply, started).await;
        };
        if redirects == order.settings.most_redirects {
            return Err(SendError::TooManyRedirects(redirects));
        }
        redirects += 1;
        let status = reply.head.status;
        trip.leave(reply).await;
        trip.follow(status, next)?;
        trip.leaves();
    }
}

impl<'a> Trip<'a> {
    async fn plan(
        shared: &'a Shared,
        order: &'a SendOrder,
        watch: &'a Watch,
        seen: &'a dyn TripWatch,
    ) -> Result<Self, SendError> {
        if !headers::is_token(&order.method) || order.method.eq_ignore_ascii_case("CONNECT") {
            return Err(SendError::BadMethod(order.method.clone()));
        }
        headers::check(&order.headers)?;
        let address = read(&order.url, Spelling::of(order.settings.encode_url))?;
        let mut typed = order.headers.clone();
        if let Some(login) = address.login
            && !writes_authorization(&order.credentials)
            && find(&typed, "Authorization").is_none()
        {
            typed.push(("Authorization".to_owned(), basic(&login)));
        }
        let http = version_for(&order.credentials, order.settings.http);
        if http != HttpChoice::Http2 && order.settings.http == HttpChoice::Http2 {
            return Err(SendError::BadCredentials(
                "NTLM does not work over HTTP/2".to_owned(),
            ));
        }
        let boundary = match find(&typed, "Content-Type").and_then(headers::boundary_in) {
            Some(typed) => typed,
            None => format!("pirap-{}", hex(&random()?[..16])),
        };
        Ok(Self {
            shared,
            order,
            watch,
            method: order.method.clone(),
            target: address.target,
            typed,
            signer: Signer::new(order.credentials.clone()),
            body: Arc::new(Outgoing::of(&order.payload, &boundary, watch).await?),
            referer: None,
            http,
            trusts_the_origin: true,
            is_bound: false,
            hops: Vec::new(),
            seen,
            leg_began: Instant::now(),
        })
    }

    fn leaves(&self) {
        self.seen.leaves(&Sent {
            method: self.method.clone(),
            url: self.target.url(),
            headers: self.typed.clone(),
            body_size: 0,
        });
    }

    async fn key(&self) -> Result<Key, SendError> {
        let system = Arc::clone(&self.shared.system);
        let target = self.target.clone();
        let proxy = self.order.settings.proxy.clone();
        let settings = self.order.settings.clone();
        let (http, sends_the_certificate) = (self.http, self.trusts_the_origin);
        let work = move || {
            Ok(Key {
                route: route(&target, &proxy, || system.proxies())?,
                rules: Rules::of(&settings, http, sends_the_certificate),
                target,
                http,
            })
        };
        off_the_task(work).await
    }

    async fn connect(&self, key: Key, may_reuse: bool) -> Result<Live, SendError> {
        if may_reuse && let Some((link, facts)) = self.shared.pool.take(&key).await {
            return Ok(Live {
                key,
                link,
                facts,
                setup: Setup::default(),
                is_reused: true,
            });
        }
        let opened = open(&key, &self.shared.system, self.watch).await?;
        if let Link::Two(seat) = &opened.link {
            let connection = seat.connection().clone();
            self.shared
                .pool
                .share(key.clone(), connection, opened.facts.clone());
        }
        Ok(Live {
            key,
            link: opened.link,
            facts: opened.facts,
            setup: opened.setup,
            is_reused: false,
        })
    }

    async fn ask_until_accepted(&mut self) -> Result<Reply, SendError> {
        self.is_bound = false;
        let mut held: Option<Live> = None;
        let mut rounds = 0;
        loop {
            let reply = self.ask(held.take()).await?;
            self.keep_cookies(&reply.head);
            let next = self.signer.answer(reply.head.status, &reply.head.headers)?;
            let Next::SendAgain {
                on_the_same_connection,
            } = next
            else {
                return Ok(reply);
            };
            if rounds == MOST_CHALLENGES {
                return Ok(reply);
            }
            rounds += 1;
            if on_the_same_connection {
                self.is_bound = true;
                held = Some(self.stay(reply).await?);
            } else {
                self.leave(reply).await;
                self.leaves();
            }
        }
    }

    async fn ask(&mut self, held: Option<Live>) -> Result<Reply, SendError> {
        let is_held = held.is_some();
        let mut live = match held {
            Some(live) => live,
            None => self.connect(self.key().await?, true).await?,
        };
        loop {
            let may_repeat = live.is_reused && !is_held;
            let key = live.key.clone();
            let failure = match self.ask_on(live).await {
                Ok(reply) => return Ok(reply),
                Err(failure) => failure,
            };
            if failure.needs_http_1 && self.http == HttpChoice::Automatic {
                self.http = HttpChoice::Http1;
                live = self.connect(self.key().await?, true).await?;
                continue;
            }
            if failure.reached == Reached::Never || failure.error == SendError::ConnectionLost {
                self.shared.pool.forget_two(&key);
            }
            if !may_repeat || !self.is_harmless_to_repeat(&failure) {
                return Err(failure.error);
            }
            live = self.connect(key, false).await?;
        }
    }

    fn is_harmless_to_repeat(&self, failure: &Failure) -> bool {
        match failure.reached {
            Reached::Never => true,
            Reached::Maybe => {
                failure.error == SendError::ConnectionLost
                    && SAFE_TO_REPEAT.contains(&self.method.as_str())
            }
            Reached::Yes => false,
        }
    }

    async fn ask_on(&mut self, live: Live) -> Result<Reply, Failure> {
        let before = |error| Failure::new(error, Reached::Yes);
        let version = match &live.link {
            Link::One(_) => Version::One,
            Link::Two(_) => Version::Two,
        };
        let unsigned = self.sign(version).map_err(before)?;
        let (method, target, headers) = unsigned;
        let (names_the_whole_url, for_the_proxy) = match &live.key.route {
            Route::Through(server) if !needs_a_tunnel(server, &target, live.key.http) => {
                (true, server.login_header())
            }
            Route::Through(_) | Route::Direct => (false, None),
        };
        let mut sent = Sent {
            method: method.clone(),
            url: target.url(),
            headers: Headers::new(),
            body_size: 0,
        };
        let outline = Outline {
            method: &method,
            target: &target,
            names_the_whole_url,
            headers,
            body: &self.body,
        };
        let mut exchange = Exchange::start(live.link, outline, for_the_proxy).await?;
        sent.headers.clone_from(&exchange.sent_headers);
        self.seen.leaves(&sent);
        let is_strict = self.order.settings.strict_http;
        let (head, first_byte) = exchange.head(&method, is_strict).await?;
        Ok(Reply {
            exchange,
            head,
            sent,
            key: live.key,
            facts: live.facts,
            timings: Timings {
                lookup: live.setup.lookup,
                connect: live.setup.connect,
                tls: live.setup.tls,
                first_byte,
                ..Timings::default()
            },
        })
    }

    fn sign(&mut self, version: Version) -> Result<(String, Target, Headers), SendError> {
        let cookie = self
            .order
            .cookies
            .as_ref()
            .and_then(|jar| jar.header_for(&self.target.url()))
            .map(|cookie| cookie.expose().to_owned());
        let headers = Draft {
            method: &self.method,
            target: &self.target,
            typed: &self.typed,
            off: &self.order.added_headers_off,
            body: &self.body,
            cookie,
            referer: self.referer.clone(),
            version,
        }
        .headers();
        let mut unsigned = Unsigned {
            method: self.method.clone(),
            target: self.target.clone(),
            headers,
            typed: self.typed.iter().map(|(name, _)| name.clone()).collect(),
            body: &*self.body,
        };
        let since_1970 = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let moment = Moment {
            unix_millis: i64::try_from(since_1970.as_millis()).unwrap_or(i64::MAX),
            random: random()?,
        };
        self.signer.sign(&mut unsigned, &moment)?;
        let Unsigned {
            method,
            mut target,
            headers,
            ..
        } = unsigned;
        let spelling = Spelling::of(self.order.settings.encode_url);
        target.path = spelling.apply(&target.path)?;
        target.query = target
            .query
            .map(|query| spelling.apply(&query))
            .transpose()?;
        headers::check(&headers)?;
        Ok((method, target, headers))
    }

    fn keep_cookies(&self, head: &Head) {
        if let Some(jar) = &self.order.cookies {
            let set: Vec<String> = all(&head.headers, "Set-Cookie")
                .map(str::to_owned)
                .collect();
            if !set.is_empty() {
                jar.take(&self.target.url(), &set);
            }
        }
    }

    async fn leave(&mut self, mut reply: Reply) {
        if !self.is_bound {
            let rest = reply.exchange.read_the_rest_of_a_kept_connection();
            let _ = tokio::time::timeout(THE_REST_COMES_WITHIN, rest).await;
        }
        self.remember(&reply);
        if let Some(link) = reply.exchange.into_link() {
            self.keep(reply.key, link, reply.facts);
        }
    }

    async fn stay(&mut self, mut reply: Reply) -> Result<Live, SendError> {
        reply.exchange.finish_both_ways().await?;
        self.remember(&reply);
        let link = reply.exchange.into_link().ok_or_else(|| {
            SendError::BadCredentials(
                "NTLM needs one connection for the whole login, and it did not stay open"
                    .to_owned(),
            )
        })?;
        Ok(Live {
            key: reply.key,
            link,
            facts: reply.facts,
            setup: Setup {
                lookup: reply.timings.lookup,
                connect: reply.timings.connect,
                tls: reply.timings.tls,
            },
            is_reused: true,
        })
    }

    fn remember(&mut self, reply: &Reply) {
        self.hops.push(Hop {
            status: reply.head.status,
            sent: Sent {
                body_size: reply.exchange.body_sent(),
                ..reply.sent.clone()
            },
        });
        let length = find(&reply.head.headers, "Content-Length");
        self.seen.arrived(Leg {
            status: reply.head.status,
            headers: reply.head.headers.clone(),
            timings: Timings {
                total: self.leg_began.elapsed(),
                ..reply.timings
            },
            size: length.and_then(|length| length.parse().ok()),
        });
        self.leg_began = Instant::now();
    }

    fn keep(&self, key: Key, link: Link, facts: Facts) {
        if let Link::One(link) = link
            && !self.is_bound
        {
            self.shared.pool.put(key, link, facts);
        }
    }

    fn redirect_of(&self, head: &Head) -> Result<Option<Target>, SendError> {
        let is_redirect = matches!(head.status, 301 | 302 | 303 | 307 | 308);
        if !is_redirect || !self.order.settings.follow_redirects {
            return Ok(None);
        }
        match all(&head.headers, "Location").find(|location| names_a_place(location)) {
            Some(location) => resolve(&self.target, location).map_err(|_| {
                SendError::BadAnswer("the redirect leads to a URL that is not valid".to_owned())
            }),
            None => Ok(None),
        }
    }

    fn follow(&mut self, status: u16, next: Target) -> Result<(), SendError> {
        let settings = &self.order.settings;
        let becomes_get = matches!(status, 301..=303)
            && !settings.keep_method
            && !matches!(self.method.as_str(), "GET" | "HEAD");
        if becomes_get {
            "GET".clone_into(&mut self.method);
            self.body = Arc::new(Outgoing::nothing(self.watch));
            headers::drop_what_describes_the_body(&mut self.typed);
        }
        let stays = next.has_the_origin_of(&self.target);
        let would_leak = self.order.is_payload_private && !self.body.is_empty();
        if !stays && would_leak && !settings.send_auth_to_other_hosts {
            return Err(SendError::PrivatePayloadKept {
                host: next.authority(),
            });
        }
        if !stays {
            headers::drop_named(&mut self.typed, &["Host"]);
        }
        if !stays && !settings.send_auth_to_other_hosts {
            headers::drop_what_belongs_to_the_origin(&mut self.typed);
            headers::drop_named(&mut self.typed, &self.order.private_headers);
            self.signer = Signer::new(Credentials::None);
            self.trusts_the_origin = false;
        }
        if !stays {
            self.http = if self.trusts_the_origin {
                version_for(&self.order.credentials, settings.http)
            } else {
                settings.http
            };
        }
        let loses_tls = self.target.is_tls && !next.is_tls;
        headers::drop_named(&mut self.typed, &["Referer"]);
        self.referer = if settings.drop_referer || loses_tls {
            None
        } else if stays {
            Some(self.target.url())
        } else {
            Some(format!("{}/", self.target.origin()))
        };
        self.target = next;
        Ok(())
    }

    async fn finish(self, reply: Reply, started: Instant) -> Result<Answer, SendError> {
        let Reply {
            mut exchange,
            head,
            sent,
            key,
            facts,
            timings,
        } = reply;
        let mut reader = Reader::new(&head.headers, self.watch)?;
        while let Some(bytes) = exchange.next().await? {
            if reader.opens_something() {
                reader = off_the_task(move || reader.take(&bytes).map(|()| reader)).await?;
            } else {
                reader.take(&bytes)?;
            }
        }
        let kept = off_the_task(move || reader.finish()).await?;
        if head.status < 300 {
            exchange.finish_the_upload().await?;
        }
        let is_maybe_incomplete = exchange.ended_without_a_goodbye();
        let sent = Sent {
            body_size: exchange.body_sent(),
            ..sent
        };
        if let Some(link) = exchange.into_link() {
            self.keep(key, link, facts.clone());
        }
        Ok(Answer {
            status: head.status,
            reason: head.reason,
            http: head.http.to_owned(),
            headers: head.headers,
            is_body_cut: kept.size > MOST_KEPT as u64,
            is_maybe_incomplete,
            body: kept.body,
            body_size: kept.size,
            timings: Timings {
                total: started.elapsed(),
                ..timings
            },
            hops: self.hops,
            sent,
            remote: facts.remote,
            tls: facts.tls,
        })
    }
}

fn version_for(credentials: &Credentials, chosen: HttpChoice) -> HttpChoice {
    if matches!(credentials, Credentials::Ntlm(_)) {
        HttpChoice::Http1
    } else {
        chosen
    }
}

fn random() -> Result<[u8; 32], SendError> {
    let mut random = [0; 32];
    openssl::rand::rand_bytes(&mut random)
        .map_err(|error| SendError::Tls(crate::tls::reasons(&error)))?;
    Ok(random)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
