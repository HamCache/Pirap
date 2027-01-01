use std::cell::RefCell;
use std::collections::BTreeSet;
use std::fmt;
use std::sync::{Arc, Mutex};

use pirap_domain::cookie::is_shared_by_many_sites;
use pirap_domain::{
    Address, Carried, Cookie, CookieRefusal, Cookies, DocPath, SecretValue, ServerOrigin, Timestamp,
};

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
    fn read(&self) -> Option<Cookies> {
        self.see(self.documents.load_cookies())
    }

    pub(super) fn scripts_with_something_private_for(&self, to: &Address) -> BTreeSet<DocPath> {
        let cookies = self.read().unwrap_or_default();
        cookies.scripts_with_something_private_for(to, self.clock.now())
    }

    pub(super) fn take_all(&self, url: &str, set_cookie: &[String], private_to: Option<&DocPath>) {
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
                let _ = match private_to {
                    Some(scripts_of) => cookies.take_private(text, &from, now, scripts_of),
                    None => cookies.take(text, &from, now),
                };
            }
        }));
    }

    fn has_cookies_for(&self, to: &Address) -> bool {
        let Some(cookies) = self.read() else {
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
struct CookiesOfOneSend {
    inner: Arc<WorkspaceCookies>,
    agreed: ServerOrigin,
    scripts_agreed: BTreeSet<DocPath>,
    is_for_other_origins: bool,
}

impl CookieJar for CookiesOfOneSend {
    fn header_for(&self, url: &str) -> Option<SecretValue> {
        let to = Address::of(url).ok()?;
        let is_agreed = ServerOrigin::of(&to) == self.agreed;
        if !is_agreed && !self.is_for_other_origins {
            return None;
        }
        let nobody = BTreeSet::new();
        let scripts = if is_agreed {
            &self.scripts_agreed
        } else {
            &nobody
        };
        let mut cookies = self.inner.read()?;
        cookies.leave_private_ones_except_of(scripts);
        cookies.header_for(&to, self.inner.clock.now())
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
    let to = Address::of(&order.url)?;
    let is_safe = is_safe_route(&order.settings);
    let scripts = jar.scripts_with_something_private_for(&to);
    let of_scripts = scripts.iter().cloned();
    let mut carried: BTreeSet<Carried> = of_scripts
        .map(|document| Carried::Script { document })
        .collect();
    if !is_safe && jar.has_cookies_for(&to) {
        carried.insert(Carried::Cookies);
    }
    order.cookies = Some(Arc::new(CookiesOfOneSend {
        inner: jar.clone(),
        agreed: ServerOrigin::of(&to),
        scripts_agreed: scripts,
        is_for_other_origins: is_safe,
    }));
    prepared.deliveries.append(&mut deliveries_to(
        &to,
        &order.settings,
        carried,
        prepared.environment.as_ref(),
    ));
    Ok(())
}

impl CookieJar for WorkspaceCookies {
    fn header_for(&self, url: &str) -> Option<SecretValue> {
        let to = Address::of(url).ok()?;
        let cookies = self.read()?;
        cookies.header_for(&to, self.clock.now())
    }

    fn take(&self, url: &str, set_cookie: &[String]) {
        self.take_all(url, set_cookie, None);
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

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CookiePlace {
    name: String,
    domain: String,
    is_for_subdomains: bool,
    path: String,
}

impl CookiePlace {
    pub fn of(cookie: &Cookie) -> Self {
        Self {
            name: cookie.name.clone(),
            domain: cookie.domain.clone(),
            is_for_subdomains: cookie.is_for_subdomains,
            path: cookie.path.clone(),
        }
    }

    fn holds(&self, cookie: &Cookie) -> bool {
        Self::of(cookie) == *self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CookieForm {
    pub name: String,
    pub value: SecretValue,
    pub domain: String,
    pub path: String,
    pub expires: Option<Timestamp>,
    pub is_secure: bool,
    pub is_for_subdomains: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CookieFormError {
    #[error("the domain is not the name of a host")]
    NotADomain,
    #[error("many sites share {0}")]
    SharedDomain(String),
    #[error("the path does not start with a slash")]
    Path,
    #[error("the time the cookie ends has passed")]
    AlreadyOver,
    #[error("{0} has another cookie with this name and path")]
    NameTaken(String),
    #[error("the cookie that was changed is gone")]
    Gone,
    #[error(transparent)]
    Refused(CookieRefusal),
    #[error(transparent)]
    Session(#[from] SessionError),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CookieGroup {
    pub domain: String,
    pub cookies: Vec<Cookie>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeletedCookies {
    pub domain: Option<String>,
    pub count: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CookieList {
    pub groups: Vec<CookieGroup>,
    pub count: usize,
    pub deleted: Option<DeletedCookies>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CookieScope {
    One(CookiePlace),
    Domain(String),
    All,
}

impl CookieList {
    pub fn matching(&self, search: &str) -> Vec<CookieGroup> {
        let sought = search.trim().to_lowercase();
        let groups = self.groups.iter().filter_map(|group| {
            let is_the_domain = group.domain.contains(&sought);
            let cookies: Vec<Cookie> = group
                .cookies
                .iter()
                .filter(|cookie| is_the_domain || cookie.name.to_lowercase().contains(&sought))
                .cloned()
                .collect();
            (!cookies.is_empty()).then(|| CookieGroup {
                domain: group.domain.clone(),
                cookies,
            })
        });
        groups.collect()
    }
}

pub(super) struct DeletedSet {
    domain: Option<String>,
    cookies: Vec<Cookie>,
}

impl WorkspaceSession {
    pub fn cookie_list(&self) -> Result<CookieList, SessionError> {
        let mut cookies = self.cookies()?;
        cookies.forget_expired(self.app.clock.now());
        let mut oldest_first: Vec<Cookie> = cookies.iter().cloned().collect();
        oldest_first.sort_by_key(|cookie| cookie.created_at);
        let count = oldest_first.len();
        let mut groups: Vec<CookieGroup> = Vec::new();
        for cookie in oldest_first {
            match groups
                .iter_mut()
                .find(|group| group.domain == cookie.domain)
            {
                Some(group) => group.cookies.push(cookie),
                None => groups.push(CookieGroup {
                    domain: cookie.domain.clone(),
                    cookies: vec![cookie],
                }),
            }
        }
        let state = self.state();
        let deleted = state.cookies_deleted.last().map(|set| DeletedCookies {
            domain: set.domain.clone(),
            count: set.cookies.len(),
        });
        Ok(CookieList {
            groups,
            count,
            deleted,
        })
    }

    pub fn save_cookie(
        &self,
        before: Option<&CookiePlace>,
        form: &CookieForm,
    ) -> Result<CookiePlace, CookieFormError> {
        let now = self.app.clock.now();
        let cookie = cookie_of(form, now)?;
        let place = CookiePlace::of(&cookie);
        let saved = RefCell::new(Ok(()));
        self.change_cookies(|cookies| {
            *saved.borrow_mut() = save_over(before, cookie.clone(), cookies, now);
        })?;
        saved.into_inner().map(|()| place)
    }

    pub fn delete_cookies(&self, scope: &CookieScope) -> Result<(), SessionError> {
        let now = self.app.clock.now();
        let removed = RefCell::new(Vec::new());
        self.change_cookies(|cookies| {
            cookies.forget_expired(now);
            let chosen: Vec<Cookie> = cookies
                .iter()
                .filter(|cookie| scope.covers(cookie))
                .cloned()
                .collect();
            for cookie in &chosen {
                cookies.remove(cookie);
            }
            removed.replace(chosen);
        })?;
        let removed = removed.into_inner();
        if !removed.is_empty() {
            let domain = match scope {
                CookieScope::One(place) => Some(place.domain.clone()),
                CookieScope::Domain(domain) => Some(domain.clone()),
                CookieScope::All => None,
            };
            self.state().cookies_deleted.push(DeletedSet {
                domain,
                cookies: removed,
            });
        }
        Ok(())
    }

    pub fn undo_cookie_delete(&self) -> Result<(), SessionError> {
        let Some(deleted) = self.state().cookies_deleted.pop() else {
            return Ok(());
        };
        let put_back = self.change_cookies(|cookies| {
            for cookie in &deleted.cookies {
                let place = CookiePlace::of(cookie);
                if !cookies.iter().any(|other| place.holds(other)) {
                    put_checked(cookies, cookie.clone());
                }
            }
        });
        if let Err(error) = put_back {
            self.state().cookies_deleted.push(deleted);
            return Err(error);
        }
        Ok(())
    }

    pub fn forget_deleted_cookies(&self) {
        self.state().cookies_deleted.clear();
    }
}

impl CookieScope {
    fn covers(&self, cookie: &Cookie) -> bool {
        match self {
            Self::One(place) => place.holds(cookie),
            Self::Domain(domain) => cookie.domain == *domain,
            Self::All => true,
        }
    }
}

fn save_over(
    before: Option<&CookiePlace>,
    mut cookie: Cookie,
    cookies: &mut Cookies,
    now: Timestamp,
) -> Result<(), CookieFormError> {
    let in_place = |place: &CookiePlace| cookies.iter().find(|other| place.holds(other)).cloned();
    let old = before.and_then(in_place);
    if before.is_some() && old.is_none() {
        return Err(CookieFormError::Gone);
    }
    let place = CookiePlace::of(&cookie);
    let is_kept = |other: &Cookie| other.expires.is_none_or(|at| at > now);
    if before != Some(&place) && in_place(&place).is_some_and(|other| is_kept(&other)) {
        return Err(CookieFormError::NameTaken(cookie.domain));
    }
    if let Some(old) = old {
        cookie.is_http_only = old.is_http_only;
        cookie.same_site = old.same_site;
        cookie.created_at = old.created_at;
        cookies.remove(&old);
        if old.value == cookie.value {
            cookie.private_to_scripts_of = old.private_to_scripts_of;
        }
    }
    put_checked(cookies, cookie);
    Ok(())
}

fn put_checked(cookies: &mut Cookies, cookie: Cookie) {
    let put = cookies.put(cookie);
    debug_assert!(put.is_ok(), "the cookie was checked before: {put:?}");
}

fn host_typed(text: &str) -> Option<String> {
    let text = text.trim().trim_start_matches('.').to_lowercase();
    let is_bracketed = text.starts_with('[') && text.ends_with(']');
    if !is_bracketed && text.contains(['/', ':', '@', '?', '#']) {
        return None;
    }
    let address = Address::of(&format!("http://{text}")).ok()?;
    Some(address.host)
}

fn cookie_of(form: &CookieForm, now: Timestamp) -> Result<Cookie, CookieFormError> {
    let domain = host_typed(&form.domain).ok_or(CookieFormError::NotADomain)?;
    if domain.contains('.') && is_shared_by_many_sites(&domain) {
        return Err(CookieFormError::SharedDomain(domain));
    }
    let path = match form.path.trim() {
        "" => "/",
        typed => typed,
    };
    if !path.starts_with('/') {
        return Err(CookieFormError::Path);
    }
    if form.expires.is_some_and(|expires| expires <= now) {
        return Err(CookieFormError::AlreadyOver);
    }
    let cookie = Cookie {
        name: form.name.trim().to_owned(),
        value: SecretValue::new(form.value.expose().trim()),
        domain,
        is_for_subdomains: form.is_for_subdomains,
        path: path.to_owned(),
        expires: form.expires,
        is_secure: form.is_secure,
        is_http_only: false,
        same_site: None,
        created_at: now,
        private_to_scripts_of: None,
    };
    match Cookies::default().put(cookie.clone()) {
        Ok(()) => Ok(cookie),
        Err(CookieRefusal::SharedDomain) => Err(CookieFormError::SharedDomain(cookie.domain)),
        Err(refusal) => Err(CookieFormError::Refused(refusal)),
    }
}
