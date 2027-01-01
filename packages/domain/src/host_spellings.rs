use std::collections::BTreeSet;
use std::ops::Range;

use crate::address::{ascii_name, ip_v4, name_in_its_script};
use crate::secret::SecretValue;

const BETWEEN_LABELS: [char; 4] = ['.', '\u{3002}', '\u{ff0e}', '\u{ff61}'];
const FEWEST_LETTERS_HIDDEN_EVERYWHERE: usize = 3;
const FEWEST_LETTERS_OF_A_PATH_HIDDEN_ALONE: usize = 8;
const LONGEST_HOST: usize = 1024;

#[derive(Clone)]
struct PartOfAHost {
    in_ascii: Range<usize>,
    in_its_script: Range<usize>,
}

struct WrittenHost<'a> {
    url: &'a str,
    host: Range<usize>,
    end_of_the_authority: usize,
    ascii: String,
    in_its_script: String,
}

fn labels(host: &str) -> Vec<Range<usize>> {
    let mut labels = Vec::new();
    let mut start = 0;
    for (end, separator) in host.match_indices(BETWEEN_LABELS) {
        labels.push(start..end);
        start = end + separator.len();
    }
    labels.push(start..host.len());
    labels
}

fn has_at_least(letters: usize, text: &str) -> bool {
    text.chars().nth(letters - 1).is_some()
}

pub(crate) fn is_long_enough_to_hide(text: &str) -> bool {
    has_at_least(FEWEST_LETTERS_HIDDEN_EVERYWHERE, text)
}

fn groups_in(part: &str) -> Option<Vec<u16>> {
    if part.is_empty() {
        return Some(Vec::new());
    }
    let (last, before) = part
        .rsplit_once(':')
        .map_or((part, None), |(a, b)| (b, Some(a)));
    let mut groups = before.map_or(Some(Vec::new()), groups_in)?;
    if let Some([a, b, c, d]) = ip_v4(last) {
        groups.extend([u16::from_be_bytes([a, b]), u16::from_be_bytes([c, d])]);
    } else {
        let is_a_group = last.len() <= 4 && last.bytes().all(|byte| byte.is_ascii_hexdigit());
        groups.push(u16::from_str_radix(last, 16).ok().filter(|_| is_a_group)?);
    }
    Some(groups)
}

fn groups_of_an_ip_v6(written: &str) -> Option<[u16; 8]> {
    let Some((start, end)) = written.split_once("::") else {
        return groups_in(written)?.try_into().ok();
    };
    let (mut groups, end) = (groups_in(start)?, groups_in(end)?);
    let zeros = 8_usize.checked_sub(groups.len() + end.len())?;
    groups.extend(std::iter::repeat_n(0, zeros));
    groups.extend(end);
    groups.try_into().ok()
}

fn shortest_ip_v6(groups: [u16; 8]) -> String {
    let written = |groups: &[u16]| {
        let groups: Vec<String> = groups.iter().map(|group| format!("{group:x}")).collect();
        groups.join(":")
    };
    let zeros_from = |start: usize| {
        groups[start..]
            .iter()
            .take_while(|&&group| group == 0)
            .count()
    };
    let (length, start) = (0..8)
        .map(|start| (zeros_from(start), start))
        .max_by_key(|&(length, start)| (length, 8 - start))
        .unwrap_or_default();
    if length < 2 {
        return written(&groups);
    }
    let (before, after) = (&groups[..start], &groups[start + length..]);
    format!("{}::{}", written(before), written(after))
}

fn as_a_client_writes_it(host: &str) -> Option<String> {
    if let Some(inside) = host.strip_prefix('[') {
        let groups = groups_of_an_ip_v6(inside.strip_suffix(']')?)?;
        return Some(format!("[{}]", shortest_ip_v6(groups)));
    }
    let name = ascii_name(host)?;
    let name = name.trim_end_matches('.');
    (!name.is_empty()).then(|| name.to_owned())
}

impl<'a> WrittenHost<'a> {
    fn of(url: &'a str) -> Option<Self> {
        let url = url.trim();
        let start = url.find("://").map_or(0, |at| at + "://".len());
        let rest = &url[start..];
        let end_of_the_authority = start + rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let authority = &url[start..end_of_the_authority];
        let start = start + authority.rfind('@').map_or(0, |at| at + 1);
        let place = &url[start..end_of_the_authority];
        let length = if place.starts_with('[') {
            place.find(']')? + 1
        } else {
            place.find(':').unwrap_or(place.len())
        };
        let host = start..start + length;
        let ascii = as_a_client_writes_it(&url[host.clone()])?;
        let in_its_script = name_in_its_script(&ascii).unwrap_or_else(|| ascii.clone());
        Some(Self {
            url,
            host,
            end_of_the_authority,
            ascii,
            in_its_script,
        })
    }

    fn whole(&self) -> PartOfAHost {
        PartOfAHost {
            in_ascii: 0..self.ascii.len(),
            in_its_script: 0..self.in_its_script.len(),
        }
    }

