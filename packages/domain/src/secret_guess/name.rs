use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NameHint {
    Secret,
    NotRandom,
    Unknown,
}

const SECRET_ANYWHERE: [&str; 12] = [
    "password",
    "passwords",
    "passwd",
    "passphrase",
    "passcode",
    "secret",
    "secrets",
    "token",
    "apikey",
    "credential",
    "credentials",
    "authorization",
];
const SECRET_AT_THE_END: [&str; 9] = [
    "pass",
    "pwd",
    "pat",
    "salt",
    "dsn",
    "jwt",
    "bearer",
    "signature",
    "sig",
];
const SECRET_ENDINGS_OF_ONE_WORD: [&str; 7] = [
    "password",
    "passwd",
    "secret",
    "token",
    "apikey",
    "secretkey",
    "privatekey",
];
const WHOLE_NAMES: [&[&str]; 2] = [&["cookie"], &["set", "cookie"]];
const COPIES_OF_A_NAME: [&str; 19] = [
    "backup",
    "current",
    "default",
    "dev",
    "development",
    "live",
    "local",
    "new",
    "old",
    "previous",
    "prod",
    "production",
    "qa",
    "sandbox",
    "stage",
    "staging",
    "test",
    "uat",
    "v",
];
const ABOUT_A_SECRET: [&str; 73] = [
    "age",
    "alg",
    "algorithm",
    "at",
    "audience",
    "backend",
    "cost",
    "count",
    "date",
    "days",
    "dir",
    "disabled",
    "enabled",
    "endpoint",
    "env",
    "exp",
    "expiration",
    "expires",
    "expiry",
    "field",
    "file",
    "format",
    "header",
    "hint",
    "host",
    "hours",
    "id",
    "in",
    "issuer",
    "label",
    "len",
    "length",
    "lifetime",
    "limit",
    "manager",
    "max",
    "method",
    "min",
    "minutes",
    "mode",
    "ms",
    "name",
    "path",
    "pattern",
    "policy",
    "port",
    "prefix",
    "provider",
    "regex",
    "required",
    "rotation",
    "rounds",
    "scope",
    "scopes",
    "seconds",
    "secs",
    "size",
    "status",
    "store",
    "strategy",
    "strength",
    "suffix",
    "symbol",
    "timeout",
    "ttl",
    "type",
    "uri",
    "url",
    "usage",
    "user",
    "username",
    "validity",
    "version",
];
const WORDS_OF_PROTECTED_VALUES: [&str; 19] = [
    "access",
    "admin",
    "api",
    "auth",
    "bearer",
    "client",
    "encryption",
    "facebook",
    "fb",
    "instagram",
    "internal",
    "master",
    "meta",
    "private",
    "refresh",
    "root",
    "secret",
    "service",
    "signing",
];
const PUBLIC_PHRASES: [[&str; 2]; 10] = [
    ["account", "sid"],
    ["continuation", "token"],
    ["cursor", "token"],
    ["next", "token"],
    ["page", "token"],
    ["pagination", "token"],
    ["public", "key"],
    ["publishable", "key"],
    ["site", "key"],
    ["sync", "token"],
];
const SECRET_PHRASES: [[&str; 2]; 4] = [
    ["basic", "auth"],
    ["http", "auth"],
    ["proxy", "auth"],
    ["redis", "auth"],
];
const WORDS_BEFORE_A_KEY_THAT_IS_NOT_SECRET: [&str; 18] = [
    "cache",
    "composite",
    "dedup",
    "foreign",
    "group",
    "idempotency",
    "index",
    "lookup",
    "natural",
    "object",
    "ordering",
    "partition",
    "primary",
    "routing",
    "row",
    "shortcut",
    "sort",
    "translation",
];
const RANDOM_BUT_PUBLIC: [&str; 22] = [
    "checksum",
    "commit",
    "cursor",
    "digest",
    "dir",
    "etag",
    "file",
    "fingerprint",
    "guid",
    "hash",
    "id",
    "ids",
    "image",
    "integrity",
    "name",
    "path",
    "rev",
    "revision",
    "sha",
    "sitekey",
    "uid",
    "uuid",
];

