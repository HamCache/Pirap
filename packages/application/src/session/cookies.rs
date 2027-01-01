use std::collections::BTreeSet;
use std::fmt;
use std::sync::{Arc, Mutex};

use pirap_domain::{Address, Carried, Cookies, SecretValue};

use super::scripts::Origin;
use super::{Notice, SessionError, State, WorkspaceSession};
use crate::lock;
use crate::ports::{Clock, CookieJar, DocumentStore, StoreError};
use crate::secret_finder::SecretFinder;
use crate::sending::{Prepared, SendProblem, deliveries_to, is_safe_route};

const SHORTEST_KNOWN_VALUE: usize = 8;

pub(super) struct WorkspaceCookies {
    documents: Arc<dyn DocumentStore>,
    clock: Arc<dyn Clock>,
    seen: Mutex<Seen>,
}

#[derive(Default)]
struct Seen {
    values: CookieValues,
    trouble: Option<StoreError>,
}

#[derive(Clone, Default)]
pub(super) struct CookieValues(Vec<(String, SecretValue)>);

impl CookieValues {
    fn add(&mut self, more: impl IntoIterator<Item = (String, SecretValue)>) {
        for value in more {
            if !self.0.contains(&value) {
                self.0.push(value);
            }
        }
    }

    fn add_all_of(&mut self, cookies: &Cookies) {
        self.add((cookies.iter()).map(|cookie| (cookie.name.clone(), cookie.value.clone())));
    }

    pub(super) fn secrets(&self, finder: &SecretFinder) -> Vec<SecretValue> {
        let secret = self.0.iter().filter(|(name, value)| {
            let value = value.expose();
            value.len() >= SHORTEST_KNOWN_VALUE || finder.looks_secret(Some(name), value)
        });
        secret.map(|(_, value)| value.clone()).collect()
    }
}

impl fmt::Debug for WorkspaceCookies {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("WorkspaceCookies")
    }
}

impl WorkspaceCookies {
    fn see(&self, read: Result<Cookies, StoreError>) -> Option<Cookies> {
        let mut seen = lock(&self.seen);
        match read {
            Ok(cookies) => {
                seen.values.add_all_of(&cookies);
                Some(cookies)
            }
            Err(error) => {
                seen.trouble = Some(error);
                None
            }
        }
    }
}

impl WorkspaceCookies {
    fn has_cookies_for(&self, to: &Address) -> bool {
        let Some(cookies) = self.see(self.documents.load_cookies()) else {
            return false;
        };
        let now = self.clock.now();
        cookies.iter().any(|cookie| {
            let where_it_goes = Address {
                path: cookie.path.clone(),
                ..to.clone()
            };
            cookies.header_for(&where_it_goes, now).is_some()
        })
    }
}

#[derive(Debug)]
struct CookiesForOneOrigin {
    inner: Arc<WorkspaceCookies>,
    agreed: Origin,
}

impl CookieJar for CookiesForOneOrigin {
    fn header_for(&self, url: &str) -> Option<SecretValue> {
        let to = Address::of(url).ok()?;
        let is_agreed = Origin::of(&to) == self.agreed;
        is_agreed.then(|| self.inner.header_for(url)).flatten()
    }

    fn take(&self, url: &str, set_cookie: &[String]) {
        self.inner.take(url, set_cookie);
    }
}

pub(super) fn add_cookies(
    jar: &Arc<WorkspaceCookies>,
    prepared: &mut Prepared,
) -> Result<(), SendProblem> {
    let order = &mut prepared.order;
    if is_safe_route(&order.settings) {
        order.cookies = Some(jar.clone());
        return Ok(());
    }
    let to = Address::of(&order.url)?;
    order.cookies = Some(Arc::new(CookiesForOneOrigin {
        inner: jar.clone(),
        agreed: Origin::of(&to),
    }));
    if jar.has_cookies_for(&to) {
        prepared.deliveries.append(&mut deliveries_to(
            &to,
            &order.settings,
            BTreeSet::from([Carried::Cookies]),
            prepared.environment.as_ref(),
        ));
    }
    Ok(())
}

impl CookieJar for WorkspaceCookies {
    fn header_for(&self, url: &str) -> Option<SecretValue> {
        let to = Address::of(url).ok()?;
        let cookies = self.see(self.documents.load_cookies())?;
        cookies.header_for(&to, self.clock.now())
    }

    fn take(&self, url: &str, set_cookie: &[String]) {
        let Ok(from) = Address::of(url) else {
            return;
        };
        if set_cookie.is_empty() {
            return;
        }
        let now = self.clock.now();
        self.see(self.documents.change_cookies(&|cookies| {
            cookies.forget_expired(now);
            for text in set_cookie {
                let _ = cookies.take(text, &from, now);
            }
        }));
    }
}

impl State {
    pub(super) fn put_cookies(&mut self, read: Result<Cookies, StoreError>) {
        if self.cookies != read {
            if let Ok(cookies) = &read {
                self.cookies_seen.add_all_of(cookies);
            }
            self.cookies = read;
            self.secrets_changed();
        }
    }

    pub(super) fn unread_cookies(&self) -> Option<&StoreError> {
        self.cookies.as_ref().err()
    }
}

impl WorkspaceSession {
    pub(super) fn cookie_jar(&self) -> Arc<WorkspaceCookies> {
        Arc::new(WorkspaceCookies {
            documents: self.documents.clone(),
            clock: self.app.clock.clone(),
            seen: Mutex::default(),
        })
    }

    pub(super) fn learn_from(&self, jar: &WorkspaceCookies, notices: &mut Vec<Notice>) {
        let Seen {
            values,
            mut trouble,
        } = std::mem::take(&mut *lock(&jar.seen));
        if !values.0.is_empty() {
            {
                let mut state = self.state();
                state.cookies_seen.add(values.0);
                state.secrets_changed();
            }
            match self.documents.load_cookies() {
                Ok(cookies) => self.state().put_cookies(Ok(cookies)),
                Err(error) => trouble = trouble.or(Some(error)),
            }
        }
        notices.extend(trouble.map(|error| Notice::Trouble(error.into())));
    }

    pub(super) fn read_cookies(&self, notices: &mut Vec<Notice>) {
        let read = self.documents.load_cookies();
        let is_new_trouble = read.is_err() && self.state().cookies != read;
        if let Err(error) = &read
            && is_new_trouble
        {
            notices.push(Notice::Trouble(error.clone().into()));
        }
        self.state().put_cookies(read);
    }

    pub fn cookies(&self) -> Result<Cookies, SessionError> {
        self.work_on_private_files(|notices| {
            self.read_cookies(notices);
            let cookies = self.state().cookies.clone();
            Ok(cookies?)
        })
    }

    pub fn change_cookies(&self, change: impl Fn(&mut Cookies)) -> Result<Cookies, SessionError> {
        self.work_on_private_files(|_| {
            let cookies = self.documents.change_cookies(&change)?;
            self.state().put_cookies(Ok(cookies.clone()));
            Ok(cookies)
        })
    }
}
