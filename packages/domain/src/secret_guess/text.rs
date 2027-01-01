mod random;

use std::ops::Range;
use std::sync::LazyLock;

use super::name::{self, Hints, NameHint};
use super::{Provider, SecretPart, SecretReason};

#[derive(Clone, Copy)]
enum Body {
    Words,
    WordsAndDots,
    WordsWithADigit,
    AwsKeyId,
}

const KNOWN_TOKENS: [(Provider, &str, usize, Body); 40] = [
    (Provider::Anthropic, "sk-ant-", 20, Body::Words),
    (Provider::Aws, "AKIA", 16, Body::AwsKeyId),
    (Provider::Aws, "ASIA", 16, Body::AwsKeyId),
    (Provider::DigitalOcean, "dop_v1_", 20, Body::Words),
    (Provider::Docker, "dckr_pat_", 20, Body::Words),
    (Provider::GitHub, "ghp_", 20, Body::Words),
    (Provider::GitHub, "gho_", 20, Body::Words),
    (Provider::GitHub, "ghu_", 20, Body::Words),
    (Provider::GitHub, "ghs_", 20, Body::Words),
    (Provider::GitHub, "ghr_", 20, Body::Words),
    (Provider::GitHub, "github_pat_", 20, Body::Words),
    (Provider::GitLab, "glpat-", 20, Body::Words),
    (Provider::GitLab, "gldt-", 20, Body::Words),
    (Provider::GitLab, "glrt-", 20, Body::Words),
    (Provider::Google, "AIza", 30, Body::Words),
    (Provider::Google, "GOCSPX-", 20, Body::Words),
    (Provider::Google, "ya29.", 20, Body::WordsAndDots),
    (Provider::HuggingFace, "hf_", 30, Body::Words),
    (Provider::Npm, "npm_", 30, Body::Words),
    (Provider::OpenAi, "sk-proj-", 20, Body::Words),
    (Provider::OpenAi, "sk-svcacct-", 20, Body::Words),
    (Provider::OpenAi, "sk-", 32, Body::WordsWithADigit),
    (Provider::PyPi, "pypi-", 40, Body::Words),
    (Provider::SendGrid, "SG.", 40, Body::WordsAndDots),
    (Provider::Shopify, "shpat_", 20, Body::Words),
    (Provider::Shopify, "shpca_", 20, Body::Words),
    (Provider::Shopify, "shppa_", 20, Body::Words),
    (Provider::Shopify, "shpss_", 20, Body::Words),
    (Provider::Slack, "xoxa-", 10, Body::Words),
    (Provider::Slack, "xoxb-", 10, Body::Words),
    (Provider::Slack, "xoxe-", 10, Body::Words),
    (Provider::Slack, "xoxp-", 10, Body::Words),
    (Provider::Slack, "xoxr-", 10, Body::Words),
    (Provider::Slack, "xoxs-", 10, Body::Words),
    (Provider::Slack, "xapp-", 10, Body::Words),
    (Provider::Stripe, "sk_live_", 10, Body::Words),
    (Provider::Stripe, "sk_test_", 10, Body::Words),
    (Provider::Stripe, "rk_live_", 10, Body::Words),
    (Provider::Stripe, "rk_test_", 10, Body::Words),
    (Provider::Stripe, "whsec_", 16, Body::Words),
];

const SECRET_ADDRESSES: [(Provider, &str); 3] = [
    (Provider::Slack, "hooks.slack.com/services/"),
    (Provider::Slack, "hooks.slack.com/workflows/"),
    (Provider::Discord, "discord.com/api/webhooks/"),
];

const WORDS_AFTER_BEARER: [&str; 6] = [
    "token",
    "tokens",
    "auth",
    "authentication",
    "authorization",
    "scheme",
];

const QUOTES: [&str; 4] = ["\\\"", "\\'", "\"", "'"];

