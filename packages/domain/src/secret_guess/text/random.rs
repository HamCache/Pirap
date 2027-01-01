use std::ops::Range;

const SHORTEST_WITH_THREE_KINDS: usize = 20;
const SHORTEST_WITH_TWO_KINDS: usize = 24;
const SHORTEST_HEX: usize = 32;
const UUID_LENGTH: usize = 36;
const LONGEST_PADDING: usize = 2;
const ULID_LENGTH: usize = 26;

pub(super) fn find(text: &str) -> impl Iterator<Item = Range<usize>> {
    runs(text).flat_map(|run| random_pieces(text, run))
}

pub(super) fn is_random(piece: &str) -> bool {
    let piece = piece.trim_end_matches('=');
    let bytes = piece.as_bytes();
    if bytes.len() < SHORTEST_WITH_THREE_KINDS || has_uuid(bytes) || is_ulid(bytes) {
        return false;
    }
    let kinds = Kinds::of(bytes);
    if kinds.digits == 0 || kinds.lower + kinds.upper == 0 || is_public(piece) {
        return false;
    }
    let is_hex = bytes.iter().all(u8::is_ascii_hexdigit) && (kinds.lower == 0 || kinds.upper == 0);
    if is_hex {
        return bytes.len() >= SHORTEST_HEX && bits_per_character(bytes) >= 3.0;
    }
    let has_all_kinds = kinds.lower > 0 && kinds.upper > 0;
    let is_long_enough = has_all_kinds || bytes.len() >= SHORTEST_WITH_TWO_KINDS;
    let reads_like_words = has_all_kinds && kinds.capital_pairs == 0 && kinds.digits < 4;
    is_long_enough
        && !reads_like_words
        && kinds.changes * 5 >= bytes.len()
        && bits_per_character(bytes) >= 3.5
}

fn runs(text: &str) -> impl Iterator<Item = Range<usize>> {
    let belongs =
        |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'+' | b'/');
    let bytes = text.as_bytes();
    let mut from = 0;
    std::iter::from_fn(move || {
        let start = from + bytes[from..].iter().position(|byte| belongs(*byte))?;
        let length = bytes[start..]
            .iter()
            .position(|byte| !belongs(*byte))
            .unwrap_or(bytes.len() - start);
        let padding = bytes[start + length..]
            .iter()
            .take(LONGEST_PADDING)
            .take_while(|byte| **byte == b'=')
            .count();
        from = start + length + padding;
        Some(start..from)
    })
}

fn random_pieces(text: &str, run: Range<usize>) -> Vec<Range<usize>> {
    if run.len() < SHORTEST_WITH_THREE_KINDS || is_marked_as_public(&text[..run.start]) {
        return Vec::new();
    }
    let whole = &text[run.clone()];
    let has_a_plain_word = whole
        .split('/')
        .any(|piece| piece.len() > 3 && piece.bytes().all(|byte| byte.is_ascii_lowercase()));
    let may_be_a_path = whole.starts_with('/') && run.len() < text.len();
    if !may_be_a_path && !has_a_plain_word && !whole.contains("//") && is_random(whole) {
        return vec![run];
    }
    let mut start = run.start;
    let mut found = Vec::new();
    for piece in whole.split('/') {
        let end = start + piece.len();
        if is_random(piece) {
            found.push(start..end);
        }
        start = end + 1;
    }
    found
}

fn is_marked_as_public(before: &str) -> bool {
    ["base64,", "sha256:", "sha384:", "sha512:", "sha1:", "md5:"]
        .iter()
        .any(|mark| before.ends_with(mark))
}

fn is_public(piece: &str) -> bool {
    [
        "pk_live_",
        "pk_test_",
        "sha256-",
        "sha384-",
        "sha512-",
        "AAAAB3Nza",
        "AAAAC3Nza",
        "AAAAE2Vj",
    ]
    .iter()
    .any(|start| piece.starts_with(start))
}

fn is_ulid(bytes: &[u8]) -> bool {
    bytes.len() == ULID_LENGTH
        && bytes[0] == b'0'
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit())
}

fn has_uuid(bytes: &[u8]) -> bool {
    bytes.windows(UUID_LENGTH).any(|window| {
        window.iter().enumerate().all(|(index, byte)| match index {
            8 | 13 | 18 | 23 => *byte == b'-',
            _ => byte.is_ascii_hexdigit(),
        })
    })
}

#[derive(Default)]
struct Kinds {
    lower: usize,
    upper: usize,
    digits: usize,
    changes: usize,
    capital_pairs: usize,
}

impl Kinds {
    fn of(bytes: &[u8]) -> Self {
        let mut kinds = Self::default();
        let mut before = None;
        for byte in bytes {
            let kind = match byte {
                b'a'..=b'z' => {
                    kinds.lower += 1;
                    'a'
                }
                b'A'..=b'Z' => {
                    kinds.upper += 1;
                    'A'
                }
                b'0'..=b'9' => {
                    kinds.digits += 1;
                    '0'
                }
                _ => continue,
            };
            if before.is_some_and(|before| before != kind) {
                kinds.changes += 1;
            }
            if before == Some('A') && kind == 'A' {
                kinds.capital_pairs += 1;
            }
            before = Some(kind);
        }
        kinds
    }
}

fn bits_per_character(bytes: &[u8]) -> f64 {
    let mut counts = [0_u32; 256];
    for byte in bytes {
        counts[usize::from(*byte)] += 1;
    }
    let total = bytes.len() as f64;
    counts
        .into_iter()
        .filter(|count| *count > 0)
        .map(|count| {
            let share = f64::from(count) / total;
            -share * share.log2()
        })
        .sum()
}
