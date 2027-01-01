use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::{env, fs};

use icu_segmenter::{LineSegmenter, LineSegmenterBorrowed};
use serde_json::{Map, Value};

const SOURCE_LANGUAGE: &str = "en";
const COUNT: &str = "count";
const WORD_END: char = '\u{200b}';
const WHOLE_WORDS: [&str; 1] = ["ตัวแปร"];

struct Language {
    code: String,
    short: String,
    name: String,
    described: String,
    messages: Vec<(String, Wording)>,
}

enum Wording {
    Same(String),
    ByCount { one: String, other: String },
}

impl Wording {
    fn placeholders(&self) -> BTreeSet<String> {
        match self {
            Self::Same(text) => placeholders(text),
            Self::ByCount { one, other } => {
                let mut names = placeholders(one);
                names.extend(placeholders(other));
                names.insert(COUNT.to_owned());
                names
            }
        }
    }
}

fn main() {
    let folder =
        PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("cargo sets it")).join("languages");
    println!("cargo::rerun-if-changed={}", folder.display());
    let mut files: Vec<PathBuf> = fs::read_dir(&folder)
        .expect("the languages folder is part of the crate")
        .map(|entry| entry.expect("the folder can be listed").path())
        .filter(|path| path.extension().is_some_and(|ending| ending == "json"))
        .collect();
    files.sort_by_key(|path| {
        (
            !path.ends_with(format!("{SOURCE_LANGUAGE}.json")),
            path.clone(),
        )
    });
    let languages: Vec<Language> = files.iter().map(|path| read(path)).collect();
    let source = &languages[0];
    assert_eq!(source.code, SOURCE_LANGUAGE, "languages/en.json is missing");
    for language in &languages[1..] {
        assert_complete(source, language);
    }
    let out = PathBuf::from(env::var("OUT_DIR").expect("cargo sets it"));
    fs::write(out.join("messages.rs"), generate(&languages)).expect("OUT_DIR is writable");
}

fn read(path: &Path) -> Language {
    println!("cargo::rerun-if-changed={}", path.display());
    let shown = path.display();
    let text = fs::read_to_string(path).unwrap_or_else(|error| panic!("{shown}: {error}"));
    let json: Value =
        serde_json::from_str(&text).unwrap_or_else(|error| panic!("{shown}: {error}"));
    let head = |field: &str| {
        json["language"][field]
            .as_str()
            .unwrap_or_else(|| panic!("{shown}: language.{field} is missing"))
            .to_owned()
    };
    let sections = json["messages"]
        .as_object()
        .unwrap_or_else(|| panic!("{shown}: messages is missing"));
    let mut messages = Vec::new();
    for (section, entries) in sections {
        let entries = entries
            .as_object()
            .unwrap_or_else(|| panic!("{shown}: {section} is not a section"));
        for (key, value) in entries {
            let name = format!("{section}.{key}");
            let wording =
                wording(value).unwrap_or_else(|| panic!("{shown}: {name} is not a message"));
            messages.push((name, wording));
        }
    }
    Language {
        code: head("code"),
        short: head("short"),
        name: head("name"),
        described: head("described"),
        messages,
    }
}

fn is_thai(letter: char) -> bool {
    matches!(letter, '\u{0e00}'..='\u{0e7f}')
}

fn with_word_ends(text: &str) -> String {
    let ends = |words: LineSegmenterBorrowed<'static>| -> BTreeSet<usize> {
        words.segment_str(text).collect()
    };
    let known = ends(LineSegmenter::new_dictionary(Default::default()));
    let learned = ends(LineSegmenter::new_lstm(Default::default()));
    let is_inside_a_word = |end: usize| {
        WHOLE_WORDS.iter().any(|word| {
            let mut places = text.match_indices(word);
            places.any(|(start, word)| start < end && end < start + word.len())
        })
    };
    let mut marked = String::with_capacity(text.len());
    let mut start = 0;
    for end in known.intersection(&learned).copied() {
        let (before, after) = text.split_at(end);
        marked.push_str(&text[start..end]);
        start = end;
        if before.ends_with(is_thai) && after.starts_with(is_thai) && !is_inside_a_word(end) {
            marked.push(WORD_END);
        }
    }
    marked.push_str(&text[start..]);
    marked
}

fn wording(value: &Value) -> Option<Wording> {
    let form = |forms: &Map<String, Value>, key: &str| {
        let text = forms.get(key)?.as_str()?;
        Some(with_word_ends(text))
    };
    match value {
        Value::String(text) => Some(Wording::Same(with_word_ends(text))),
        Value::Object(forms) => Some(Wording::ByCount {
            one: form(forms, "one")?,
            other: form(forms, "other")?,
        }),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::Array(_) => None,
    }
}