const VALUES_WITH_NOTHING_TO_HIDE: [&str; 14] = [
    "true",
    "false",
    "yes",
    "no",
    "on",
    "off",
    "null",
    "nil",
    "none",
    "undefined",
    "enabled",
    "disabled",
    "required",
    "optional",
];

const FOLDERS_AT_THE_ROOT: [&str; 17] = [
    "Applications",
    "Library",
    "Users",
    "Volumes",
    "app",
    "etc",
    "home",
    "mnt",
    "opt",
    "private",
    "root",
    "run",
    "secrets",
    "srv",
    "tmp",
    "usr",
    "var",
];

pub(super) fn find(text: &str) -> Vec<SecretPart> {
    let (mut parts, public_blocks) = pem_blocks(text);
    json_web_tokens(text, &mut parts);
    known_tokens(text, &mut parts);
    secret_addresses(text, &mut parts);
    authorization(text, &mut parts);
    url_passwords(text, &mut parts);
    named_pairs(text, &mut parts);
    named_members(text, &mut parts);
    named_elements(text, &mut parts);
    named_arguments(text, &mut parts);
    let mut ignored = public_blocks;
    ignored.extend(templates(text));
    ignored.sort_unstable_by_key(|range| range.start);
    parts.extend(
        random::find(text)
            .filter(|range| !overlaps_sorted(&ignored, range))
            .map(|range| SecretPart {
                range,
                reason: SecretReason::LooksRandom,
            }),
    );
    without_overlaps(parts)
}

pub(super) fn literal_part(text: &str, range: Range<usize>) -> Option<Range<usize>> {
    let mut range = range;
    loop {
        let part = &text[range.clone()];
        if part.is_empty() || part.chars().all(|c| matches!(c, '*' | '•')) {
            return None;
        }
        if part.starts_with('<') && part.ends_with('>') {
            return None;
        }
        let Some(inside) = part
            .strip_prefix("${")
            .and_then(|rest| rest.strip_suffix('}'))
        else {
            return (!is_a_reference(part) && has_text_outside_templates(part)).then_some(range);
        };
        let name_length = inside
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .unwrap_or(inside.len());
        let after_the_name = &inside[name_length..];
        let operator = [":-", "-", ":=", "="]
            .into_iter()
            .find(|operator| after_the_name.starts_with(operator))?;
        let start = range.start + 2 + name_length + operator.len();
        range = start..range.end - 1;
    }
}

pub(super) fn is_harmless(value: &str) -> bool {
    VALUES_WITH_NOTHING_TO_HIDE
        .iter()
        .any(|word| value.eq_ignore_ascii_case(word))
        || is_a_path(value)
        || is_an_address(value)
}

fn is_a_path(value: &str) -> bool {
    let from_the_root = value
        .strip_prefix('/')
        .and_then(|rest| rest.split_once('/'));
    let names_a_file = value.rsplit_once('.').is_some_and(|(_, ending)| {
        (1..=5).contains(&ending.len()) && ending.chars().all(|c| c.is_ascii_alphanumeric())
    });
    ["./", "../", "~/"]
        .iter()
        .any(|start| value.starts_with(start))
        || from_the_root
            .is_some_and(|(folder, _)| FOLDERS_AT_THE_ROOT.contains(&folder) || names_a_file)
}

fn is_an_address(value: &str) -> bool {
    value.split_once("://").is_some_and(|(scheme, rest)| {
        scheme.len() > 1
            && scheme
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '+')
            && !rest.contains(char::is_whitespace)
    })
}

fn is_a_reference(part: &str) -> bool {
    let is_a_name = |name: &str| {
        !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
    };
    part.strip_prefix('$').is_some_and(is_a_name)
        || part.starts_with("$(") && part.ends_with(')')
        || part
            .strip_prefix('%')
            .and_then(|rest| rest.strip_suffix('%'))
            .is_some_and(is_a_name)
}

