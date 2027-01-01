mod date;

use std::collections::{BTreeMap, BTreeSet};

use crate::address::{Address, ascii_name};
use crate::doc_path::DocPath;
use crate::secret::SecretValue;
use crate::time::Timestamp;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SameSite {
    Strict,
    Lax,
    None,
}

impl SameSite {
    pub const ALL: [Self; 3] = [Self::Strict, Self::Lax, Self::None];

    pub fn key(self) -> &'static str {
        match self {
            Self::Strict => "strict",
            Self::Lax => "lax",
            Self::None => "none",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        let is_it = |one: &Self| one.key().eq_ignore_ascii_case(key);
        Self::ALL.into_iter().find(is_it)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cookie {
    pub name: String,
    pub value: SecretValue,
    pub domain: String,
    pub is_for_subdomains: bool,
    pub path: String,
    pub expires: Option<Timestamp>,
    pub is_secure: bool,
    pub is_http_only: bool,
    pub same_site: Option<SameSite>,
    pub created_at: Timestamp,
    pub private_to_scripts_of: Option<DocPath>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, thiserror::Error)]
pub enum CookieRefusal {
    #[error("the cookie has neither a name nor a value")]
    Empty,
    #[error("the cookie has a character that no cookie may have")]
    Character,
    #[error("the name and the value are longer than {} bytes", Cookies::MOST_BYTES)]
    TooLong,
    #[error("the domain does not belong to the host that sent the cookie")]
    OtherDomain,
    #[error("many sites share this domain")]
    SharedDomain,
    #[error("a secure cookie needs https")]
    NeedsTls,
    #[error("a secure cookie with this name is there already")]
    CoversASecureOne,
    #[error("the start of the name promises what the cookie does not keep")]
    BrokenPromise,
}

#[derive(Default)]
struct Attributes<'a> {
    expires: Option<Timestamp>,
    max_age: Option<i64>,
    domain: Option<&'a str>,
    path: Option<&'a str>,
    is_secure: bool,
    is_http_only: bool,
    same_site: Option<SameSite>,
}

impl<'a> Attributes<'a> {
    const MOST_BYTES: usize = 1024;

    fn read(text: &'a str) -> Self {
        let mut attributes = Self::default();
        for attribute in text.split(';') {
            let (name, value) = attribute.split_once('=').unwrap_or((attribute, ""));
            let (name, value) = (trimmed(name), trimmed(value));
            if value.len() > Self::MOST_BYTES {
                continue;
            }
            match name.to_ascii_lowercase().as_str() {
                "expires" => attributes.expires = date::read(value).or(attributes.expires),
                "max-age" => attributes.max_age = seconds(value).or(attributes.max_age),
                "domain" => attributes.domain = Some(value.strip_prefix('.').unwrap_or(value)),
                "path" => attributes.path = Some(value).filter(|path| path.starts_with('/')),
                "secure" => attributes.is_secure = true,
                "httponly" => attributes.is_http_only = true,
                "samesite" => attributes.same_site = SameSite::from_key(value),
                _ => {}
            }
        }
        attributes
    }

    fn end(&self, now: Timestamp) -> Option<Timestamp> {
        const MOST_SECONDS: i64 = 400 * 24 * 60 * 60;
        const LONG_AGO: Timestamp = Timestamp::from_millis(i64::MIN);

        let latest = Timestamp::from_millis(now.as_millis() + MOST_SECONDS * 1000);
        let end = match self.max_age {
            Some(seconds) if seconds <= 0 => Some(LONG_AGO),
            Some(seconds) => {
                let millis = seconds.min(MOST_SECONDS) * 1000;
                Some(Timestamp::from_millis(now.as_millis() + millis))
            }
            None => self.expires,
        };
        end.map(|end| end.min(latest))
    }
}

fn trimmed(text: &str) -> &str {
    text.trim_matches([' ', '\t'])
}

fn seconds(text: &str) -> Option<i64> {
    let digits = text.strip_prefix('-').unwrap_or(text);
    let is_a_number = !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit());
    let is_negative = digits.len() < text.len();
    let too_large = if is_negative { i64::MIN } else { i64::MAX };
    is_a_number.then(|| text.parse().unwrap_or(too_large))
}