fn assert_complete(source: &Language, language: &Language) {
    let keys = |language: &Language| -> BTreeSet<String> {
        language
            .messages
            .iter()
            .map(|(name, _)| name.clone())
            .collect()
    };
    let (wanted, found) = (keys(source), keys(language));
    let code = &language.code;
    let missing: Vec<&String> = wanted.difference(&found).collect();
    let unknown: Vec<&String> = found.difference(&wanted).collect();
    assert!(
        missing.is_empty(),
        "languages/{code}.json lacks {missing:?}"
    );
    assert!(
        unknown.is_empty(),
        "languages/{code}.json has the unknown {unknown:?}"
    );
    for (name, wording) in &source.messages {
        let other = find(language, name);
        let mut found = other.placeholders();
        let wanted = wording.placeholders();
        if wanted.contains(COUNT) {
            found.insert(COUNT.to_owned());
        }
        assert_eq!(
            wanted, found,
            "languages/{code}.json, placeholders of {name}"
        );
    }
}

fn find<'a>(language: &'a Language, name: &str) -> &'a Wording {
    language
        .messages
        .iter()
        .find_map(|(key, wording)| (key == name).then_some(wording))
        .expect("the names were compared before")
}

fn placeholders(text: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut rest = text;
    while let Some(start) = rest.find('{') {
        let tail = &rest[start + 1..];
        let end = tail
            .find('}')
            .unwrap_or_else(|| panic!("{text:?} opens a placeholder and never closes it"));
        names.insert(tail[..end].to_owned());
        rest = &tail[end + 1..];
    }
    names
}

fn variant(name: &str) -> String {
    name.split(['.', '_'])
        .map(|part| {
            let mut letters = part.chars();
            letters
                .next()
                .map(|first| first.to_ascii_uppercase().to_string() + letters.as_str())
                .unwrap_or_default()
        })
        .collect()
}

fn generate_lookup(code: &mut String, source: &Language, section: &str) {
    writeln!(
        code,
        "impl Msg {{\npub fn {section}(key: &str) -> Option<Msg> {{\nmatch key {{"
    )
    .expect("a String takes every write");
    for (name, wording) in &source.messages {
        let key = name
            .strip_prefix(section)
            .and_then(|rest| rest.strip_prefix('.'));
        if let Some(key) = key.filter(|_| wording.placeholders().is_empty()) {
            writeln!(code, "{key:?} => Some(Msg::{}),", variant(name))
                .expect("a String takes every write");
        }
    }
    code.push_str("_ => None,\n}\n}\n}\n\n");
}

fn generate(languages: &[Language]) -> String {
    let source = &languages[0];
    let mut code = String::from("#[derive(Debug, Clone, PartialEq, Eq)]\npub enum Msg {\n");
    for (name, wording) in &source.messages {
        let fields = wording.placeholders();
        let name = variant(name);
        if fields.is_empty() {
            writeln!(code, "{name},")
        } else {
            let fields: Vec<String> = fields
                .iter()
                .map(|field| format!("{field}: String"))
                .collect();
            writeln!(code, "{name} {{ {} }},", fields.join(", "))
        }
        .expect("a String takes every write");
    }
    code.push_str("}\n\n");
    code.push_str("fn wording(message: &Msg, language: usize) -> Wording<'_> {\nmatch message {\n");
    for (name, wording) in &source.messages {
        let fields = wording.placeholders();
        let list: Vec<&str> = fields.iter().map(String::as_str).collect();
        let pattern = if list.is_empty() {
            format!("Msg::{}", variant(name))
        } else {
            format!("Msg::{} {{ {} }}", variant(name), list.join(", "))
        };
        let texts: Vec<String> = languages
            .iter()
            .map(|language| match find(language, name) {
                Wording::Same(text) => format!("Text::Same({text:?})"),
                Wording::ByCount { one, other } => {
                    format!("Text::ByCount {{ one: {one:?}, other: {other:?} }}")
                }
            })
            .collect();
        let values: Vec<String> = list
            .iter()
            .map(|field| format!("({field:?}, {field}.as_str())"))
            .collect();
        writeln!(
            code,
            "{pattern} => Wording {{ text: [{}][language], values: Values::from([{}]) }},",
            texts.join(", "),
            values.join(", ")
        )
        .expect("a String takes every write");
    }
    code.push_str("}\n}\n\n");
    generate_lookup(&mut code, source, "pm");
    writeln!(
        code,
        "pub static LANGUAGES: [Language; {}] = [",
        languages.len()
    )
    .expect("a String takes every write");
    for (index, language) in languages.iter().enumerate() {
        writeln!(
            code,
            "Language {{ index: {index}, code: {:?}, short: {:?}, name: {:?}, described: {:?} }},",
            language.code, language.short, language.name, language.described
        )
        .expect("a String takes every write");
    }
    code.push_str("];\n");
    code
}