fn has_text_outside_templates(part: &str) -> bool {
    const A_FEW_LETTERS: usize = 4;

    let templates = templates(part);
    if templates.is_empty() {
        return true;
    }
    let letters = |text: &str| text.chars().filter(|c| c.is_alphanumeric()).count();
    let inside: usize = templates
        .into_iter()
        .map(|range| letters(&part[range]))
        .sum();
    letters(part) - inside >= A_FEW_LETTERS
}

fn templates(text: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(start) = text[from..].find("{{").map(|at| from + at)
        && let Some(end) = text[start..].find("}}").map(|at| start + at + 2)
    {
        found.push(start..end);
        from = end;
    }
    found
}

fn overlaps_sorted(sorted: &[Range<usize>], range: &Range<usize>) -> bool {
    let next = sorted.partition_point(|other| other.end <= range.start);
    sorted
        .get(next)
        .is_some_and(|other| other.start < range.end)
}

pub(super) fn without_overlaps(mut parts: Vec<SecretPart>) -> Vec<SecretPart> {
    parts.sort_by_key(|part| part.range.start);
    let mut kept: Vec<SecretPart> = Vec::with_capacity(parts.len());
    for part in parts {
        match kept.last_mut() {
            Some(last) if part.range.start < last.range.end => {
                let start = last.range.start;
                let end = last.range.end.max(part.range.end);
                if part.range.len() > last.range.len() {
                    *last = part;
                }
                last.range = start..end;
            }
            Some(_) | None => kept.push(part),
        }
    }
    kept
}

fn starts_a_word(text: &str, at: usize) -> bool {
    !text[..at]
        .chars()
        .next_back()
        .is_some_and(|c| c.is_alphanumeric() || c == '_')
}

fn length_while(text: &str, belongs: impl Fn(char) -> bool) -> usize {
    text.find(|c| !belongs(c)).unwrap_or(text.len())
}

fn is_word_character(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '_')
}

fn pem_blocks(text: &str) -> (Vec<SecretPart>, Vec<Range<usize>>) {
    const BEGIN: &str = "-----BEGIN ";
    const END: &str = "-----END ";
    const DASHES: &str = "-----";

    let mut secret = Vec::new();
    let mut public = Vec::new();
    let mut from = 0;
    while let Some(start) = text[from..].find(BEGIN).map(|at| from + at) {
        let title = &text[start + BEGIN.len()..];
        let title = &title[..length_while(title, |c| c.is_ascii_uppercase() || c == ' ')];
        let body = start + BEGIN.len() + title.len();
        let next_block = text[body..].find(BEGIN).map_or(text.len(), |at| body + at);
        let end = text[body..next_block]
            .find(END)
            .map(|at| body + at + END.len())
            .and_then(|at| Some(at + text[at..next_block].find(DASHES)? + DASHES.len()));
        if title.contains("PRIVATE KEY") {
            secret.push(SecretPart {
                range: start..end.unwrap_or(next_block),
                reason: SecretReason::PrivateKey,
            });
        } else if let Some(end) = end {
            public.push(start..end);
        }
        from = end.unwrap_or(next_block);
    }
    (secret, public)
}

fn json_web_tokens(text: &str, parts: &mut Vec<SecretPart>) {
    const SHORTEST_PIECE: usize = 10;

    let mut from = 0;
    while let Some(start) = text[from..].find("eyJ").map(|at| from + at) {
        let length = length_while(&text[start..], |c| is_word_character(c) || c == '.');
        let token = text[start..start + length].trim_end_matches('.');
        let mut pieces = token.split('.');
        let has_three_pieces = pieces.next().is_some_and(|p| p.len() >= SHORTEST_PIECE)
            && pieces.next().is_some_and(|p| p.len() >= SHORTEST_PIECE)
            && pieces.next().is_some();
        if has_three_pieces && starts_a_word(text, start) {
            parts.push(SecretPart {
                range: start..start + token.len(),
                reason: SecretReason::JsonWebToken,
            });
        }
        from = start + length;
    }
}