impl Cookie {
    pub fn read(set_cookie: &str, from: &Address, now: Timestamp) -> Result<Self, CookieRefusal> {
        if set_cookie.chars().any(|c| c.is_control() && c != '\t') {
            return Err(CookieRefusal::Character);
        }
        let (pair, attributes) = set_cookie.split_once(';').unwrap_or((set_cookie, ""));
        let (name, value) = pair.split_once('=').unwrap_or(("", pair));
        let (name, value) = (trimmed(name), trimmed(value));
        let attributes = Attributes::read(attributes);
        let (domain, is_for_subdomains) = domain_of(attributes.domain, from)?;
        let cookie = Self {
            name: name.to_owned(),
            value: SecretValue::new(value),
            domain,
            is_for_subdomains,
            path: attributes
                .path
                .map_or_else(|| usual_path(&from.path), str::to_owned),
            expires: attributes.end(now),
            is_secure: attributes.is_secure,
            is_http_only: attributes.is_http_only,
            same_site: attributes.same_site,
            created_at: now,
            private_to_scripts_of: None,
        };
        cookie.check(attributes.path == Some("/"))?;
        if cookie.is_secure && !is_safe(from) {
            return Err(CookieRefusal::NeedsTls);
        }
        Ok(cookie)
    }

    fn check(&self, names_the_top_path: bool) -> Result<(), CookieRefusal> {
        let value = self.value.expose();
        let texts = [&self.name, value, &self.domain, &self.path];
        let is_unusable = |c: char| c.is_control() && c != '\t';
        if texts.iter().any(|text| text.contains(is_unusable))
            || self.name.contains(['=', ';'])
            || value.contains(';')
        {
            return Err(CookieRefusal::Character);
        }
        if self.name.is_empty() && value.is_empty() {
            return Err(CookieRefusal::Empty);
        }
        if self.name.len() + value.len() > Cookies::MOST_BYTES {
            return Err(CookieRefusal::TooLong);
        }
        let promise = |start: &str| {
            let begins = |text: &str| {
                let beginning = text.get(..start.len());
                beginning.is_some_and(|beginning| beginning.eq_ignore_ascii_case(start))
            };
            begins(&self.name) || (self.name.is_empty() && begins(value))
        };
        let is_kept = if self.name.is_empty() {
            !promise("__Host-") && !promise("__Secure-")
        } else if promise("__Host-") {
            self.is_secure && !self.is_for_subdomains && names_the_top_path
        } else {
            self.is_secure || !promise("__Secure-")
        };
        if is_kept {
            Ok(())
        } else {
            Err(CookieRefusal::BrokenPromise)
        }
    }

    fn is_over(&self, now: Timestamp) -> bool {
        self.expires.is_some_and(|end| end <= now)
    }

    fn is_the_place_of(&self, other: &Self) -> bool {
        (&self.name, &self.domain, self.is_for_subdomains, &self.path)
            == (
                &other.name,
                &other.domain,
                other.is_for_subdomains,
                &other.path,
            )
    }

    fn goes_to(&self, to: &Address) -> bool {
        let is_the_host = if self.is_for_subdomains {
            belongs_to(&to.host, &self.domain)
        } else {
            to.host == self.domain
        };
        is_the_host && covers(&self.path, &to.path) && (!self.is_secure || is_safe(to))
    }

    fn would_cover(&self, secure: &Self) -> bool {
        secure.is_secure
            && secure.name == self.name
            && (belongs_to(&self.domain, &secure.domain)
                || belongs_to(&secure.domain, &self.domain))
            && covers(&secure.path, &self.path)
    }
}

fn is_safe(address: &Address) -> bool {
    address.is_tls || address.is_on_this_computer()
}

fn belongs_to(host: &str, domain: &str) -> bool {
    let above = host.strip_suffix(domain);
    above.is_some_and(|above| above.is_empty() || above.ends_with('.'))
}

fn covers(path: &str, asked: &str) -> bool {
    let rest = asked.strip_prefix(path);
    rest.is_some_and(|rest| rest.is_empty() || path.ends_with('/') || rest.starts_with('/'))
}

fn usual_path(asked: &str) -> String {
    match asked.rsplit_once('/') {
        Some((above, _)) if above.starts_with('/') => above.to_owned(),
        Some(_) | None => "/".to_owned(),
    }
}

fn domain_of(wanted: Option<&str>, from: &Address) -> Result<(String, bool), CookieRefusal> {
    let host = from.host.clone();
    let Some(wanted) = wanted.filter(|wanted| !wanted.is_empty()) else {
        return Ok((host, false));
    };
    let wanted = ascii_name(wanted).ok_or(CookieRefusal::OtherDomain)?;
    if from.has_a_number_as_host() || is_shared_by_many_sites(&wanted) {
        return if wanted == host {
            Ok((host, false))
        } else if belongs_to(&host, &wanted) {
            Err(CookieRefusal::SharedDomain)
        } else {
            Err(CookieRefusal::OtherDomain)
        };
    }
    if belongs_to(&host, &wanted) {
        Ok((wanted, true))
    } else {
        Err(CookieRefusal::OtherDomain)
    }
}

