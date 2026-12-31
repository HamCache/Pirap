use std::io::{self, ErrorKind};
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};

use pirap_application::ports::{SendError, TlsFacts};
use pirap_domain::request::HttpChoice;
use tokio::net::{TcpStream, lookup_host};
use tokio::task::JoinSet;

use crate::h1::{AnyIo, Wire};
use crate::h2;
use crate::pool::Key;
use crate::proxy::{ProxyKind, ProxyServer, Route};
use crate::system::System;
use crate::tls::secure;
use crate::wire::Target;

const NEXT_ADDRESS_AFTER: Duration = Duration::from_millis(250);

pub enum Link {
    One(Box<Wire>),
    Two(h2::Connection),
}

#[derive(Debug, Clone, Default)]
pub struct Facts {
    pub remote: Option<String>,
    pub tls: Option<TlsFacts>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Setup {
    pub lookup: Option<Duration>,
    pub connect: Option<Duration>,
    pub tls: Option<Duration>,
}

pub struct Opened {
    pub link: Link,
    pub facts: Facts,
    pub setup: Setup,
}

pub async fn open(key: &Key, system: &Arc<dyn System>) -> Result<Opened, SendError> {
    let Key {
        target,
        route,
        rules,
        http,
    } = key;
    let mut setup = Setup::default();
    let (stream, mut io) = match route {
        Route::Direct => tcp(target.bare_host(), target.port, &mut setup).await,
        Route::Through(server) => tcp(server.bare_host(), server.port, &mut setup).await,
    }
    .map(|stream| (stream.peer_addr().ok(), Box::new(stream) as AnyIo))?;
    let needs_roots = target.is_tls || speaks_tls(route);
    let roots = if needs_roots {
        let system = Arc::clone(system);
        tokio::task::spawn_blocking(move || system.roots())
            .await
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    if let Route::Through(server) = route {
        if server.kind == ProxyKind::Https {
            io = secure(io, server.bare_host(), &rules.for_a_proxy(), &roots)
                .await?
                .io;
        }
        if needs_a_tunnel(server, target, *http) {
            io = server.open_tunnel(io, target).await?;
        }
    }
    let mut facts = Facts {
        remote: stream.map(|address| address.to_string()),
        tls: None,
    };
    let mut is_http_2 = *http == HttpChoice::Http2;
    if target.is_tls {
        let started = Instant::now();
        let secured = secure(io, target.bare_host(), rules, &roots).await?;
        setup.tls = Some(started.elapsed());
        facts.tls = Some(secured.facts);
        is_http_2 = secured.is_http_2;
        io = secured.io;
    }
    let link = if is_http_2 {
        Link::Two(h2::open(io).await?)
    } else {
        Link::One(Box::new(Wire::new(io)))
    };
    Ok(Opened { link, facts, setup })
}

fn speaks_tls(route: &Route) -> bool {
    matches!(route, Route::Through(server) if server.kind == ProxyKind::Https)
}

pub fn needs_a_tunnel(server: &ProxyServer, target: &Target, http: HttpChoice) -> bool {
    server.kind == ProxyKind::Socks5 || target.is_tls || http == HttpChoice::Http2
}

async fn tcp(host: &str, port: u16, setup: &mut Setup) -> Result<TcpStream, SendError> {
    let addresses: Vec<SocketAddr> = match host.parse::<IpAddr>() {
        Ok(address) => vec![SocketAddr::new(address, port)],
        Err(_) => {
            let started = Instant::now();
            let found = lookup_host((host, port))
                .await
                .map(Iterator::collect)
                .unwrap_or_default();
            setup.lookup = Some(started.elapsed());
            found
        }
    };
    if addresses.is_empty() {
        return Err(SendError::HostNotFound(host.to_owned()));
    }
    let started = Instant::now();
    let stream = first_to_answer(addresses)
        .await
        .map_err(|error| SendError::NotConnected {
            address: format!("{host}:{port}"),
            kind: error.kind(),
        })?;
    setup.connect = Some(started.elapsed());
    let _ = stream.set_nodelay(true);
    Ok(stream)
}

async fn first_to_answer(addresses: Vec<SocketAddr>) -> io::Result<TcpStream> {
    let mut waiting = addresses.into_iter();
    let mut tries = JoinSet::new();
    let mut last = io::Error::from(ErrorKind::NotConnected);
    loop {
        if let Some(address) = waiting.next() {
            tries.spawn(TcpStream::connect(address));
        } else if tries.is_empty() {
            return Err(last);
        }
        let has_more = waiting.len() > 0;
        let joined = tokio::select! {
            joined = tries.join_next() => joined,
            () = tokio::time::sleep(NEXT_ADDRESS_AFTER), if has_more => continue,
        };
        match joined {
            Some(Ok(Ok(stream))) => return Ok(stream),
            Some(Ok(Err(error))) => last = error,
            Some(Err(_)) | None => {}
        }
    }
}