static KNOWN_TOKENS_BY_FIRST_BYTE: LazyLock<Vec<Vec<usize>>> = LazyLock::new(|| {
    let mut by_first_byte = vec![Vec::new(); 256];
    for (index, (_, prefix, ..)) in KNOWN_TOKENS.iter().enumerate() {
        by_first_byte[usize::from(prefix.as_bytes()[0])].push(index);
    }
    by_first_byte
});

fn known_tokens(text: &str, parts: &mut Vec<SecretPart>) {
    let mut look_from = [0; KNOWN_TOKENS.len()];
    for (start, byte) in text.bytes().enumerate() {
        for index in &KNOWN_TOKENS_BY_FIRST_BYTE[usize::from(byte)] {
            let (provider, prefix, shortest, body) = KNOWN_TOKENS[*index];
            let body_start = start + prefix.len();
            if start < look_from[*index] || !text.as_bytes()[start..].starts_with(prefix.as_bytes())
            {
                continue;
            }
            let rest = &text[body_start..];
            let length = length_while(rest, |c| belongs_to_a_token(body, c));
            look_from[*index] = body_start + length;
            let found = rest[..length].trim_end_matches('.');
            if found.len() >= shortest
                && has_the_right_letters(body, found, shortest)
                && starts_a_word(text, start)
            {
                parts.push(SecretPart {
                    range: start..body_start + found.len(),
                    reason: SecretReason::KnownToken(provider),
                });
            }
        }
    }
}

fn belongs_to_a_token(body: Body, c: char) -> bool {
    match body {
        Body::Words | Body::WordsWithADigit => is_word_character(c),
        Body::WordsAndDots => is_word_character(c) || c == '.',
        Body::AwsKeyId => c.is_ascii_alphanumeric(),
    }
}

fn has_the_right_letters(body: Body, found: &str, length_of_an_id: usize) -> bool {
    match body {
        Body::Words | Body::WordsAndDots => true,
        Body::WordsWithADigit => found.contains(|c: char| c.is_ascii_digit()),
        Body::AwsKeyId => {
            found.len() == length_of_an_id
                && found
                    .chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        }
    }
}

fn secret_addresses(text: &str, parts: &mut Vec<SecretPart>) {
    for (provider, address) in SECRET_ADDRESSES {
        for (at, _) in text.match_indices(address) {
            let start = at + address.len();
            let length = length_while(&text[start..], |c| is_word_character(c) || c == '/');
            if length > 0 {
                parts.push(SecretPart {
                    range: start..start + length,
                    reason: SecretReason::KnownToken(provider),
                });
            }
        }
    }
}

fn authorization(text: &str, parts: &mut Vec<SecretPart>) {
    let first_letter = text.len() - text.trim_start().len();
    let after_the_last_letter = text.trim_end().len();
    for (scheme, reason) in [
        ("Bearer ", SecretReason::Bearer),
        ("bearer ", SecretReason::Bearer),
        ("BEARER ", SecretReason::Bearer),
        ("Basic ", SecretReason::BasicAuth),
        ("basic ", SecretReason::BasicAuth),
        ("BASIC ", SecretReason::BasicAuth),
    ] {
        for (at, _) in text.match_indices(scheme) {
            if !starts_a_word(text, at) {
                continue;
            }
            let after = &text[at + scheme.len()..];
            let start = at + scheme.len() + length_while(after, |c| c == ' ');
            let length = length_while(&text[start..], |c| {
                is_word_character(c) || matches!(c, '.' | '~' | '+' | '/' | '=')
            });
            let end = start + length;
            let is_the_whole_text = at <= first_letter && end >= after_the_last_letter;
            let credentials = &text[start..end];
            let is_secret = if reason == SecretReason::BasicAuth {
                is_user_and_password(credentials)
            } else {
                is_a_bearer_token(credentials, is_the_whole_text)
            };
            if is_secret {
                parts.push(SecretPart {
                    range: start..end,
                    reason,
                });
            }
        }
    }
}

