use crate::time::Timestamp;

const MONTHS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];

pub(super) fn read(text: &str) -> Option<Timestamp> {
    let is_part_of_a_word = |c: char| c.is_ascii_alphanumeric() || c == ':' || !c.is_ascii();
    let (mut time, mut day, mut month, mut year) = (None, None, None, None);
    for word in text.split(|c| !is_part_of_a_word(c)) {
        if word.is_empty() {
            continue;
        }
        if time.is_none()
            && let Some(found) = time_in(word)
        {
            time = Some(found);
        } else if day.is_none()
            && let Some(found) = number_in(word, 1, 2)
        {
            day = Some(found);
        } else if month.is_none()
            && let Some(found) = month_in(word)
        {
            month = Some(found);
        } else if year.is_none()
            && let Some(found) = number_in(word, 2, 4)
        {
            year = Some(found);
        }
    }
    let ((hour, minute, second), day, month) = (time?, day?, month?);
    let year = match year? {
        short @ 70..=99 => short + 1900,
        short @ 0..=69 => short + 2000,
        long => long,
    };
    let is_real = (1..=days_in(year, month)).contains(&day)
        && year >= 1601
        && hour <= 23
        && minute <= 59
        && second <= 59;
    let days = days_since_1970(year, month, day);
    let seconds = ((days * 24 + hour) * 60 + minute) * 60 + second;
    is_real.then(|| Timestamp::from_millis(seconds * 1000))
}

fn number_in(word: &str, fewest: usize, most: usize) -> Option<i64> {
    let digits = word.bytes().take_while(u8::is_ascii_digit).count();
    let is_followed_by_a_digit = digits > most;
    if digits < fewest || is_followed_by_a_digit {
        return None;
    }
    word[..digits].parse().ok()
}

fn time_in(word: &str) -> Option<(i64, i64, i64)> {
    let mut parts = word.splitn(3, ':');
    let mut whole = || {
        let part = parts.next()?;
        let is_whole = part.bytes().all(|byte| byte.is_ascii_digit());
        number_in(part, 1, 2).filter(|_| is_whole)
    };
    let (hour, minute) = (whole()?, whole()?);
    Some((hour, minute, number_in(parts.next()?, 1, 2)?))
}

fn month_in(word: &str) -> Option<i64> {
    let start = word.get(..3)?.to_ascii_lowercase();
    let index = MONTHS.iter().position(|month| *month == start)?;
    i64::try_from(index + 1).ok()
}

fn days_in(year: i64, month: i64) -> i64 {
    let is_leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    match month {
        2 if is_leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

fn days_since_1970(year: i64, month: i64, day: i64) -> i64 {
    const DAYS_IN_400_YEARS: i64 = 146_097;
    const FROM_THE_YEAR_0: i64 = 719_468;

    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year.rem_euclid(400);
    let months_after_march = (month + 9) % 12;
    let day_of_year = (153 * months_after_march + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * DAYS_IN_400_YEARS + day_of_era - FROM_THE_YEAR_0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_read_in_every_form_servers_write() {
        const TIME: i64 = 784_111_777_000;
        for text in [
            "Sun, 06 Nov 1994 08:49:37 GMT",
            "Sunday, 06-Nov-94 08:49:37 GMT",
            "Sun Nov  6 08:49:37 1994",
            "6 november 1994 8:49:37 +0700",
        ] {
            assert_eq!(read(text).map(Timestamp::as_millis), Some(TIME), "{text}");
        }
        let millis = |text| read(text).map(Timestamp::as_millis);
        assert_eq!(millis("Thu, 01 Jan 1970 00:00:00 GMT"), Some(0));
        assert_eq!(millis("29 Feb 2024 00:00:00"), Some(1_709_164_800_000));
        assert_eq!(millis("31 Dec 69 23:59:59"), Some(3_155_759_999_000));
    }

    #[test]
    fn a_date_that_does_not_exist_is_no_date() {
        for text in [
            "",
            "tomorrow",
            "29 Feb 2023 00:00:00",
            "0 Jan 2024 00:00:00",
            "1 Jan 2024 24:00:00",
            "1 Jan 2024 00:00",
            "1 Jan 1600 00:00:00",
            "1 Foo 2024 00:00:00",
        ] {
            assert_eq!(read(text), None, "{text}");
        }
    }
}
