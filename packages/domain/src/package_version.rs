use std::fmt;
use std::str::FromStr;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("a version is three numbers, such as 1.2.3")]
pub struct VersionError;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Stage {
    Number(u64),
    Text(String),
    Released,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PackageVersion {
    numbers: [u64; 3],
    stages: Vec<Stage>,
}

impl PackageVersion {
    fn released(numbers: [u64; 3]) -> Self {
        Self {
            numbers,
            stages: vec![Stage::Released],
        }
    }

    pub fn is_released(&self) -> bool {
        self.stages == [Stage::Released]
    }
}

fn number(text: &str) -> Option<u64> {
    let is_plain = !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let has_a_useless_zero = text.len() > 1 && text.starts_with('0');
    (is_plain && !has_a_useless_zero)
        .then(|| text.parse().ok())
        .flatten()
}

fn stage(text: &str) -> Option<Stage> {
    if text.bytes().all(|byte| byte.is_ascii_digit()) {
        return number(text).map(Stage::Number);
    }
    let is_plain = text
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-');
    is_plain.then(|| Stage::Text(text.to_owned()))
}

fn stages(text: Option<&str>) -> Option<Vec<Stage>> {
    match text {
        None => Some(vec![Stage::Released]),
        Some(text) => text.split('.').map(stage).collect(),
    }
}

fn apart_from_its_stage(text: &str) -> (&str, Option<&str>) {
    text.split_once('-')
        .map_or((text, None), |(numbers, stage)| (numbers, Some(stage)))
}

impl FromStr for PackageVersion {
    type Err = VersionError;

