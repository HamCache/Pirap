use pirap_application::ports::SendError;
use pirap_domain::request::Place;

use super::encoding::percent;
use super::{header_of, refused};
use crate::wire::Unsigned;

pub const AUTHORIZATION: &str = "Authorization";
const COOKIE: &str = "Cookie";

#[derive(Default)]
pub struct Added {
    headers: Vec<(String, String)>,
    query: Vec<String>,
    cookies: Vec<String>,
}

impl Added {
    pub fn take_back(&mut self, request: &mut Unsigned<'_>) {
        for header in self.headers.drain(..) {
            remove_last(&mut request.headers, &header);
        }
        if !self.query.is_empty() {
            let query = request.target.query.take().unwrap_or_default();
            let left = without(&query, "&", self.query.drain(..));
            request.target.query = (!left.is_empty()).then_some(left);
        }
        if self.cookies.is_empty() {
            return;
        }
        if let Some(at) = position_of(request, COOKIE) {
            let left = without(&request.headers[at].1, "; ", self.cookies.drain(..));
            if left.is_empty() {
                request.headers.remove(at);
            } else {
                request.headers[at].1 = left;
            }
        }
        self.cookies.clear();
    }

    pub fn put(
        &mut self,
        request: &mut Unsigned<'_>,
        place: Place,
        name: &str,
        value: &str,
    ) -> Result<(), SendError> {
        if name.is_empty() {
            return Err(refused("the key has no name"));
        }
        match place {
            Place::Header => self.header(request, name, value),
            Place::Query => {
                self.query(request, &[(name, value)]);
                Ok(())
            }
            Place::Cookie => self.cookie(request, name, value),
        }
    }

    pub fn authorization(
        &mut self,
        request: &mut Unsigned<'_>,
        value: &str,
    ) -> Result<(), SendError> {
        self.header(request, AUTHORIZATION, value)
    }

    pub fn header(
        &mut self,
        request: &mut Unsigned<'_>,
        name: &str,
        value: &str,
    ) -> Result<(), SendError> {
        fits_one_line(name, value)?;
        if header_of(request, name).is_none() {
            let header = (name.to_owned(), value.to_owned());
            request.headers.push(header.clone());
            self.headers.push(header);
        }
        Ok(())
    }

    pub fn query(&mut self, request: &mut Unsigned<'_>, pairs: &[(&str, &str)]) {
        for (name, value) in pairs {
            let pair = format!("{}={}", percent(name), percent(value));
            let query = request.target.query.get_or_insert_default();
            if !query.is_empty() && !query.ends_with('&') {
                query.push('&');
            }
            query.push_str(&pair);
            self.query.push(pair);
        }
    }

    fn cookie(
        &mut self,
        request: &mut Unsigned<'_>,
        name: &str,
        value: &str,
    ) -> Result<(), SendError> {
        fits_one_line(name, value)?;
        let pair = format!("{name}={value}");
        match position_of(request, COOKIE) {
            Some(at) if !request.headers[at].1.is_empty() => {
                let cookies = &mut request.headers[at].1;
                cookies.push_str("; ");
                cookies.push_str(&pair);
            }
            Some(at) => request.headers[at].1.clone_from(&pair),
            None => request.headers.push((COOKIE.to_owned(), pair.clone())),
        }
        self.cookies.push(pair);
        Ok(())
    }
}

fn fits_one_line(name: &str, value: &str) -> Result<(), SendError> {
    if value.contains(['\r', '\n', '\0']) {
        return Err(refused(format!(
            "the value for {name} is more than one line"
        )));
    }
    Ok(())
}

fn position_of(request: &Unsigned<'_>, name: &str) -> Option<usize> {
    let mut headers = request.headers.iter();
    headers.position(|(known, _)| known.eq_ignore_ascii_case(name))
}

fn remove_last<T: PartialEq>(items: &mut Vec<T>, item: &T) {
    if let Some(at) = items.iter().rposition(|known| known == item) {
        items.remove(at);
    }
}

fn without(text: &str, separator: &str, gone: impl Iterator<Item = String>) -> String {
    let mut parts: Vec<String> = text.split(separator).map(str::to_owned).collect();
    for part in gone {
        remove_last(&mut parts, &part);
    }
    parts.join(separator)
}
