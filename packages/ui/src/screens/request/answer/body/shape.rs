use encoding_rs::{Encoding, UTF_8, UTF_16BE, UTF_16LE};
use gpui_kit::ImageFormat;
use pirap_components::{CodeLanguage, formatted_json};

pub(super) const LARGE: usize = 1024 * 1024;
pub(super) const TOO_LARGE: usize = 20 * 1024 * 1024;
pub(super) const FORMATTED_APART: usize = 256 * 1024;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Shape {
    Empty,
    Binary,
    Picture(ImageFormat),
    Text(CodeLanguage),
    TooLarge,
}

fn content_type(headers: &[(String, String)]) -> Option<&str> {
    let mut found = headers
        .iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case("content-type"));
    found.next().map(|(_, value)| value.as_str())
}

pub(super) fn is_by_line(headers: &[(String, String)]) -> bool {
    let media = media_type(headers);
    let name = media.split_once('/').map(|(_, name)| name);
    matches!(
        name,
        Some("x-ndjson" | "ndjson" | "jsonl" | "x-jsonl" | "x-jsonlines")
    )
}

pub(super) fn media_type(headers: &[(String, String)]) -> String {
    let written = content_type(headers).unwrap_or_default();
    let first = written.split(';').next().unwrap_or_default();
    first.trim().to_ascii_lowercase()
}

fn charset(headers: &[(String, String)]) -> Option<&'static Encoding> {
    let parameters = content_type(headers)?.split(';').skip(1);
    let mut labels = parameters.filter_map(|parameter| {
        let (name, value) = parameter.split_once('=')?;
        let name = name.trim();
        let is_charset =
            name.eq_ignore_ascii_case("charset") || name.eq_ignore_ascii_case("encoding");
        is_charset.then(|| value.trim().trim_matches(['"', '\'']))
    });
    Encoding::for_label(labels.next()?.as_bytes())
}

fn picture(media: &str) -> Option<ImageFormat> {
    match media {
        "image/png" => Some(ImageFormat::Png),
        "image/jpeg" => Some(ImageFormat::Jpeg),
        "image/gif" => Some(ImageFormat::Gif),
        "image/webp" => Some(ImageFormat::Webp),
        "image/bmp" => Some(ImageFormat::Bmp),
        "image/tiff" => Some(ImageFormat::Tiff),
        "image/svg+xml" => Some(ImageFormat::Svg),
        _ => None,
    }
}

fn named_language(media: &str) -> Option<CodeLanguage> {
    let (kind, name) = media.split_once('/')?;
    let language = match name {
        "json" | "x-ndjson" | "ndjson" | "jsonl" | "x-jsonl" | "x-jsonlines" => CodeLanguage::Json,
        "xml" => CodeLanguage::Xml,
        "html" => CodeLanguage::Html,
        "javascript" | "ecmascript" | "x-javascript" => CodeLanguage::JavaScript,
        "markdown" => CodeLanguage::Markdown,
        "graphql" => CodeLanguage::GraphQl,
        _ if name.ends_with("+json") => CodeLanguage::Json,
        _ if name.ends_with("+xml") => CodeLanguage::Xml,
        "x-www-form-urlencoded" => CodeLanguage::Plain,
        _ if kind == "text" => CodeLanguage::Plain,
        _ => return None,
    };
    Some(language)
}

fn guessed_language(body: &[u8]) -> CodeLanguage {
    match body.iter().find(|byte| !byte.is_ascii_whitespace()) {
        Some(b'{' | b'[') => CodeLanguage::Json,
        Some(b'<') => CodeLanguage::Xml,
        _ => CodeLanguage::Plain,
    }
}

fn is_text(body: &[u8]) -> bool {
    !body.contains(&0) && std::str::from_utf8(body).is_ok()
}

pub(super) fn shape(headers: &[(String, String)], body: &[u8]) -> Shape {
    if body.is_empty() {
        return Shape::Empty;
    }
    let media = media_type(headers);
    if let Some(format) = picture(&media) {
        return Shape::Picture(format);
    }
    let named = named_language(&media);
    let marked = Encoding::for_bom(body).map(|(marked, _)| marked);
    let charset = charset(headers).map(|named| marked.unwrap_or(named));
    let is_wide = charset.is_some_and(|charset| charset == UTF_16LE || charset == UTF_16BE);
    let is_binary = !is_wide
        && match named {
            Some(_) => body.contains(&0),
            None if charset.is_some_and(|charset| charset != UTF_8) => body.contains(&0),
            None => !is_text(body),
        };
    if is_binary {
        Shape::Binary
    } else if body.len() > TOO_LARGE {
        Shape::TooLarge
    } else {
        Shape::Text(named.unwrap_or_else(|| guessed_language(body)))
    }
}