    fn from_str(text: &str) -> Result<Self, VersionError> {
        let (numbers, rest) = apart_from_its_stage(text);
        let numbers: Option<Vec<u64>> = numbers.split('.').map(number).collect();
        let numbers = numbers.and_then(|numbers| numbers.try_into().ok());
        Ok(Self {
            numbers: numbers.ok_or(VersionError)?,
            stages: stages(rest).ok_or(VersionError)?,
        })
    }
}

impl fmt::Display for PackageVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [major, minor, patch] = self.numbers;
        write!(f, "{major}.{minor}.{patch}")?;
        for (at, stage) in self.stages.iter().enumerate() {
            let mark = if at == 0 { '-' } else { '.' };
            match stage {
                Stage::Number(number) => write!(f, "{mark}{number}")?,
                Stage::Text(text) => write!(f, "{mark}{text}")?,
                Stage::Released => {}
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    AtLeast,
    Above,
    Exactly,
    AtMost,
    Below,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Bound {
    side: Side,
    version: PackageVersion,
}

impl Bound {
    fn new(side: Side, version: PackageVersion) -> Self {
        Self { side, version }
    }

    fn lets(&self, version: &PackageVersion) -> bool {
        match self.side {
            Side::AtLeast => *version >= self.version,
            Side::Above => *version > self.version,
            Side::Exactly => *version == self.version,
            Side::AtMost => *version <= self.version,
            Side::Below => *version < self.version,
        }
    }

    fn names_an_early_one_of(&self, version: &PackageVersion) -> bool {
        !self.version.is_released() && self.version.numbers == version.numbers
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersionRange(Vec<Vec<Bound>>);

impl VersionRange {
    pub fn holds(&self, version: &PackageVersion) -> bool {
        self.0.iter().any(|bounds| {
            let may_be_early = || bounds.iter().any(|one| one.names_an_early_one_of(version));
            bounds.iter().all(|bound| bound.lets(version))
                && (version.is_released() || may_be_early())
        })
    }
}

impl FromStr for VersionRange {
    type Err = VersionError;

    fn from_str(text: &str) -> Result<Self, VersionError> {
        let choices = text.split("||").map(bounds);
        choices.collect::<Option<_>>().map(Self).ok_or(VersionError)
    }
}

enum Typed {
    Any,
    Major(u64),
    Minor(u64, u64),
    Whole(PackageVersion),
}

impl Typed {
    fn read(text: &str) -> Option<Self> {
        let text = text.trim_start_matches(['v', '=']);
        let text = text.split_once('+').map_or(text, |(version, _)| version);
        let (numbers, _) = apart_from_its_stage(text);
        let mut known = Vec::new();
        let parts: Vec<&str> = numbers.split('.').collect();
        if parts.len() > 3 {
            return None;
        }
        for part in &parts {
            if matches!(*part, "" | "x" | "X" | "*") {
                break;
            }
            known.push(number(part)?);
        }
        match known[..] {
            [] => Some(Self::Any),
            [major] => Some(Self::Major(major)),
            [major, minor] => Some(Self::Minor(major, minor)),
            _ => text.parse().ok().map(Self::Whole),
        }
    }

    fn lowest(&self) -> PackageVersion {
        match self {
            Self::Any => PackageVersion::released([0, 0, 0]),
            Self::Major(major) => PackageVersion::released([*major, 0, 0]),
            Self::Minor(major, minor) => PackageVersion::released([*major, *minor, 0]),
            Self::Whole(version) => version.clone(),
        }
    }

    fn first_after(&self) -> Option<PackageVersion> {
        match self {
            Self::Any | Self::Whole(_) => None,
            Self::Major(major) => Some(next_major(*major)),
            Self::Minor(major, minor) => Some(next_minor(*major, *minor)),
        }
    }
}

fn next_major(major: u64) -> PackageVersion {
    PackageVersion::released([major.saturating_add(1), 0, 0])
}

fn next_minor(major: u64, minor: u64) -> PackageVersion {
    PackageVersion::released([major, minor.saturating_add(1), 0])
}

fn first_that_may_break(typed: &Typed) -> Option<PackageVersion> {
    match typed {
        Typed::Any => None,
        Typed::Major(major) => Some(next_major(*major)),
        Typed::Minor(0, minor) => Some(next_minor(0, *minor)),
        Typed::Minor(major, _) => Some(next_major(*major)),
        Typed::Whole(version) => Some(match version.numbers {
            [0, 0, patch] => PackageVersion::released([0, 0, patch.saturating_add(1)]),
            [0, minor, _] => next_minor(0, minor),
            [major, ..] => next_major(major),
        }),
    }
}

fn first_of_the_next_minor(typed: &Typed) -> Option<PackageVersion> {
    match typed {
        Typed::Any => None,
        Typed::Major(major) => Some(next_major(*major)),
        Typed::Minor(major, minor) => Some(next_minor(*major, *minor)),
        Typed::Whole(version) => Some(next_minor(version.numbers[0], version.numbers[1])),
    }
}

fn from_up_to(typed: &Typed, end: Option<PackageVersion>) -> Vec<Bound> {
    let end = end.map(|end| Bound::new(Side::Below, end));
    let start = Bound::new(Side::AtLeast, typed.lowest());
    [Some(start), end].into_iter().flatten().collect()
}

const SIGNS: [&str; 8] = ["^", "~>", "~", ">=", "<=", ">", "<", "="];

fn of_one_word(word: &str) -> Option<Vec<Bound>> {
    let sign = SIGNS.into_iter().find(|sign| word.starts_with(sign));
    let sign = sign.unwrap_or_default();
    let typed = Typed::read(&word[sign.len()..])?;
    let lowest = typed.lowest();
    let after = typed.first_after();
    Some(match sign {
        "^" => from_up_to(&typed, first_that_may_break(&typed)),
        "~" | "~>" => from_up_to(&typed, first_of_the_next_minor(&typed)),
        ">=" => vec![Bound::new(Side::AtLeast, lowest)],
        "<" => vec![Bound::new(Side::Below, lowest)],
        "<=" => vec![at_most(&typed)],
        ">" => vec![match (&typed, after) {
            (Typed::Any, _) => Bound::new(Side::Below, lowest),
            (_, Some(after)) => Bound::new(Side::AtLeast, after),
            (_, None) => Bound::new(Side::Above, lowest),
        }],
        _ => match &typed {
            Typed::Whole(version) => vec![Bound::new(Side::Exactly, version.clone())],
            Typed::Any | Typed::Major(_) | Typed::Minor(..) => from_up_to(&typed, after),
        },
    })
}

fn at_most(typed: &Typed) -> Bound {
    match (typed, typed.first_after()) {
        (Typed::Any, _) => Bound::new(Side::AtLeast, typed.lowest()),
        (_, Some(after)) => Bound::new(Side::Below, after),
        (_, None) => Bound::new(Side::AtMost, typed.lowest()),
    }
}

fn bounds(text: &str) -> Option<Vec<Bound>> {
    if let Some((from, to)) = text.split_once(" - ") {
        let from = Typed::read(from.trim())?;
        let to = Typed::read(to.trim())?;
        return Some(vec![Bound::new(Side::AtLeast, from.lowest()), at_most(&to)]);
    }
    let words = words(text);
    if words.is_empty() {
        return of_one_word("*");
    }
    let bounds: Option<Vec<_>> = words.iter().map(|word| of_one_word(word)).collect();
    bounds.map(|bounds| bounds.concat())
}

fn words(text: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    for word in text.split([' ', ',']).filter(|word| !word.is_empty()) {
        match words.last_mut() {
            Some(sign) if SIGNS.contains(&sign.as_str()) => sign.push_str(word),
            Some(_) | None => words.push(word.to_owned()),
        }
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(text: &str) -> PackageVersion {
        text.parse().unwrap()
    }

    #[test]
    fn a_version_is_three_numbers_and_maybe_a_stage() {
        for text in ["0.0.0", "1.2.3", "10.20.30", "1.0.0-beta.1", "1.0.0-rc-2.x"] {
            assert_eq!(version(text).to_string(), text);
        }
        for wrong in [
            "",
            "1",
            "1.2",
            "1.2.3.4",
            "01.2.3",
            "1.2.x",
            "^1.2.3",
            "1.2.3-",
            "1.2.3-01",
            "1.2.3+a",
            "v1.2.3",
            " 1.2.3",
            "latest",
            "1.2.-3",
            "99999999999999999999.0.0",
        ] {
            assert_eq!(
                wrong.parse::<PackageVersion>(),
                Err(VersionError),
                "{wrong}"
            );
        }
    }

    #[test]
    fn versions_are_in_the_order_of_their_releases() {
        let in_order = [
            "1.0.0-1",
            "1.0.0-alpha",
            "1.0.0-alpha.1",
            "1.0.0-alpha.beta",
            "1.0.0-beta.2",
            "1.0.0-beta.11",
            "1.0.0",
            "1.0.1",
            "1.2.0",
            "1.10.0",
            "2.0.0",
        ];
        let mut sorted = in_order.map(version);
        sorted.reverse();
        sorted.sort();
        assert_eq!(sorted.map(|one| one.to_string()), in_order);
    }

    #[test]
    fn a_range_of_npm_holds_what_npm_says() {
        for (range, inside, outside) in [
            ("^1.2.3", "1.2.3 1.9.0", "1.2.2 2.0.0 1.3.0-beta 2.0.0-a"),
            ("^0.2.3", "0.2.3 0.2.9", "0.3.0 0.2.2"),
            ("^0.0.3", "0.0.3", "0.0.4"),
            ("^0.0", "0.0.0 0.0.9", "0.1.0"),
            ("^1", "1.0.0 1.9.9", "0.9.9 2.0.0"),
            ("~1.2.3", "1.2.3 1.2.9", "1.3.0 1.2.2"),
            ("~> 1.2", "1.2.0 1.2.9", "1.3.0"),
            ("~1", "1.0.0 1.9.0", "2.0.0"),
            ("1.2.3", "1.2.3", "1.2.4"),
            ("=1.2.3", "1.2.3", "1.2.4"),
            ("v1.2.3", "1.2.3", "1.2.4"),
            ("1.x", "1.0.0 1.5.0", "2.0.0 0.9.0"),
            ("1.2.*", "1.2.0 1.2.8", "1.3.0"),
            ("*", "0.0.0 9.9.9", "1.0.0-beta"),
            ("", "0.0.0 9.9.9", "1.0.0-beta"),
            (">=1.2 <3", "1.2.0 2.9.9", "1.1.9 3.0.0 3.0.0-a"),
            (">= 1.2.0 < 1.4.0", "1.2.0 1.3.9", "1.4.0"),
            (">1", "2.0.0", "1.9.9"),
            (">1.2", "1.3.0", "1.2.9"),
            (">1.2.3", "1.2.4", "1.2.3"),
            ("<=1", "1.9.9", "2.0.0"),
            ("<=1.2.3", "1.2.3", "1.2.4"),
            ("1.2.3 - 2.3", "1.2.3 2.3.9", "1.2.2 2.4.0"),
            ("^6 || ^7 || ^8", "6.0.0 7.5.0 8.1.0", "5.0.0 9.0.0"),
            (
                "^1.0.0-beta.2",
                "1.0.0-beta.3 1.0.0",
                "1.0.0-beta.1 1.1.0-a",
            ),
            (">*", "", "0.0.0 1.0.0"),
        ] {
            let held: VersionRange = range.parse().unwrap();
            for one in inside.split_whitespace() {
                assert!(held.holds(&version(one)), "{range} holds {one}");
            }
            for one in outside.split_whitespace() {
                assert!(!held.holds(&version(one)), "{range} does not hold {one}");
            }
        }
    }

    #[test]
    fn what_is_not_a_range_is_told_apart() {
        for wrong in [
            "latest",
            "git+https://a.test/x.git",
            "file:../x",
            "workspace:^1",
            "1.2.3.4",
            "^1.2.3-",
            "http://a.test/x.tgz",
        ] {
            assert_eq!(wrong.parse::<VersionRange>(), Err(VersionError), "{wrong}");
        }
    }
}