#[derive(Default)]
pub(super) struct Hints<'a>(HashMap<&'a str, NameHint>);

impl<'a> Hints<'a> {
    pub(super) fn of(&mut self, name: &'a str) -> NameHint {
        *self.0.entry(name).or_insert_with(|| hint(name))
    }
}

pub(super) fn hint(name: &str) -> NameHint {
    let words = words(name);
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    if WHOLE_NAMES.contains(&words.as_slice()) {
        return NameHint::Secret;
    }
    let words = without_copy_marks(&words);
    let Some((last, others)) = words.split_last() else {
        return NameHint::Unknown;
    };
    let last = *last;
    let before = others.last().copied().unwrap_or_default();
    let ends_with = |phrases: &[[&str; 2]]| phrases.contains(&[before, last]);
    let is_about_a_protected_value = others
        .iter()
        .any(|word| WORDS_OF_PROTECTED_VALUES.contains(word) || names_a_secret(word));
    if ends_with(&PUBLIC_PHRASES) && !is_about_a_protected_value {
        return NameHint::NotRandom;
    }
    let is_a_secret_key = matches!(last, "key" | "keys")
        && !before.is_empty()
        && !WORDS_BEFORE_A_KEY_THAT_IS_NOT_SECRET.contains(&before);
    let are_secret_tokens = last == "tokens" && WORDS_OF_PROTECTED_VALUES.contains(&before);
    let has_a_secret_word = words.iter().any(|word| names_a_secret(word));
    if ABOUT_A_SECRET.contains(&last) && has_a_secret_word {
        NameHint::Unknown
    } else if has_a_secret_word
        || SECRET_AT_THE_END.contains(&last)
        || ends_with(&SECRET_PHRASES)
        || is_a_secret_key
        || are_secret_tokens
    {
        NameHint::Secret
    } else if RANDOM_BUT_PUBLIC.contains(&last) {
        NameHint::NotRandom
    } else {
        NameHint::Unknown
    }
}

fn without_copy_marks<'a, 'b>(words: &'a [&'b str]) -> &'a [&'b str] {
    match words
        .iter()
        .rposition(|word| !COPIES_OF_A_NAME.contains(word))
    {
        Some(last) => &words[..=last],
        None => words,
    }
}

fn names_a_secret(word: &str) -> bool {
    SECRET_ANYWHERE.contains(&word) || ends_like_a_secret(word)
}

fn ends_like_a_secret(word: &str) -> bool {
    SECRET_ENDINGS_OF_ONE_WORD
        .iter()
        .any(|ending| word.ends_with(ending))
}

fn words(name: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut before: Option<char> = None;
    let mut characters = name.chars().peekable();
    while let Some(character) = characters.next() {
        let starts_a_word = character.is_uppercase()
            && before.is_some_and(|before| {
                !before.is_uppercase() || characters.peek().is_some_and(|next| next.is_lowercase())
            });
        if starts_a_word || !character.is_alphanumeric() {
            finish(&mut word, &mut words);
        }
        if character.is_alphanumeric() {
            word.extend(character.to_lowercase());
        }
        before = Some(character);
    }
    finish(&mut word, &mut words);
    words
}

fn finish(word: &mut String, words: &mut Vec<String>) {
    let word = std::mem::take(word);
    let without_number = word.trim_end_matches(|c: char| c.is_ascii_digit());
    if !without_number.is_empty() {
        words.push(without_number.to_owned());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_way_to_join_words_reads_the_same() {
        for name in [
            "my_api_key",
            "MY_API_KEY",
            "my-api-key",
            "myApiKey",
            "MyAPIKey",
            "my.api.key2",
            "MY_API_KEY_2",
        ] {
            assert_eq!(words(name), ["my", "api", "key"], "{name}");
        }
        assert!(words("_1_").is_empty());
    }
}
