use crate::time::Timestamp;

const LETTERS_AND_DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
const NUMBERS: u64 = 1001;
const MILLIS_OF_A_DAY: i64 = 24 * 60 * 60 * 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DynamicVariable {
    Uuid,
    Seconds,
    IsoTime,
    Number,
    Boolean,
    LetterOrDigit,
}

impl DynamicVariable {
    pub const NAMES: [&str; 7] = [
        "$guid",
        "$randomUUID",
        "$timestamp",
        "$isoTimestamp",
        "$randomInt",
        "$randomBoolean",
        "$randomAlphaNumeric",
    ];

    pub fn named(name: &str) -> Option<Self> {
        Some(match name {
            "$guid" | "$randomUUID" => Self::Uuid,
            "$timestamp" => Self::Seconds,
            "$isoTimestamp" => Self::IsoTime,
            "$randomInt" => Self::Number,
            "$randomBoolean" => Self::Boolean,
            "$randomAlphaNumeric" => Self::LetterOrDigit,
            _ => return None,
        })
    }

    pub fn value(self, now: Timestamp, random: &[u8; 32]) -> String {
        match self {
            Self::Uuid => uuid(random),
            Self::Seconds => now.as_millis().div_euclid(1000).to_string(),
            Self::IsoTime => iso_time(now),
            Self::Number => (number_in(random) % NUMBERS).to_string(),
            Self::Boolean => (number_in(random) % 2 == 1).to_string(),
            Self::LetterOrDigit => {
                let count = LETTERS_AND_DIGITS.len() as u64;
                let at = usize::try_from(number_in(random) % count).unwrap_or_default();
                char::from(LETTERS_AND_DIGITS[at]).to_string()
            }
        }
    }
}

fn number_in(random: &[u8; 32]) -> u64 {
    let eight = random.iter().take(8);
    eight.fold(0, |number, byte| number << 8 | u64::from(*byte))
}

fn uuid(random: &[u8; 32]) -> String {
    let mut bytes = [0; 16];
    bytes.copy_from_slice(&random[..16]);
    bytes[6] = bytes[6] & 0x0f | 0x40;
    bytes[8] = bytes[8] & 0x3f | 0x80;
    let digits: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    let parts = [
        &digits[..8],
        &digits[8..12],
        &digits[12..16],
        &digits[16..20],
        &digits[20..],
    ];
    parts.join("-")
}

fn iso_time(now: Timestamp) -> String {
    let millis = now.as_millis();
    let (day, rest) = (
        millis.div_euclid(MILLIS_OF_A_DAY),
        millis.rem_euclid(MILLIS_OF_A_DAY),
    );
    let (year, month, day) = date_of(day);
    let (seconds, millis) = (rest / 1000, rest % 1000);
    let (hour, minute, second) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{millis:03}Z")
}

fn date_of(days_since_1970: i64) -> (i64, i64, i64) {
    const DAYS_OF_400_YEARS: i64 = 146_097;
    const FROM_MARCH_OF_YEAR_0_TO_1970: i64 = 719_468;

    let days = days_since_1970 + FROM_MARCH_OF_YEAR_0_TO_1970;
    let era = days.div_euclid(DAYS_OF_400_YEARS);
    let day_of_era = days.rem_euclid(DAYS_OF_400_YEARS);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_from_march = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_from_march + 2) / 5 + 1;
    let month = if month_from_march < 10 {
        month_from_march + 3
    } else {
        month_from_march - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value(name: &str, now: i64, random: [u8; 32]) -> String {
        let variable = DynamicVariable::named(name).unwrap();
        variable.value(Timestamp::from_millis(now), &random)
    }

    #[test]
    fn every_listed_name_has_a_value() {
        for name in DynamicVariable::NAMES {
            assert!(DynamicVariable::named(name).is_some(), "{name}");
        }
    }

    #[test]
    fn a_uuid_is_one_of_version_4() {
        for name in ["$guid", "$randomUUID"] {
            let uuid = value(name, 0, [0xff; 32]);
            assert_eq!(uuid, "ffffffff-ffff-4fff-bfff-ffffffffffff");
        }
    }

    #[test]
    fn the_time_is_written_as_seconds_and_as_iso() {
        for (millis, seconds, iso) in [
            (0, "0", "1970-01-01T00:00:00.000Z"),
            (951_827_696_789, "951827696", "2000-02-29T12:34:56.789Z"),
            (1_798_761_599_999, "1798761599", "2026-12-31T23:59:59.999Z"),
            (4_107_542_400_000, "4107542400", "2100-03-01T00:00:00.000Z"),
            (-1, "-1", "1969-12-31T23:59:59.999Z"),
        ] {
            assert_eq!(value("$timestamp", millis, [0; 32]), seconds);
            assert_eq!(value("$isoTimestamp", millis, [0; 32]), iso);
        }
    }

    #[test]
    fn random_values_stay_in_their_range() {
        for byte in 0..=255 {
            let number: u64 = value("$randomInt", 0, [byte; 32]).parse().unwrap();
            assert!(number <= 1000);
            let one = value("$randomAlphaNumeric", 0, [byte; 32]);
            assert!(one.len() == 1 && one.bytes().all(|byte| byte.is_ascii_alphanumeric()));
        }
        assert_eq!(value("$randomBoolean", 0, [0; 32]), "false");
        assert_eq!(value("$randomBoolean", 0, [1; 32]), "true");
    }

    #[test]
    fn another_name_is_no_dynamic_variable() {
        for name in ["guid", "$GUID", "$randomEmail", "$", ""] {
            assert_eq!(DynamicVariable::named(name), None, "{name}");
        }
    }
}
