use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use pirap_domain::request::HttpChoice;

use crate::connect::{Facts, Link};
use crate::h1::Wire;
use crate::h2;
use crate::proxy::Route;
use crate::tls::Rules;
use crate::wire::Target;

const STAYS_OPEN: Duration = Duration::from_secs(60);

#[derive(Debug, Clone)]
pub struct Key {
    pub target: Target,
    pub route: Route,
    pub rules: Rules,
    pub http: HttpChoice,
}

impl Key {
    fn leads_where(&self, other: &Self) -> bool {
        self.target.has_the_origin_of(&other.target)
            && self.route == other.route
            && self.http == other.http
            && (!self.target.is_tls && !self.is_behind_tls() || self.rules == other.rules)
    }

    fn is_behind_tls(&self) -> bool {
        matches!(&self.route, Route::Through(server) if server.kind == crate::proxy::ProxyKind::Https)
    }
}

struct Idle<T> {
    key: Key,
    since: Instant,
    facts: Facts,
    link: T,
}

impl<T> Idle<T> {
    fn since_now(key: Key, link: T, facts: Facts) -> Self {
        Self {
            key,
            since: Instant::now(),
            facts,
            link,
        }
    }

    fn is_fresh(&self) -> bool {
        self.since.elapsed() < STAYS_OPEN
    }
}

#[derive(Default)]
struct Shelves {
    one: Vec<Idle<Box<Wire>>>,
    two: Vec<Idle<h2::Connection>>,
}

#[derive(Clone, Default)]
pub struct Pool(Arc<Mutex<Shelves>>);

impl Pool {
    fn shelves(&self) -> MutexGuard<'_, Shelves> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn sweep(&self) {
        let mut shelves = self.shelves();
        shelves.one.retain(Idle::is_fresh);
        shelves.two.retain(Idle::is_fresh);
    }

    async fn take_a_seat(&self, key: &Key) -> Option<(Link, Facts)> {
        loop {
            let free = {
                let mut shelves = self.shelves();
                shelves
                    .two
                    .iter_mut()
                    .filter(|idle| idle.key.leads_where(key))
                    .find_map(|idle| {
                        let seat = idle.link.take_a_seat()?;
                        idle.since = Instant::now();
                        Some((seat, idle.facts.clone()))
                    })
            };
            let (seat, facts) = free?;
            if seat.connection().is_usable().await {
                return Some((Link::Two(seat), facts));
            }
            self.shelves()
                .two
                .retain(|idle| !idle.link.is_the_same_as(seat.connection()));
        }
    }

    pub async fn take(&self, key: &Key) -> Option<(Link, Facts)> {
        self.sweep();
        if let Some(shared) = self.take_a_seat(key).await {
            return Some(shared);
        }
        loop {
            let mut idle = {
                let mut shelves = self.shelves();
                let place = shelves
                    .one
                    .iter()
                    .rposition(|idle| idle.key.leads_where(key))?;
                shelves.one.swap_remove(place)
            };
            if idle.link.is_quiet().await {
                return Some((Link::One(idle.link), idle.facts));
            }
        }
    }

    pub fn forget_two(&self, key: &Key) {
        self.shelves().two.retain(|idle| !idle.key.leads_where(key));
    }

    pub fn put(&self, key: Key, link: Box<Wire>, facts: Facts) {
        self.shelves().one.push(Idle::since_now(key, link, facts));
        self.sweep_later();
    }

    pub fn share(&self, key: Key, link: h2::Connection, facts: Facts) {
        self.shelves().two.push(Idle::since_now(key, link, facts));
        self.sweep_later();
    }

    fn sweep_later(&self) {
        let shelves = Arc::downgrade(&self.0);
        tokio::spawn(async move {
            tokio::time::sleep(STAYS_OPEN + Duration::from_secs(1)).await;
            if let Some(shelves) = shelves.upgrade() {
                Self(shelves).sweep();
            }
        });
    }
}
