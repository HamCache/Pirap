use pirap_domain::VarName;

use crate::document_fields::{TextField, variable_name_from};

const MARKS_AROUND_A_VALUE: [char; 5] = ['"', '\'', '\\', '`', ' '];
const SCHEMES: [&str; 3] = ["bearer", "basic", "token"];

pub(super) fn name_of_a_part(field: &TextField, start: usize) -> VarName {
    let label = field
        .holds_named_values()
        .then(|| label_before(&field.text[..start]));
    let named = label.or(field.hint.as_deref()).unwrap_or_default();
    variable_name_from(named)
}

fn label_before(text: &str) -> &str {
    let text = without_scheme(text.trim_end_matches(MARKS_AROUND_A_VALUE));
    let text = text.trim_end_matches(MARKS_AROUND_A_VALUE);
    if let Some(tag) = text.strip_suffix('>') {
        return name_of_a_tag(tag);
    }
    let Some(before) = text.strip_suffix([':', '=']) else {
        return "";
    };
    if before
        .rsplit_once("://")
        .is_some_and(|(_, user)| text.ends_with(':') && !user.contains(['/', '?', '#']))
    {
        return "password";
    }
    let before = before.trim_end_matches(MARKS_AROUND_A_VALUE);
    let start = before
        .char_indices()
        .rev()
        .take_while(|(_, character)| character.is_alphanumeric() || "_-.".contains(*character))
        .last()
        .map_or(before.len(), |(at, _)| at);
    &before[start..]
}

fn without_scheme(text: &str) -> &str {
    let start = text
        .rfind(|character: char| !character.is_ascii_alphabetic())
        .map_or(0, |at| {
            at + text[at..].chars().next().map_or(0, char::len_utf8)
        });
    let is_a_scheme = SCHEMES
        .iter()
        .any(|scheme| scheme.eq_ignore_ascii_case(&text[start..]));
    if is_a_scheme { &text[..start] } else { text }
}

fn name_of_a_tag(tag: &str) -> &str {
    let inside = tag.rsplit_once('<').map_or("", |(_, inside)| inside);
    let name = inside.split_whitespace().next().unwrap_or_default();
    name.rsplit_once(':').map_or(name, |(_, name)| name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_label_before_a_value_names_it() {
        for (before, label) in [
            (r#"{"partner_key": ""#, "partner_key"),
            (r#"{\"partner_key\": \""#, "partner_key"),
            (r#"{"authorization":"Bearer "#, "authorization"),
            ("a=1&api_key=", "api_key"),
            ("audience=x\nclient_secret = ", "client_secret"),
            ("<a><x:ApiKey kind=\"b\">", "ApiKey"),
            ("http://orders:", "password"),
            ("http://localhost:3000/a?ticket:", "ticket"),
            ("login(password: \"", "password"),
            ("ราคา ", ""),
            ("", ""),
        ] {
            assert_eq!(label_before(before), label, "{before}");
        }
    }
}