    fn part(&self, written: &str, part: &Range<usize>) -> Option<PartOfAHost> {
        if self.ascii.starts_with('[') {
            return Some(self.whole());
        }
        let in_ascii = labels(&self.ascii);
        let in_its_script = labels(&self.in_its_script);
        let written_labels = labels(written);
        let has_every_label = in_ascii.len() == in_its_script.len()
            && written_labels.len() >= in_ascii.len()
            && written_labels[in_ascii.len()..].iter().all(Range::is_empty);
        if !has_every_label {
            return Some(self.whole());
        }
        let is_touched = |label: &Range<usize>| label.start < part.end && part.start < label.end;
        let first = written_labels.iter().position(is_touched)?;
        let last = written_labels.iter().rposition(is_touched)?;
        let letters_before = |index: usize, end: usize| {
            let before = written.get(written_labels[index].start..end)?;
            let before = if before.is_ascii() {
                before.to_ascii_lowercase()
            } else {
                ascii_name(before)?
            };
            let label = &self.ascii[in_ascii[index].clone()];
            let is_as_written = !label.starts_with("xn--") && label.starts_with(&before);
            is_as_written.then_some(before.len())
        };
        let skipped = if part.start > written_labels[first].start {
            letters_before(first, part.start).unwrap_or(0)
        } else {
            0
        };
        let taken = if part.end < written_labels[last].end {
            letters_before(last, part.end)
        } else {
            None
        };
        let within = |labels: &[Range<usize>]| {
            let start = labels[first].start + skipped;
            let end = taken.map(|taken| labels[last].start + taken);
            start..end.filter(|end| *end > start).unwrap_or(labels[last].end)
        };
        Some(PartOfAHost {
            in_ascii: within(&in_ascii),
            in_its_script: within(&in_its_script),
        })
    }

    fn parts_filled_by(&self, secret: &str) -> Vec<PartOfAHost> {
        let host = &self.host;
        if secret.is_empty() {
            return Vec::new();
        }
        let parts = self.url.match_indices(secret).filter_map(|(at, _)| {
            let start = at.max(host.start);
            let end = (at + secret.len()).min(host.end);
            let part = start.checked_sub(host.start)?..end.checked_sub(host.start)?;
            let written = &self.url[host.clone()];
            (!part.is_empty())
                .then(|| self.part(written, &part))
                .flatten()
        });
        parts.collect()
    }

    fn is_spelled_the_same_in(&self, part: &PartOfAHost, secret: &str) -> bool {
        self.ascii[part.in_ascii.clone()] == *secret
            && self.in_its_script[part.in_its_script.clone()] == *secret
    }

    fn spellings_of(&self, part: &PartOfAHost) -> Vec<String> {
        let spellings = [
            (&self.ascii, &part.in_ascii),
            (&self.in_its_script, &part.in_its_script),
        ];
        let spellings = spellings.into_iter().filter_map(|(host, part)| {
            let part = &host[part.clone()];
            let hidden = [part, host.as_str()].into_iter();
            let mut hidden = hidden.filter(|text| is_long_enough_to_hide(text));
            hidden.next().map(str::to_owned)
        });
        spellings.collect()
    }

    fn what_follows_the_host(&self, secret: &str) -> Vec<String> {
        let end = self.end_of_the_authority;
        let ends = self.url.match_indices(secret).filter_map(|(at, _)| {
            let end_of_the_secret = at + secret.len();
            (at < self.host.end && end_of_the_secret > end).then_some(end_of_the_secret)
        });
        let port = &self.url[self.host.end..end];
        let texts = ends.flat_map(|end_of_the_secret| {
            let rest = &self.url[end..end_of_the_secret];
            let is_found_alone = has_at_least(FEWEST_LETTERS_OF_A_PATH_HIDDEN_ALONE, rest);
            let alone = is_found_alone.then(|| rest.to_owned());
            let with_the_host = [port, ""].map(|port| format!("{}{port}{rest}", self.ascii));
            with_the_host.into_iter().chain(alone)
        });
        texts.collect()
    }

    fn part_named_by(&self, secret: &str) -> Option<PartOfAHost> {
        let host = if secret.contains("://") {
            WrittenHost::of(secret)?.in_its_script
        } else {
            let name = Some(secret).filter(|secret| secret.len() <= LONGEST_HOST);
            let name = ascii_name(name?)?;
            name_in_its_script(&name).unwrap_or(name)
        };
        let host = host.trim_matches('.');
        if !is_long_enough_to_hide(host) {
            return None;
        }
        let at = self.in_its_script.find(host)?;
        self.part(&self.in_its_script, &(at..at + host.len()))
    }
}

fn as_secrets(spellings: impl Iterator<Item = String>) -> Vec<SecretValue> {
    let spellings: BTreeSet<String> = spellings.collect();
    spellings.into_iter().map(SecretValue::new).collect()
}

pub fn spellings_in_the_host(url: &str, secrets: &[SecretValue]) -> Vec<SecretValue> {
    let Some(written) = WrittenHost::of(url) else {
        return Vec::new();
    };
    let secrets = secrets.iter().map(|secret| secret.expose().trim());
    as_secrets(secrets.flat_map(|secret| {
        let mut parts = written.parts_filled_by(secret);
        parts.retain(|part| !written.is_spelled_the_same_in(part, secret));
        let mut spellings = Vec::new();
        for part in &parts {
            spellings.extend(written.spellings_of(part));
        }
        if !parts.is_empty() {
            spellings.extend(written.what_follows_the_host(secret));
        }
        spellings
    }))
}