pub fn is_shared_by_many_sites(domain: &str) -> bool {
    psl::suffix(domain.as_bytes()).is_some_and(|suffix| suffix == domain.as_bytes())
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Cookies(Vec<Cookie>);

impl Cookies {
    pub const MOST_BYTES: usize = 4096;
    pub const MOST_FOR_A_DOMAIN: usize = 180;
    pub const MOST: usize = 3000;

    pub fn new(cookies: Vec<Cookie>) -> Self {
        Self(cookies)
    }

    pub fn iter(&self) -> std::slice::Iter<'_, Cookie> {
        self.0.iter()
    }

    pub fn take(
        &mut self,
        set_cookie: &str,
        from: &Address,
        now: Timestamp,
    ) -> Result<(), CookieRefusal> {
        self.take_one(Cookie::read(set_cookie, from, now)?, from, now)
    }

    pub fn take_private(
        &mut self,
        set_cookie: &str,
        from: &Address,
        now: Timestamp,
        scripts_of: &DocPath,
    ) -> Result<(), CookieRefusal> {
        let cookie = Cookie {
            private_to_scripts_of: Some(scripts_of.clone()),
            ..Cookie::read(set_cookie, from, now)?
        };
        self.take_one(cookie, from, now)
    }

    fn take_one(
        &mut self,
        mut cookie: Cookie,
        from: &Address,
        now: Timestamp,
    ) -> Result<(), CookieRefusal> {
        let covers_a_secure_one = !cookie.is_secure
            && !is_safe(from)
            && self.0.iter().any(|other| cookie.would_cover(other));
        if covers_a_secure_one {
            return Err(CookieRefusal::CoversASecureOne);
        }
        let before = (self.0.iter()).position(|other| other.is_the_place_of(&cookie));
        match before {
            Some(index) => {
                cookie.created_at = self.0[index].created_at;
                self.0[index] = cookie;
            }
            None => self.0.push(cookie),
        }
        self.forget_expired(now);
        self.make_room();
        Ok(())
    }

    pub fn put(&mut self, cookie: Cookie) -> Result<(), CookieRefusal> {
        cookie.check(cookie.path == "/")?;
        if cookie.is_for_subdomains && is_shared_by_many_sites(&cookie.domain) {
            return Err(CookieRefusal::SharedDomain);
        }
        self.remove(&cookie);
        self.0.push(cookie);
        self.make_room();
        Ok(())
    }

    pub fn remove(&mut self, cookie: &Cookie) {
        self.0.retain(|other| !other.is_the_place_of(cookie));
    }

    pub fn forget_expired(&mut self, now: Timestamp) {
        self.0.retain(|cookie| !cookie.is_over(now));
    }

    fn make_room(&mut self) {
        let mut newest_first: Vec<usize> = (0..self.0.len()).rev().collect();
        newest_first.sort_by_key(|index| {
            let cookie = &self.0[*index];
            (!cookie.is_secure, std::cmp::Reverse(cookie.created_at))
        });
        let mut kept = vec![false; self.0.len()];
        let mut in_domain: BTreeMap<&str, usize> = BTreeMap::new();
        let mut total = 0;
        for index in newest_first {
            let count = in_domain.entry(&self.0[index].domain).or_default();
            if *count < Self::MOST_FOR_A_DOMAIN && total < Self::MOST {
                *count += 1;
                total += 1;
                kept[index] = true;
            }
        }
        let mut kept = kept.into_iter();
        self.0.retain(|_| kept.next().unwrap_or_default());
    }

    pub fn scripts_with_something_private_for(
        &self,
        to: &Address,
        now: Timestamp,
    ) -> BTreeSet<DocPath> {
        let goes_there = |cookie: &&Cookie| {
            let where_it_goes = Address {
                path: cookie.path.clone(),
                ..to.clone()
            };
            !cookie.is_over(now) && cookie.goes_to(&where_it_goes)
        };
        let going = self.0.iter().filter(goes_there);
        going
            .filter_map(|cookie| cookie.private_to_scripts_of.clone())
            .collect()
    }

    pub fn leave_private_ones_except_of(&mut self, agreed: &BTreeSet<DocPath>) {
        self.0.retain(|cookie| {
            let scripts_of = cookie.private_to_scripts_of.as_ref();
            scripts_of.is_none_or(|document| agreed.contains(document))
        });
    }

    pub fn header_for(&self, to: &Address, now: Timestamp) -> Option<SecretValue> {
        let mut sent: Vec<&Cookie> = self
            .0
            .iter()
            .filter(|cookie| !cookie.is_over(now) && cookie.goes_to(to))
            .collect();
        sent.sort_by_key(|cookie| (std::cmp::Reverse(cookie.path.len()), cookie.created_at));
        let texts = sent.iter().map(|cookie| {
            let value = cookie.value.expose();
            if cookie.name.is_empty() {
                value.to_owned()
            } else {
                format!("{}={value}", cookie.name)
            }
        });
        let header = texts.collect::<Vec<_>>().join("; ");
        (!header.is_empty()).then(|| SecretValue::new(header))
    }
}

#[cfg(test)]
mod tests;
