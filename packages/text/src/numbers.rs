pub fn digits(number: impl TryInto<u64>) -> String {
    let plain = number.try_into().unwrap_or(u64::MAX).to_string();
    let mut grouped = String::with_capacity(plain.len() + plain.len() / 3);
    for (index, digit) in plain.chars().enumerate() {
        if index > 0 && (plain.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    grouped
}

pub fn megabytes(bytes: u64) -> String {
    const MEGABYTE: u64 = 1_000_000;
    if bytes >= 10 * MEGABYTE || bytes == 0 {
        let rounded_up = u64::from(bytes % MEGABYTE >= MEGABYTE / 2);
        return format!("{} MB", digits(bytes / MEGABYTE + rounded_up));
    }
    let tenths = (bytes * 10).div_ceil(MEGABYTE);
    match (tenths / 10, tenths % 10) {
        (whole, 0) => format!("{whole} MB"),
        (whole, tenth) => format!("{whole}.{tenth} MB"),
    }
}

pub fn duration(millis: u64) -> String {
    if millis < 1000 {
        return format!("{millis} ms");
    }
    let tenths = millis.saturating_add(50) / 100;
    match (tenths / 10, tenths % 10) {
        (whole, 0) => format!("{} s", digits(whole)),
        (whole, tenth) => format!("{}.{tenth} s", digits(whole)),
    }
}

pub fn size(bytes: u64) -> String {
    const KILOBYTE: u64 = 1000;
    if bytes < KILOBYTE {
        return format!("{bytes} B");
    }
    let tenths = bytes.div_ceil(KILOBYTE / 10);
    if tenths >= 10_000 {
        return megabytes(bytes);
    }
    match (tenths / 10, tenths % 10) {
        (whole, 0) => format!("{whole} KB"),
        (whole, tenth) => format!("{whole}.{tenth} KB"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thousands_are_grouped() {
        for (number, shown) in [
            (0, "0"),
            (999, "999"),
            (1284, "1,284"),
            (1_234_567, "1,234,567"),
        ] {
            assert_eq!(digits(number as u64), shown);
        }
    }

    #[test]
    fn a_time_is_shown_in_milliseconds_and_then_in_seconds() {
        for (millis, shown) in [
            (0, "0 ms"),
            (84, "84 ms"),
            (999, "999 ms"),
            (1000, "1 s"),
            (6_151, "6.2 s"),
            (1_234_000, "1,234 s"),
        ] {
            assert_eq!(duration(millis), shown);
        }
    }

    #[test]
    fn a_size_takes_the_unit_that_fits() {
        for (bytes, shown) in [
            (0, "0 B"),
            (999, "999 B"),
            (1000, "1 KB"),
            (1201, "1.3 KB"),
            (999_901, "1 MB"),
            (2_500_000, "2.5 MB"),
            (u64::MAX, "18,446,744,073,710 MB"),
        ] {
            assert_eq!(size(bytes), shown);
        }
    }

    #[test]
    fn a_small_size_is_not_shown_as_nothing() {
        for (bytes, shown) in [
            (0, "0 MB"),
            (1, "0.1 MB"),
            (400_000, "0.4 MB"),
            (2_000_000, "2 MB"),
            (38_400_000, "38 MB"),
            (1_500_000_000, "1,500 MB"),
            (u64::MAX, "18,446,744,073,710 MB"),
        ] {
            assert_eq!(megabytes(bytes), shown);
        }
    }
}
