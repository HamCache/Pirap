use std::fmt::Write;

use openssl::base64::{decode_block, encode_block};

pub fn hex(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(text, "{byte:02x}");
    }
    text
}

pub fn base64(bytes: &[u8]) -> String {
    encode_block(bytes)
}

pub fn base64_url(bytes: &[u8]) -> String {
    let text = encode_block(bytes).replace('+', "-").replace('/', "_");
    text.trim_end_matches('=').to_owned()
}

pub fn from_base64(text: &str) -> Option<Vec<u8>> {
    let mut plain: String = text
        .trim_end()
        .trim_end_matches('=')
        .chars()
        .filter(|letter| !letter.is_ascii_whitespace())
        .map(|letter| match letter {
            '-' => '+',
            '_' => '/',
            other => other,
        })
        .collect();
    let is_known = |letter: char| letter.is_ascii_alphanumeric() || matches!(letter, '+' | '/');
    if !plain.chars().all(is_known) {
        return None;
    }
    if plain.len() % 4 == 1 {
        return None;
    }
    while !plain.len().is_multiple_of(4) {
        plain.push('=');
    }
    decode_block(&plain).ok()
}

pub fn percent(text: impl AsRef<[u8]>) -> String {
    percent_except(text, "")
}

pub fn percent_except(text: impl AsRef<[u8]>, kept: &str) -> String {
    let bytes = text.as_ref();
    let mut encoded = String::with_capacity(bytes.len());
    for &byte in bytes {
        let letter = char::from(byte);
        if letter.is_ascii_alphanumeric() || "-._~".contains(letter) || kept.contains(letter) {
            encoded.push(letter);
        } else {
            let _ = write!(encoded, "%{byte:02X}");
        }
    }
    encoded
}

pub fn from_percent(text: impl AsRef<[u8]>) -> Vec<u8> {
    let mut rest = text.as_ref();
    let mut plain = Vec::with_capacity(rest.len());
    while let Some((&first, after)) = rest.split_first() {
        let code = match rest {
            [b'%', high, low, ..] => digit(*high).zip(digit(*low)),
            _ => None,
        };
        if let Some((high, low)) = code {
            plain.push(high << 4 | low);
            rest = &rest[3..];
        } else {
            plain.push(first);
            rest = after;
        }
    }
    plain
}

fn digit(letter: u8) -> Option<u8> {
    let value = char::from(letter).to_digit(16)?;
    u8::try_from(value).ok()
}

pub type Pairs = Vec<(Vec<u8>, Vec<u8>)>;

pub fn form_pairs(text: impl AsRef<[u8]>) -> Pairs {
    let plain = |part: &[u8]| {
        let spaced: Vec<u8> = part
            .iter()
            .map(|&byte| if byte == b'+' { b' ' } else { byte })
            .collect();
        from_percent(spaced)
    };
    text.as_ref()
        .split(|&byte| byte == b'&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let mut parts = pair.splitn(2, |&byte| byte == b'=');
            let mut next = || plain(parts.next().unwrap_or_default());
            (next(), next())
        })
        .collect()
}

pub fn encoded_pairs(pairs: &Pairs) -> String {
    let mut pairs: Vec<(String, String)> = pairs
        .iter()
        .map(|(name, value)| (percent(name), percent(value)))
        .collect();
    pairs.sort();
    let pairs: Vec<String> = pairs
        .into_iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    pairs.join("&")
}

pub fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

pub fn single_spaces(text: &str) -> String {
    text.split_ascii_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_is_read_in_both_alphabets_with_or_without_padding() {
        for text in ["-_8", "+/8=", "-_8=", " +/\n8"] {
            assert_eq!(from_base64(text), Some(vec![0xfb, 0xff]), "{text}");
        }
        assert_eq!(from_base64(""), Some(Vec::new()));
        for text in ["a", "a*bc", "ab=c"] {
            assert_eq!(from_base64(text), None, "{text}");
        }
        assert_eq!(base64_url(&[0xfb, 0xff]), "-_8");
    }

    #[test]
    fn percent_encoding_reads_back_and_leaves_a_broken_code_alone() {
        let text = "a b/ส้ม~100%";
        assert_eq!(from_percent(percent(text)), text.as_bytes());
        for text in ["%4x%2", "%+1é", "%é1", "%"] {
            assert_eq!(from_percent(text), text.as_bytes());
        }
        assert_eq!(from_percent("caf%E9%2f"), b"caf\xe9/");
        assert_eq!(percent(b"caf\xe9"), "caf%E9");
        let wanted = [("a", "1 2"), ("b", ""), ("c", "+="), ("", "")];
        assert_eq!(
            form_pairs("a=1+2&b&c=%2B=&&="),
            wanted.map(|(name, value)| (name.into(), value.into()))
        );
    }
}