pub(super) fn language_of_its_text(shape: Shape, length: usize) -> Option<CodeLanguage> {
    match shape {
        Shape::Text(language) => Some(language),
        Shape::Picture(ImageFormat::Svg) if length <= TOO_LARGE => Some(CodeLanguage::Xml),
        Shape::Picture(_) | Shape::Empty | Shape::Binary | Shape::TooLarge => None,
    }
}

pub(super) fn decoded(headers: &[(String, String)], body: &[u8]) -> (String, Option<&'static str>) {
    let (encoding, mark) =
        Encoding::for_bom(body).unwrap_or_else(|| (charset(headers).unwrap_or(UTF_8), 0));
    let body = &body[mark..];
    let (text, had_errors) = encoding.decode_without_bom_handling(body);
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text).to_owned();
    (text, had_errors.then(|| encoding.name()))
}

pub(super) fn pretty(text: &str, language: CodeLanguage, is_by_line: bool) -> Option<String> {
    match language {
        CodeLanguage::Json if is_by_line => {
            let lines = text.lines().filter(|line| !line.trim().is_empty());
            let formatted: Option<Vec<String>> =
                lines.map(|line| formatted_json(line).ok()).collect();
            formatted.map(|lines| lines.join("\n"))
        }
        CodeLanguage::Json => formatted_json(text).ok(),
        CodeLanguage::JavaScript
        | CodeLanguage::GraphQl
        | CodeLanguage::Xml
        | CodeLanguage::Html
        | CodeLanguage::Markdown
        | CodeLanguage::Plain => Some(text.to_owned()),
    }
}

pub(super) fn file_name(headers: &[(String, String)], shape: Shape) -> String {
    let media = media_type(headers);
    let ending = match shape {
        Shape::Picture(_) => match media.as_str() {
            "image/jpeg" => "jpg",
            "image/svg+xml" => "svg",
            other => other.trim_start_matches("image/"),
        },
        _ => match (named_language(&media), media.as_str()) {
            (_, "application/pdf") => "pdf",
            (_, "application/zip") => "zip",
            (_, "text/csv") => "csv",
            (Some(CodeLanguage::Json), _) => "json",
            (Some(CodeLanguage::Xml), _) => "xml",
            (Some(CodeLanguage::Html), _) => "html",
            (Some(CodeLanguage::JavaScript), _) => "js",
            (Some(CodeLanguage::Markdown), _) => "md",
            _ if matches!(shape, Shape::Binary) => "bin",
            _ => "txt",
        },
    };
    format!("response.{ending}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(content_type: &str) -> Vec<(String, String)> {
        vec![("Content-Type".to_owned(), content_type.to_owned())]
    }

    #[test]
    fn the_language_comes_from_the_content_type() {
        let cases = [
            (
                "application/problem+json; charset=utf-8",
                CodeLanguage::Json,
            ),
            ("Application/Atom+XML", CodeLanguage::Xml),
            ("text/html", CodeLanguage::Html),
            ("text/csv", CodeLanguage::Plain),
        ];
        for (written, language) in cases {
            assert!(
                shape(&headers(written), b"{}") == Shape::Text(language),
                "{written}"
            );
        }
        assert!(shape(&[], b"  [1]") == Shape::Text(CodeLanguage::Json));
    }

    #[test]
    fn bytes_that_are_not_text_make_a_binary_body() {
        let octets = headers("application/octet-stream");
        assert!(shape(&octets, &[0, 1, 2]) == Shape::Binary);
        assert!(shape(&octets, &[255, 254]) == Shape::Binary);
        assert!(shape(&octets, b"plain words") == Shape::Text(CodeLanguage::Plain));
        assert!(shape(&headers("text/plain"), &[b'a', 255]) == Shape::Text(CodeLanguage::Plain));
    }

    #[test]
    fn latin_1_is_read_as_it_says() {
        let latin = headers("text/plain; charset=ISO-8859-1");
        assert_eq!(decoded(&latin, &[b'c', 0xe9]), ("cé".to_owned(), None));
    }

    #[test]
    fn a_saved_body_gets_the_ending_of_its_kind() {
        let picture = headers("image/jpeg");
        assert_eq!(file_name(&picture, shape(&picture, b"x")), "response.jpg");
        let json = headers("application/json");
        assert_eq!(file_name(&json, shape(&json, b"{}")), "response.json");
        assert_eq!(file_name(&[], shape(&[], &[0])), "response.bin");
    }
}
