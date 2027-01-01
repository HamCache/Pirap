mod lines;
mod name;
mod text;

use std::ops::Range;

use name::NameHint;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Provider {
    Anthropic,
    Aws,
    DigitalOcean,
    Discord,
    Docker,
    GitHub,
    GitLab,
    Google,
    HuggingFace,
    Npm,
    OpenAi,
    PyPi,
    SendGrid,
    Shopify,
    Slack,
    Stripe,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SecretReason {
    Name,
    PrivateKey,
    JsonWebToken,
    KnownToken(Provider),
    Bearer,
    BasicAuth,
    UrlPassword,
    LooksRandom,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretPart {
    pub range: Range<usize>,
    pub reason: SecretReason,
}

pub fn guess(name: &str, value: &str) -> Vec<SecretPart> {
    let hint = name::hint(name);
    let mut parts = text::find(value);
    match hint {
        NameHint::Secret => by_name(value, parts),
        NameHint::NotRandom => {
            parts.retain(|part| part.reason != SecretReason::LooksRandom);
            parts
        }
        NameHint::Unknown => parts,
    }
}

pub fn guess_in_file(text: &str) -> Vec<SecretPart> {
    lines::find(text)
}

pub fn guess_in_a_body(text: &str) -> Vec<SecretPart> {
    let mut parts = text::find(text);
    parts.extend(lines::among(text, parts.clone()));
    parts
}

pub fn guess_in_text(text: &str) -> Vec<SecretPart> {
    text::find(text)
}

fn by_name(value: &str, parts: Vec<SecretPart>) -> Vec<SecretPart> {
    let is_an_address = value.contains("://");
    let has_a_known_shape = parts.iter().any(|part| match part.reason {
        SecretReason::Name => is_an_address,
        SecretReason::Bearer | SecretReason::BasicAuth | SecretReason::UrlPassword => true,
        SecretReason::PrivateKey
        | SecretReason::JsonWebToken
        | SecretReason::KnownToken(_)
        | SecretReason::LooksRandom => false,
    });
    if has_a_known_shape {
        return parts;
    }
    let Some(range) = text::literal_part(value, without_scheme(value)) else {
        return parts;
    };
    if parts.is_empty() && text::is_harmless(&value[range.clone()]) {
        return parts;
    }
    let reason = parts
        .iter()
        .find(|part| part.range == range)
        .map_or(SecretReason::Name, |part| part.reason);
    vec![SecretPart { range, reason }]
}

fn without_scheme(value: &str) -> Range<usize> {
    let end = value.trim_end().len();
    let mut start = value.len() - value.trim_start().len();
    for scheme in ["bearer ", "basic ", "token "] {
        let has_scheme = value
            .get(start..start + scheme.len())
            .is_some_and(|text| text.eq_ignore_ascii_case(scheme));
        if has_scheme {
            start += scheme.len();
            start += value[start..].len() - value[start..].trim_start().len();
            break;
        }
    }
    start.min(end)..end
}
