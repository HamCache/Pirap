use std::borrow::Cow;
use std::num::NonZeroU32;

use pirap_application::ports::StoreError;
use pirap_domain::{DocKind, FormatVersion};
use serde::Deserialize;

use crate::yaml::{self, NotReadable};

pub type Upgrade = fn(DocKind, &str) -> Option<String>;

#[derive(Debug, Clone)]
pub struct Formats {
    upgrades: Vec<Upgrade>,
}

const UPGRADES: [Upgrade; FormatVersion::CURRENT.get() as usize - 1] = [];

impl Default for Formats {
    fn default() -> Self {
        Self::with_upgrades(UPGRADES)
    }
}

#[derive(Deserialize)]
struct FormatLine {
    #[serde(default)]
    pirap: Option<FormatVersion>,
}

impl Formats {
    pub fn with_upgrades(from_the_first: impl IntoIterator<Item = Upgrade>) -> Self {
        Self {
            upgrades: from_the_first.into_iter().collect(),
        }
    }

    pub(crate) fn upgraded<'a>(
        &self,
        file: &str,
        kind: DocKind,
        text: &'a str,
    ) -> Result<Cow<'a, str>, StoreError> {
        let written = version_of(text).map_err(|error| unreadable(file, error))?;
        let done = usize::try_from(written.get() - 1).unwrap_or(usize::MAX);
        let steps = self
            .upgrades
            .get(done..)
            .ok_or_else(|| newer(file, written))?;
        steps
            .iter()
            .try_fold(Cow::Borrowed(text), |text, upgrade| {
                upgrade(kind, &text).map(Cow::Owned)
            })
            .ok_or_else(|| unreadable(file, NotReadable { line: None }))
    }

    pub(crate) fn refuse_newer(&self, file: &str, bytes: &[u8]) -> Result<(), StoreError> {
        let written = yaml::text(bytes).and_then(version_of);
        match written {
            Ok(written) if usize::try_from(written.get()).is_ok_and(|n| n <= self.newest()) => {
                Ok(())
            }
            Ok(written) => Err(newer(file, written)),
            Err(_) => Ok(()),
        }
    }

    fn newest(&self) -> usize {
        self.upgrades.len() + 1
    }
}

pub(crate) fn version_of(text: &str) -> Result<FormatVersion, NotReadable> {
    if let Some(version) = version_on_the_first_line(text) {
        return Ok(version);
    }
    let line: FormatLine = yaml::read(text)?;
    Ok(line.pirap.unwrap_or(FormatVersion::new(NonZeroU32::MIN)))
}

fn version_on_the_first_line(text: &str) -> Option<FormatVersion> {
    let (digits, rest) = text.strip_prefix("pirap: ")?.split_once('\n')?;
    let is_plain = digits.bytes().all(|byte| byte.is_ascii_digit()) && !digits.starts_with('0');
    let goes_on = rest.starts_with(char::is_whitespace);
    if !is_plain || goes_on {
        return None;
    }
    digits.parse().ok().map(FormatVersion::new)
}

fn newer(file: &str, needed: FormatVersion) -> StoreError {
    StoreError::NewerFormat {
        file: file.to_owned(),
        needed,
    }
}

pub(crate) fn unreadable(file: &str, error: NotReadable) -> StoreError {
    StoreError::Parse {
        file: file.to_owned(),
        line: error.line,
    }
}

pub(crate) fn current_text<'a>(file: &str, bytes: &'a [u8]) -> Result<&'a str, StoreError> {
    let text = yaml::text(bytes).map_err(|error| unreadable(file, error))?;
    let written = version_of(text).map_err(|error| unreadable(file, error))?;
    if written.is_readable() {
        Ok(text)
    } else {
        Err(newer(file, written))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_line_gives_the_version_only_when_yaml_would_read_the_same() {
        let first = |text| version_on_the_first_line(text).map(FormatVersion::get);
        assert_eq!(first("pirap: 1\nvariables:\n- name: a\n"), Some(1));
        assert_eq!(first("pirap: 12\n"), Some(12));
        for unusual in [
            "pirap: 1\n  2\n",
            "pirap: 1\n\n  2\n",
            "pirap: 01\n",
            "pirap: 0\n",
            "pirap: +1\n",
            "pirap: \n",
            "pirap: 1 # new\n",
            "pirap: 1",
            " pirap: 1\n",
            "name: a\npirap: 1\n",
            "pirap: 99999999999\n",
        ] {
            assert_eq!(first(unusual), None, "{unusual}");
        }
        assert_eq!(
            version_of("name: a\npirap: 2\n").map(FormatVersion::get),
            Ok(2)
        );
    }
}