fn is_a_bearer_token(token: &str, is_the_whole_text: bool) -> bool {
    const SHORTEST_IN_A_SENTENCE: usize = 8;

    let is_a_word_about_bearer = WORDS_AFTER_BEARER
        .iter()
        .any(|word| token.eq_ignore_ascii_case(word));
    let stands_out =
        token.len() >= SHORTEST_IN_A_SENTENCE && token.contains(|c: char| c.is_ascii_digit());
    !token.is_empty() && !is_a_word_about_bearer && (is_the_whole_text || stands_out)
}

fn is_user_and_password(base64: &str) -> bool {
    let mut bits = 0_u32;
    let mut count = 0;
    let mut has_colon = false;
    for byte in base64.trim_end_matches('=').bytes() {
        let digit = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return false,
        };
        bits = (bits << 6 | u32::from(digit)) & 0xffff;
        count += 6;
        if count >= 8 {
            count -= 8;
            let decoded = (bits >> count) & 0xff;
            if decoded < 0x20 {
                return false;
            }
            has_colon |= decoded == u32::from(b':');
        }
    }
    has_colon
}

struct Address {
    authority_end: usize,
    first_colon: Option<usize>,
    last_at: Option<usize>,
    at_after_a_slash: Option<usize>,
}

fn read_address(text: &str, start: usize) -> Address {
    let mut address = Address {
        authority_end: text.len(),
        first_colon: None,
        last_at: None,
        at_after_a_slash: None,
    };
    let mut in_authority = true;
    let mut depth = 0_usize;
    let mut before = ' ';
    for (offset, character) in text[start..].char_indices() {
        let at = start + offset;
        match character {
            '{' if matches!(before, '$' | '{') => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            ':' if text[at..].starts_with("://") => {
                address.authority_end = address.authority_end.min(at);
                break;
            }
            _ if depth > 0 => {}
            '"' | '\'' | '`' | '<' | '>' | '\\' => {
                address.authority_end = address.authority_end.min(at);
                break;
            }
            _ if character.is_whitespace() => {
                address.authority_end = address.authority_end.min(at);
                break;
            }
            '/' | '?' | '#' if in_authority => {
                in_authority = false;
                address.authority_end = at;
            }
            ':' if in_authority && address.first_colon.is_none() => {
                address.first_colon = Some(at);
            }
            '@' if in_authority => address.last_at = Some(at),
            '@' if address.at_after_a_slash.is_none() => address.at_after_a_slash = Some(at),
            _ => {}
        }
        before = character;
    }
    address
}

fn url_passwords(text: &str, parts: &mut Vec<SecretPart>) {
    for (at, separator) in text.match_indices("://") {
        let start = at + separator.len();
        let address = read_address(text, start);
        let end_of_user_info = address.last_at.or_else(|| {
            let after_colon = &text[address.first_colon? + 1..address.authority_end];
            let is_a_port = after_colon.is_empty()
                || after_colon.starts_with(['{', '$'])
                || after_colon.ends_with(|c: char| c.is_ascii_digit() || c == '}')
                    && after_colon
                        .rsplit(':')
                        .next()
                        .is_some_and(|port| port.chars().all(|c| c.is_ascii_digit()));
            address.at_after_a_slash.filter(|_| !is_a_port)
        });
        let Some(end) = end_of_user_info else {
            continue;
        };
        let secret = match address.first_colon.filter(|colon| *colon < end) {
            Some(colon) => literal_part(text, colon + 1..end),
            None => {
                literal_part(text, start..end).filter(|user| random::is_random(&text[user.clone()]))
            }
        };
        parts.extend(secret.map(|range| SecretPart {
            range,
            reason: SecretReason::UrlPassword,
        }));
    }
}

