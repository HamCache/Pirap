#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NameHint {
    Secret,
    NotRandom,
    Unknown,
}

const SECRET_ANYWHERE: [&str; 11] = [
    "password",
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
const TOKENS_THAT_ARE_NOT_SECRET: [&str; 6] = [
    "continuation",
    "cursor",
    "next",
    "page",
    "pagination",
    "sync",
];
const PUBLIC_KEYS: [&str; 3] = ["public", "publishable", "site"];
const KEYS_THAT_ARE_NOT_SECRET: [&str; 18] = [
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
const RANDOM_BUT_PUBLIC: [&str; 21] = [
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
    "uid",
    "uuid",
];

pub(super) fn hint(name: &str) -> NameHint {
    let words = words(name);
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let has = |list: &[&str]| words.iter().any(|word| list.contains(word));
    if WHOLE_NAMES.contains(&words.as_slice()) {
        return NameHint::Secret;
    }
    let Some(last) = last_word_with_meaning(&words) else {
        return NameHint::Unknown;
    };
    let is_a_key = matches!(last, "key" | "keys") && words.len() > 1;
    if (last == "token" && has(&TOKENS_THAT_ARE_NOT_SECRET)) || (is_a_key && has(&PUBLIC_KEYS)) {
        return NameHint::NotRandom;
    }
    let names_a_secret = has(&SECRET_ANYWHERE)
        || words.iter().any(|word| ends_like_a_secret(word))
        || SECRET_AT_THE_END.contains(&last)
        || (is_a_key && !has(&KEYS_THAT_ARE_NOT_SECRET));
    if names_a_secret && !ABOUT_A_SECRET.contains(&last) {
        NameHint::Secret
    } else if RANDOM_BUT_PUBLIC.contains(&last) {
        NameHint::NotRandom
    } else {
        NameHint::Unknown
    }
}

fn last_word_with_meaning<'a>(words: &[&'a str]) -> Option<&'a str> {
    words
        .iter()
        .rev()
        .find(|word| !COPIES_OF_A_NAME.contains(word))
        .or(words.last())
        .copied()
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
