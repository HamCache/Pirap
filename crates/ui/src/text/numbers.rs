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
        return format!("{} MB", digits((bytes + MEGABYTE / 2) / MEGABYTE));
    }
    let tenths = (bytes * 10).div_ceil(MEGABYTE);
    match (tenths / 10, tenths % 10) {
        (whole, 0) => format!("{whole} MB"),
        (whole, tenth) => format!("{whole}.{tenth} MB"),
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
    fn a_small_size_is_not_shown_as_nothing() {
        for (bytes, shown) in [
            (0, "0 MB"),
            (1, "0.1 MB"),
            (400_000, "0.4 MB"),
            (2_000_000, "2 MB"),
            (38_400_000, "38 MB"),
            (1_500_000_000, "1,500 MB"),
        ] {
            assert_eq!(megabytes(bytes), shown);
        }
    }
}