fn name_before(text: &str) -> &str {
    const LONGEST_NAME: usize = 64;

    let length = text
        .bytes()
        .rev()
        .take(LONGEST_NAME)
        .take_while(|byte| is_word_character(char::from(*byte)) || *byte == b'.')
        .count();
    &text[text.len() - length..]
}

fn named_members(text: &str, parts: &mut Vec<SecretPart>) {
    let mut hints = Hints::default();
    let mut from = 0;
    while let Some(colon) = text[from..].find(':').map(|at| from + at) {
        from = colon + 1;
        let (name, name_is_quoted) = member_name(&text[..colon]);
        if name.is_empty() || hints.of(name) != NameHint::Secret {
            continue;
        }
        let after = &text[from..];
        let start = from + (after.len() - after.trim_start().len());
        let range = match opening_quote(&text[start..]) {
            Some(quote) => {
                let start = start + quote.len();
                start..start + length_to_the_closing_quote(&text[start..], quote)
            }
            None if name_is_quoted => {
                start..start + length_while(&text[start..], |c| c.is_ascii_digit() || c == '.')
            }
            None => continue,
        };
        from = range.end;
        if !is_harmless(&text[range.clone()])
            && let Some(range) = literal_part(text, range)
        {
            parts.push(SecretPart {
                range,
                reason: SecretReason::Name,
            });
        }
    }
}

fn named_elements(text: &str, parts: &mut Vec<SecretPart>) {
    let mut from = 0;
    while let Some(end) = text[from..].find("</").map(|at| from + at) {
        let start = std::mem::replace(&mut from, end + 2);
        let length = length_while(&text[from..], |c| {
            is_word_character(c) || matches!(c, ':' | '.')
        });
        let name = &text[from..from + length];
        let own_name = name.rsplit_once(':').map_or(name, |(_, own)| own);
        let is_closed = text[from + length..].starts_with('>');
        if !is_closed || name::hint(own_name) != NameHint::Secret {
            continue;
        }
        let Some(value) = value_of_an_element(&text[start..end], name) else {
            continue;
        };
        let value = start + value.start..start + value.end;
        if !is_harmless(&text[value.clone()])
            && let Some(range) = literal_part(text, value)
        {
            parts.push(SecretPart {
                range,
                reason: SecretReason::Name,
            });
        }
    }
}

fn named_arguments(text: &str, parts: &mut Vec<SecretPart>) {
    let mut from = 0;
    while let Some(opened) = text[from..].find('(').map(|at| from + at) {
        from = opened + 1;
        let Some(name) = quoted_argument(text, from) else {
            continue;
        };
        let after = &text[name.end + 1..];
        let comma = name.end + 1 + after.len() - after.trim_start().len();
        if !sets_a_value(name_before(&text[..opened]))
            || name::hint(&text[name]) != NameHint::Secret
            || !text[comma..].starts_with(',')
        {
            continue;
        }
        let Some(value) = quoted_argument(text, comma + 1) else {
            continue;
        };
        if !is_harmless(&text[value.clone()])
            && let Some(range) = literal_part(text, value)
        {
            parts.push(SecretPart {
                range,
                reason: SecretReason::Name,
            });
        }
    }
}

fn sets_a_value(function: &str) -> bool {
    let own_name = function.rsplit('.').next().unwrap_or_default();
    own_name.starts_with("set") || matches!(own_name, "add" | "append" | "header")
}

fn quoted_argument(text: &str, from: usize) -> Option<Range<usize>> {
    let rest = &text[from..];
    let start = from + rest.len() - rest.trim_start().len();
    let quote = ["\"", "'", "`"]
        .into_iter()
        .find(|quote| text[start..].starts_with(quote))?;
    let start = start + quote.len();
    let end = start + length_to_the_closing_quote(&text[start..], quote);
    text[end..].starts_with(quote).then_some(start..end)
}