pub fn spellings_in_another_host(url: &str, secrets: &[SecretValue]) -> Vec<SecretValue> {
    let Some(written) = WrittenHost::of(url) else {
        return Vec::new();
    };
    let secrets = secrets.iter().map(|secret| secret.expose().trim());
    as_secrets(secrets.flat_map(|secret| {
        let Some(part) = written.part_named_by(secret) else {
            return Vec::new();
        };
        let mut spellings = written.spellings_of(&part);
        if let Some(whole_url) = WrittenHost::of(secret).filter(|_| secret.contains("://")) {
            spellings.extend(whole_url.what_follows_the_host(secret));
        }
        spellings
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(spellings: &[SecretValue]) -> Vec<&str> {
        spellings.iter().map(SecretValue::expose).collect()
    }

    fn found(url: &str, secret: &str) -> Vec<String> {
        let spellings = spellings_in_the_host(url, &[SecretValue::new(secret)]);
        texts(&spellings).into_iter().map(str::to_owned).collect()
    }

    #[test]
    fn a_secret_in_a_host_has_the_spellings_of_its_own_part() {
        for (url, secret, spellings) in [
            ("https://AbCd.a.test/x", "AbCd", &["abcd"][..]),
            ("https://ann:pw@AbCd.a.test:81", "AbCd", &["abcd"]),
            ("AbCd.a.test:3128", "AbCd", &["abcd"]),
            ("https://shop-AbCd-Eu.a.test", "AbCd", &["abcd"]),
            ("https://a.Bc.De.test/", "Bc.De", &["bc.de"]),
            ("https://x.Bc.D", "c.D", &["c.d"]),
            (
                "https://Bücher.a.test/",
                "Bücher",
                &["bücher", "xn--bcher-kva"],
            ),
            (
                "https://x-Bücher.a.test/",
                "Büch",
                &["x-bücher", "xn--x-bcher-p2a"],
            ),
            ("https://AbCd。a.test/", "AbCd", &["abcd"]),
            ("http://[2001:DB8::0:1]/", "DB8", &["[2001:db8::1]"]),
            ("https://Ab.a.test/", "Ab", &["ab.a.test"]),
            ("https://abcd.a.test/", "abcd", &[]),
            ("https://ab.a.test/", "ab", &[]),
            ("https://a.test/AbCd", "AbCd", &[]),
            ("https://AbCd:pw@a.test/", "AbCd", &[]),
            ("https://a.test/", ".", &[]),
            ("https://a.test/", " ", &[]),
            ("https:///", "AbCd", &[]),
        ] {
            assert_eq!(found(url, secret), spellings, "{url} {secret}");
        }
    }

    #[test]
    fn an_ip_v6_address_is_written_as_a_client_writes_it() {
        for (written, as_sent) in [
            ("[2001:DB8:0:0:1:0:0:1]", Some("[2001:db8::1:0:0:1]")),
            ("[2001:0DB8:0:1:1:1:1:1]", Some("[2001:db8:0:1:1:1:1:1]")),
            ("[0:0:0:0:0:0:0:0]", Some("[::]")),
            ("[::1]", Some("[::1]")),
            ("[FE80::]", Some("[fe80::]")),
            ("[::FFFF:1.2.3.4]", Some("[::ffff:102:304]")),
            ("[1:2:3:4:5:6:7:8:9]", None),
            ("[1::2::3]", None),
            ("[12345::]", None),
            ("[+1::]", None),
            ("[g::]", None),
            ("[]", None),
        ] {
            assert_eq!(
                as_a_client_writes_it(written).as_deref(),
                as_sent,
                "{written}"
            );
        }
    }

    #[test]
    fn a_secret_that_goes_on_after_the_host_is_found_whole() {
        let secret = "https://Made.test:443/Hook-Path";
        let spellings = [
            "/Hook-Path",
            "made.test",
            "made.test/Hook-Path",
            "made.test:443/Hook-Path",
        ];
        assert_eq!(found(secret, secret), spellings);
    }

    #[test]
    fn a_secret_is_found_in_a_host_that_another_server_named() {
        let spellings = |url: &str, secret: &str| {
            let found = spellings_in_another_host(url, &[SecretValue::new(secret)]);
            texts(&found).join(" ")
        };
        for (url, secret, found) in [
            ("https://abcd.b.test/", "AbCd", "abcd"),
            (
                "https://xn--bcher-kva.b.test/",
                "BÜCHER",
                "bücher xn--bcher-kva",
            ),
            ("https://made.test/x", "https://Made.test", "made.test"),
            ("https://b.test/", "AbCd", ""),
            ("https://ab.test/", "Ab", ""),
            ("https://b.test/", "a b/c", ""),
        ] {
            assert_eq!(spellings(url, secret), found, "{url} {secret}");
        }
    }
}
