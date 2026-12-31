use super::{Received, Verdict, same};

pub fn check_header(received: &Received, name: &str, value: &str) -> Verdict {
    same(name, &received.all(name).join(" and "), value)
}

pub fn check_query(received: &Received, name: &str, value: &str) -> Verdict {
    let sent: Vec<String> = received
        .query()
        .into_iter()
        .filter(|(known, _)| known == name)
        .map(|(_, value)| value)
        .collect();
    same(name, &sent.join(" and "), value)
}

pub fn check_cookie(received: &Received, name: &str, value: &str) -> Verdict {
    let sent: Vec<&str> = received
        .all("cookie")
        .into_iter()
        .flat_map(|cookies| cookies.split("; "))
        .filter_map(|cookie| cookie.split_once('='))
        .filter(|(known, _)| *known == name)
        .map(|(_, value)| value)
        .collect();
    same(name, &sent.join(" and "), value)
}