fn value_of_an_element(before_the_end: &str, name: &str) -> Option<Range<usize>> {
    const RAW: &str = "<![CDATA[";

    let raw = before_the_end.trim_end().strip_suffix("]]>");
    let raw = raw.and_then(|inside| Some((inside.rfind(RAW)?, inside.len())));
    let (after_the_tag, value) = match raw {
        Some((start, end)) => (start, start + RAW.len()..end),
        None => {
            let start = before_the_end.rfind('>')? + 1;
            (start, start..before_the_end.len())
        }
    };
    let tag = before_the_end[..after_the_tag]
        .trim_end()
        .strip_suffix('>')?;
    let inside = &tag[tag.rfind('<')? + 1..];
    let is_its_start = inside
        .strip_prefix(name)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace));
    let text = &before_the_end[value.clone()];
    let start = value.start + text.len() - text.trim_start().len();
    let end = start + text.trim().len();
    is_its_start.then_some(start..end)
}

fn member_name(before_the_colon: &str) -> (&str, bool) {
    let trimmed = before_the_colon.trim_end();
    QUOTES
        .into_iter()
        .find_map(|quote| trimmed.strip_suffix(quote))
        .map_or_else(
            || (name_before(before_the_colon), false),
            |inside| (name_before(inside), true),
        )
}

fn opening_quote(text: &str) -> Option<&'static str> {
    QUOTES.into_iter().find(|quote| text.starts_with(quote))
}

fn length_to_the_closing_quote(text: &str, quote: &str) -> usize {
    let escape = if quote.len() > 1 { "\\\\" } else { "\\" };
    let mut at = 0;
    while let Some(character) = text[at..].chars().next() {
        let rest = &text[at..];
        if let Some(escaped) = rest.strip_prefix(escape) {
            let length = [quote, escape]
                .into_iter()
                .find(|unit| escaped.starts_with(unit))
                .map(str::len)
                .or_else(|| escaped.chars().next().map(char::len_utf8));
            at += escape.len() + length.unwrap_or_default();
        } else if rest.starts_with(quote) || character == '\n' {
            return at;
        } else {
            at += character.len_utf8();
        }
    }
    text.len()
}

fn named_pairs(text: &str, parts: &mut Vec<SecretPart>) {
    let mut from = 0;
    while let Some(equals) = text[from..].find('=').map(|at| from + at) {
        let rest = &text[equals + 1..];
        let spaces = rest.len() - rest.trim_start_matches([' ', '\t']).len();
        let is_quoted = rest[spaces..].starts_with(['"', '\'']);
        let start = equals + 1 + if is_quoted { spaces } else { 0 };
        from = start;
        let before = &text[..equals];
        let before = if is_quoted {
            before.trim_end_matches([' ', '\t'])
        } else {
            before
        };
        let name = name_before(before);
        let name_start = before.len() - name.len();
        let is_a_pair = !name.is_empty()
            && text[..name_start]
                .chars()
                .next_back()
                .is_none_or(|c| c.is_whitespace() || matches!(c, '?' | '&' | ';' | ','));
        if !is_a_pair || name::hint(name) != NameHint::Secret {
            continue;
        }
        let rest = &text[start..];
        let range = match rest.chars().next() {
            Some(quote @ ('"' | '\'')) => {
                let length = length_while(&rest[1..], |c| c != quote && c != '\n');
                start + 1..start + 1 + length
            }
            _ => {
                let length = length_while(rest, |c| {
                    !c.is_whitespace() && !matches!(c, '&' | ';' | '#' | '"' | '\'' | '`')
                });
                start..start + length
            }
        };
        from = range.end;
        let value = &text[range.clone()];
        let is_code = value.starts_with(['=', '>']) || value.contains('(');
        if !is_code
            && !is_harmless(value)
            && let Some(range) = literal_part(text, range)
        {
            parts.push(SecretPart {
                range,
                reason: SecretReason::Name,
            });
        }
    }
}
