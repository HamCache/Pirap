use std::num::NonZeroU32;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct FormatVersion(NonZeroU32);

impl FormatVersion {
    pub const KEY: &'static str = "pirap";
    pub const CURRENT: Self = Self(NonZeroU32::MIN);

    pub const fn new(number: NonZeroU32) -> Self {
        Self(number)
    }

    pub const fn get(self) -> u32 {
        self.0.get()
    }

    pub fn is_readable(self) -> bool {
        self <= Self::CURRENT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_newer_format_is_unreadable() {
        assert!(FormatVersion::CURRENT.is_readable());
        let newer = FormatVersion::new(NonZeroU32::new(2).unwrap());
        assert!(!newer.is_readable());
        assert!(serde_json::from_str::<FormatVersion>("0").is_err());
    }
}
