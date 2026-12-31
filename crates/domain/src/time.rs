use serde::{Deserialize, Serialize};

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct Timestamp(i64);

impl Timestamp {
    const DAY_MS: i64 = 24 * 60 * 60 * 1000;

    pub const fn from_millis(millis: i64) -> Self {
        Self(millis)
    }

    pub const fn as_millis(self) -> i64 {
        self.0
    }

    pub const fn days_before(self, days: u32) -> Self {
        Self(
            self.0
                .saturating_sub((days as i64).saturating_mul(Self::DAY_MS)),
        )
    }
}
