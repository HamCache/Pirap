#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Challenge {
    pub scheme: String,
    pub token: Option<String>,
    values: Vec<(String, String)>,
}

impl Challenge {
    pub fn value(&self, name: &str) -> Option<&str> {
        let mut values = self.values.iter();
        values
            .find(|(known, _)| known.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

pub fn challenges(headers: &[(String, String)]) -> Vec<Challenge> {
    headers
        .iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case("www-authenticate"))
        .flat_map(|(_, value)| read(value))
        .collect()
}

fn read(text: &str) -> Vec<Challenge> {
    let mut found: Vec<Challenge> = Vec::new();
    let mut rest = text;
    loop {
        rest = rest.trim_start_matches(|letter: char| letter == ',' || letter.is_whitespace());
        let (word, after) = split_word(rest);
        if word.is_empty() {
            return found;
        }
        if let Some(value) = after.trim_start().strip_prefix('=') {
            let (value, after) = split_value(value.trim_start());
            if let Some(challenge) = found.last_mut() {
                challenge.values.push((word.to_owned(), value));
            }
            rest = after;
            continue;
        }
        let (token, after) = split_token(after);
        found.push(Challenge {
            scheme: word.to_owned(),
            token: token.map(str::to_owned),
            values: Vec::new(),
        });
        rest = after;
    }
}

fn split_word(text: &str) -> (&str, &str) {
    let end = text.find(|letter: char| letter.is_whitespace() || matches!(letter, ',' | '='));
    text.split_at(end.unwrap_or(text.len()))
}

fn split_value(text: &str) -> (String, &str) {
    let Some(inside) = text.strip_prefix('"') else {
        let end = text.find(|letter: char| letter == ',' || letter.is_whitespace());
        let (value, rest) = text.split_at(end.unwrap_or(text.len()));
        return (value.to_owned(), rest);
    };
    let mut value = String::new();
    let mut letters = inside.char_indices();
    while let Some((at, letter)) = letters.next() {
        match letter {
            '"' => return (value, &inside[at + 1..]),
            '\\' => value.extend(letters.next().map(|(_, escaped)| escaped)),
            _ => value.push(letter),
        }
    }
    (value, "")
}

fn split_token(text: &str) -> (Option<&str>, &str) {
    let start = text.trim_start();
    let end = start.find(|letter: char| {
        !(letter.is_ascii_alphanumeric() || matches!(letter, '-' | '.' | '_' | '~' | '+' | '/'))
    });
    let (letters, rest) = start.split_at(end.unwrap_or(start.len()));
    let padded = rest.trim_start_matches('=');
    let token = &start[..letters.len() + rest.len() - padded.len()];
    let ends_here = matches!(padded.trim_start().chars().next(), None | Some(','));
    if letters.is_empty() || !ends_here {
        return (None, text);
    }
    (Some(token), padded)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(value: &str) -> Vec<Challenge> {
        challenges(&[
            ("Date".to_owned(), "Digest realm=no".to_owned()),
            ("www-authenticate".to_owned(), value.to_owned()),
        ])
    }

    #[test]
    fn several_challenges_in_one_header_are_told_apart() {
        let found = of(
            "Negotiate, NTLM TlRMTVNTUAAC==, Basic realm=\"a, \\\"b\\\"\", Digest realm = \"r\" , nonce=n1,qop=\"auth,auth-int\", Bearer",
        );
        let schemes: Vec<&str> = found.iter().map(|one| one.scheme.as_str()).collect();
        assert_eq!(schemes, ["Negotiate", "NTLM", "Basic", "Digest", "Bearer"]);
        assert_eq!(found[0].token, None);
        assert_eq!(found[1].token.as_deref(), Some("TlRMTVNTUAAC=="));
        assert_eq!(found[2].value("realm"), Some("a, \"b\""));
        assert_eq!(found[3].value("Realm"), Some("r"));
        assert_eq!(found[3].value("nonce"), Some("n1"));
        assert_eq!(found[3].value("qop"), Some("auth,auth-int"));
    }

    #[test]
    fn a_broken_challenge_ends_without_a_panic() {
        for value in [
            "",
            ",,",
            "=",
            "= =",
            "Digest realm=\"ส้ม",
            "Digest a=\"\\",
            "é=\"é\"é",
            "\"",
            "x =",
        ] {
            let _ = of(value);
        }
        assert_eq!(of("Digest realm=\"open")[0].value("realm"), Some("open"));
    }
}
