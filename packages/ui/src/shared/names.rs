use super::as_written;

const MOST_COLUMNS: usize = 48;
const MOST_COLUMNS_IN_A_BUTTON: usize = 24;

pub fn columns_of(letter: char) -> usize {
    match letter {
        '\u{300}'..='\u{36f}'
        | '\u{e31}'
        | '\u{e34}'..='\u{e3a}'
        | '\u{e47}'..='\u{e4e}'
        | '\u{fe00}'..='\u{fe0f}' => 0,
        '\u{1100}'..='\u{115f}'
        | '\u{2e80}'..='\u{a4cf}'
        | '\u{ac00}'..='\u{d7a3}'
        | '\u{f900}'..='\u{faff}'
        | '\u{fe30}'..='\u{fe6f}'
        | '\u{ff00}'..='\u{ff60}'
        | '\u{1f000}'..='\u{3fffd}' => 2,
        _ => 1,
    }
}

fn how_many_fit<'a>(pieces: impl Iterator<Item = &'a (String, usize)>, room: usize) -> usize {
    let mut used = 0;
    pieces
        .take_while(|(_, columns)| {
            used += columns;
            used <= room
        })
        .count()
}

pub fn short_name(name: &str) -> String {
    cut_to(MOST_COLUMNS, name)
}

pub fn name_in_a_button(name: &str) -> String {
    cut_to(MOST_COLUMNS_IN_A_BUTTON, name)
}

fn cut_to(most: usize, name: &str) -> String {
    let at_the_start = most / 2;
    let at_the_end = most - at_the_start - 1;
    let piece = |letter: char| {
        let shown = as_written(letter.encode_utf8(&mut [0; 4])).to_string();
        let columns = match shown.chars().count() {
            1 => columns_of(letter).max(1),
            escaped => escaped,
        };
        (shown, columns)
    };
    let pieces: Vec<(String, usize)> = name.chars().map(piece).collect();
    let join = |pieces: &[(String, usize)]| -> String {
        pieces.iter().map(|(shown, _)| shown.as_str()).collect()
    };
    if how_many_fit(pieces.iter(), most) == pieces.len() {
        return join(&pieces);
    }
    let start = how_many_fit(pieces.iter(), at_the_start);
    let end = pieces.len() - how_many_fit(pieces.iter().rev(), at_the_end);
    let is_a_mark = |letter: &char| columns_of(*letter) == 0;
    let marks = name.chars().skip(end).take_while(is_a_mark).count();
    format!(
        "{}…{}",
        join(&pieces[..start]),
        join(&pieces[end + marks..])
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_that_fits_stays_whole() {
        for name in ["Create order", "สร้างคำสั่งซื้อ", &"a".repeat(MOST_COLUMNS)]
        {
            assert_eq!(short_name(name), name);
        }
    }

    #[test]
    fn a_long_name_keeps_its_start_and_its_end() {
        let name = format!("start{}end", "x".repeat(5000));
        let short = short_name(&name);
        assert!(
            short.starts_with("startx") && short.ends_with("xend"),
            "{short}"
        );
        assert_eq!(short.chars().count(), MOST_COLUMNS);
    }

    #[test]
    fn wide_letters_take_two_columns_and_marks_cannot_pile_up() {
        assert!(short_name(&"注".repeat(60)).chars().count() <= MOST_COLUMNS / 2);
        let piled = format!("a{}", "\u{301}".repeat(5000));
        assert!(short_name(&piled).chars().count() <= MOST_COLUMNS);
    }

    #[test]
    fn what_cannot_be_seen_is_written_out() {
        assert_eq!(short_name("a\nb\u{202e}c"), "a\\u{a}b\\u{202e}c");
        let hidden = short_name(&"\u{202e}".repeat(60));
        assert!(!hidden.contains('\u{202e}') && hidden.chars().count() <= MOST_COLUMNS);
    }
}
