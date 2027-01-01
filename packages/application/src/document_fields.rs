use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Range;

use pirap_domain::request::{AuthKind, TokenChoice};
use pirap_domain::script_names::names_in_a_script;
use pirap_domain::template::placeholders;
use pirap_domain::{DocKind, Document, VarName};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FieldKind {
    VariableValue,
    AcceptsVariables,
    VariableName,
    Choice,
    Prose,
}

impl FieldKind {
    fn can_hold_any_text(self) -> bool {
        match self {
            Self::VariableValue | Self::AcceptsVariables | Self::Prose => true,
            Self::VariableName | Self::Choice => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FieldPlace {
    Variable(String),
    Header { set: String, header: String },
    Auth { field: String },
    Script { field: String },
    Other { field: String },
}

#[derive(Clone, PartialEq, Eq)]
pub struct TextField {
    pub pointer: String,
    pub earlier_of_this_name: usize,
    pub is_a_number: bool,
    pub place: FieldPlace,
    pub kind: FieldKind,
    pub hint: Option<String>,
    pub text: String,
}

impl TextField {
    pub fn holds_named_values(&self) -> bool {
        matches!(
            self.pointer.as_str(),
            "/url"
                | "/body/text"
                | "/body/query"
                | "/body/variables"
                | "/settings/proxy/custom/url"
                | MORE_TOKEN_FIELDS
        )
    }

    pub fn variable_with_a_value(&self) -> Option<VarName> {
        match (&self.place, self.kind) {
            (FieldPlace::Variable(name), FieldKind::VariableValue) if !self.text.is_empty() => {
                VarName::parse(name).ok()
            }
            _ => None,
        }
    }
}

const MORE_TOKEN_FIELDS: &str = "/auth/more_token_fields";

struct Leaf {
    steps: Vec<Step>,
    text: String,
    is_a_number: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Step {
    Key(String),
    Index(usize),
}

pub fn text_fields(document: &Document) -> Vec<TextField> {
    let body = body_of(document);
    let kind = document.kind();
    let mut leaves = Vec::new();
    collect_text(&body, &mut Vec::new(), &mut leaves);
    let earlier = earlier_variables_of_each_name(&body);
    leaves
        .into_iter()
        .map(|leaf| describe(&body, &earlier, kind, leaf))
        .collect()
}

pub fn text_leaves_outside_variables(document: &Document) -> Vec<TextField> {
    let mut fields = text_fields(document);
    fields.retain(|field| !field.pointer.starts_with("/variables/"));
    fields
}

pub struct NamesUsed {
    pub names: BTreeSet<VarName>,
    pub has_computed_names: bool,
}

pub fn names_used(document: &Document) -> NamesUsed {
    let mut used = NamesUsed {
        names: BTreeSet::new(),
        has_computed_names: false,
    };
    for field in text_fields(document) {
        let uses = field.uses();
        used.names
            .extend(uses.names.into_iter().map(|(_, name)| name));
        used.has_computed_names |= uses.has_computed_names;
    }
    used
}

pub type Renames = BTreeMap<VarName, VarName>;

pub fn with_other_names(document: &Document, renames: &Renames) -> Document {
    with_changed_text(document, |field| {
        replaced(&field.text, field.uses().names, renames)
    })
}

pub fn with_other_names_in(text: &str, renames: &Renames) -> Option<String> {
    replaced(text, names_between_braces(text), renames)
}

struct Uses {
    names: Vec<(Range<usize>, VarName)>,
    has_computed_names: bool,
}

impl TextField {
    fn uses(&self) -> Uses {
        let is_in_a_script = matches!(self.place, FieldPlace::Script { .. });
        let may_use_names = is_in_a_script
            || self.pointer.starts_with("/auth/")
            || matches!(
                self.kind,
                FieldKind::VariableValue | FieldKind::AcceptsVariables
            );
        let mut uses = Uses {
            names: Vec::new(),
            has_computed_names: false,
        };
        if may_use_names {
            uses.names = names_between_braces(&self.text);
        }
        if is_in_a_script {
            let in_calls = names_in_a_script(&self.text);
            let written = in_calls.written.into_iter();
            uses.names.extend(written.map(|one| (one.range, one.name)));
            uses.names.sort_by_key(|(range, _)| range.start);
            uses.has_computed_names = in_calls.has_computed_names;
        }
        uses
    }
}

fn names_between_braces(text: &str) -> Vec<(Range<usize>, VarName)> {
    let found = placeholders(text).into_iter();
    found
        .map(|one| (one.range.start + 2..one.range.end - 2, one.name))
        .collect()
}

fn replaced(text: &str, names: Vec<(Range<usize>, VarName)>, renames: &Renames) -> Option<String> {
    let mut renamed: Vec<(Range<usize>, &VarName)> = names
        .into_iter()
        .filter_map(|(range, name)| Some((range, renames.get(&name)?)))
        .collect();
    renamed.sort_by_key(|(range, _)| (range.start, Reverse(range.end)));
    let mut changed = String::with_capacity(text.len());
    let mut done = 0;
    for (range, new) in renamed {
        if range.start >= done {
            changed.push_str(&text[done..range.start]);
            changed.push_str(new.as_str());
            done = range.end;
        }
    }
    changed.push_str(&text[done..]);
    (done > 0).then_some(changed)
}

pub fn with_changed_text(
    document: &Document,
    mut change: impl FnMut(&TextField) -> Option<String>,
) -> Document {
    let changes: Vec<(String, String)> = text_fields(document)
        .iter()
        .filter(|field| field.kind.can_hold_any_text())
        .filter_map(|field| Some((field.pointer.clone(), change(field)?)))
        .collect();
    if changes.is_empty() {
        return document.clone();
    }
    let mut whole = whole_value(document);
    for (pointer, text) in changes {
        if let Some(field) = body_mut(&mut whole).and_then(|body| body.pointer_mut(&pointer)) {
            *field = Value::String(text);
        }
    }
    serde_json::from_value(whole).expect("only a text that can be any text was changed")
}

fn whole_value(document: &Document) -> Value {
    serde_json::to_value(document).expect("a document has text keys and plain values")
}

pub fn with_body(document: &Document, change: impl FnOnce(&mut Value) -> bool) -> Option<Document> {
    let mut whole = whole_value(document);
    let is_changed = change(body_mut(&mut whole)?);
    is_changed
        .then(|| serde_json::from_value(whole).ok())
        .flatten()
}

pub fn body_of(document: &Document) -> Value {
    body_mut(&mut whole_value(document))
        .map(Value::take)
        .unwrap_or_default()
}

fn body_mut(whole: &mut Value) -> Option<&mut Value> {
    whole
        .as_object_mut()
        .and_then(|kinds| kinds.values_mut().next())
}

fn collect_text(value: &Value, steps: &mut Vec<Step>, leaves: &mut Vec<Leaf>) {
    let is_in_auth = matches!(steps.first(), Some(Step::Key(key)) if key == "auth");
    let mut add = |text: String, is_a_number| {
        leaves.push(Leaf {
            steps: steps.clone(),
            text,
            is_a_number,
        });
    };
    match value {
        Value::String(text) => add(text.clone(), false),
        Value::Number(number) if is_in_auth => add(number.to_string(), true),
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                steps.push(Step::Index(index));
                collect_text(item, steps, leaves);
                steps.pop();
            }
        }
        Value::Object(fields) => {
            for (key, item) in fields {
                steps.push(Step::Key(key.clone()));
                collect_text(item, steps, leaves);
                steps.pop();
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

fn describe(body: &Value, earlier: &[usize], document: DocKind, leaf: Leaf) -> TextField {
    let Leaf {
        steps,
        text,
        is_a_number,
    } = leaf;
    let steps = steps.as_slice();
    let pointer = pointer_of(steps);
    let names: Vec<&str> = steps
        .iter()
        .map(|step| match step {
            Step::Key(key) => key.as_str(),
            Step::Index(_) => "",
        })
        .collect();
    let field = names
        .iter()
        .rfind(|name| !name.is_empty())
        .map_or_else(String::new, |name| (*name).to_owned());
    let beside = |key: &str| text_beside(body, steps, key);
    let named_beside = || (field == "value").then(|| beside("name").or_else(|| beside("key")));
    let hint = named_beside().flatten().unwrap_or_else(|| field.clone());
    let known_by_its_document = match document {
        DocKind::Request => describe_in_a_request(&names, &hint),
        DocKind::Collection | DocKind::Folder => describe_in_a_group(&names, &hint),
        DocKind::Workspace
        | DocKind::Globals
        | DocKind::Environment
        | DocKind::Flow
        | DocKind::Layout
        | DocKind::Nft
        | DocKind::LoadTest => None,
    };
    let (place, kind, hint) = match names[..] {
        _ if let Some(described) = known_by_its_document => described,
        ["variables", _, "value"] => (
            FieldPlace::Variable(hint.clone()),
            FieldKind::VariableValue,
            Some(hint),
        ),
        ["variables", _, "name"] => (
            FieldPlace::Variable(text.clone()),
            FieldKind::VariableName,
            None,
        ),
        ["header_sets", _, "headers", _, "value"] => (
            FieldPlace::Header {
                set: text_at(body, &steps[..2], "name"),
                header: hint.clone(),
            },
            FieldKind::AcceptsVariables,
            Some(hint),
        ),
        [.., "key" | "name"] if beside("value").is_some() => {
            (FieldPlace::Other { field }, FieldKind::Prose, None)
        }
        ["auth", "token"]
            if beside("type").as_deref() == Some(AuthKind::OpenIdConnect.key())
                && TokenChoice::from_key(&text).is_some() =>
        {
            (FieldPlace::Auth { field }, FieldKind::Choice, None)
        }
        ["auth", ..] => (
            FieldPlace::Auth {
                field: hint.clone(),
            },
            FieldKind::AcceptsVariables,
            (pointer != MORE_TOKEN_FIELDS).then_some(hint),
        ),
        ["scripts", ..] => (FieldPlace::Script { field }, FieldKind::Prose, None),
        [.., "name" | "description" | "docs"] => {
            (FieldPlace::Other { field }, FieldKind::Prose, None)
        }
        _ => (FieldPlace::Other { field }, FieldKind::Prose, Some(hint)),
    };
    let earlier_of_this_name = match (kind, steps) {
        (FieldKind::VariableValue, [_, Step::Index(index), ..]) => {
            earlier.get(*index).copied().unwrap_or_default()
        }
        _ => 0,
    };
    TextField {
        pointer,
        earlier_of_this_name,
        is_a_number,
        place,
        kind,
        hint,
        text,
    }
}

fn describe_in_a_request(
    names: &[&str],
    hint: &str,
) -> Option<(FieldPlace, FieldKind, Option<String>)> {
    let header = || FieldPlace::Header {
        set: String::new(),
        header: hint.to_owned(),
    };
    let other = || FieldPlace::Other {
        field: hint.to_owned(),
    };
    let is_a_choice = matches!(
        names,
        ["settings", "http" | "proxy"]
            | ["settings", "tls_versions_off", _]
            | ["body", "kind" | "language"]
    );
    if is_a_choice {
        return Some((other(), FieldKind::Choice, None));
    }
    let (place, hint) = match names {
        ["headers", _, "value"] => (header(), Some(hint)),
        ["headers", _, "name"] => (header(), None),
        ["params" | "path_variables", _, "value"]
        | ["url"]
        | ["body", "rows", _, "value"]
        | ["body", "text" | "query" | "variables" | "operation"]
        | [
            "settings",
            "proxy",
            "custom",
            "url" | "username" | "password",
        ]
        | ["settings", "proxy", "custom", "bypass", _]
        | ["settings", "client_certificate", _, "passphrase"] => (other(), Some(hint)),
        ["params" | "path_variables", _, "name"] | ["body", "rows", _, "name" | "content_type"] => {
            (other(), None)
        }
        _ => return None,
    };
    Some((place, FieldKind::AcceptsVariables, hint.map(str::to_owned)))
}

fn describe_in_a_group(
    names: &[&str],
    hint: &str,
) -> Option<(FieldPlace, FieldKind, Option<String>)> {
    let header = || FieldPlace::Header {
        set: String::new(),
        header: hint.to_owned(),
    };
    let other = || FieldPlace::Other {
        field: hint.to_owned(),
    };
    let accepts = FieldKind::AcceptsVariables;
    let (place, kind, hint) = match names {
        ["headers", _, "value"] => (header(), accepts, Some(hint)),
        ["headers", _, "name"] => (header(), accepts, None),
        ["presets", "url"]
        | ["proxy", "custom", "url" | "username" | "password"]
        | ["proxy", "custom", "bypass", _]
        | ["client_certificates", _, "passphrase"] => (other(), accepts, Some(hint)),
        ["proxy"] | ["presets", "kind" | "method"] | ["client_certificates", _, "id" | "kind"] => {
            (other(), FieldKind::Choice, None)
        }
        ["version"] | ["client_certificates", _, "host"] => (other(), FieldKind::Prose, None),
        _ => return None,
    };
    Some((place, kind, hint.map(str::to_owned)))
}

fn earlier_variables_of_each_name(body: &Value) -> Vec<usize> {
    let variables = body.get("variables").and_then(Value::as_array);
    let mut seen: HashMap<&str, usize> = HashMap::new();
    let names = variables
        .into_iter()
        .flatten()
        .map(|variable| variable.get("name").and_then(Value::as_str));
    names
        .map(|name| {
            let seen = seen.entry(name.unwrap_or_default()).or_default();
            *seen += 1;
            *seen - 1
        })
        .collect()
}

fn text_beside(body: &Value, steps: &[Step], key: &str) -> Option<String> {
    let above = &steps[..steps.len().checked_sub(1)?];
    let text = body.pointer(&pointer_of(above))?.get(key)?.as_str()?;
    (!text.is_empty()).then(|| text.to_owned())
}

fn text_at(body: &Value, steps: &[Step], key: &str) -> String {
    body.pointer(&pointer_of(steps))
        .and_then(|value| value.get(key))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn pointer_of(steps: &[Step]) -> String {
    steps
        .iter()
        .fold(String::new(), |pointer, step| match step {
            Step::Key(key) => format!("{pointer}/{}", key.replace('~', "~0").replace('/', "~1")),
            Step::Index(index) => format!("{pointer}/{index}"),
        })
}

pub fn variable_name_from(hint: &str) -> VarName {
    let words: Vec<String> = hint
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect();
    let longest_with_a_number = VarName::MAX_BYTES - 12;
    let mut name = words.join("_");
    while name.len() > longest_with_a_number {
        name.pop();
    }
    VarName::parse(&name)
        .or_else(|_| VarName::parse("secret"))
        .expect("the word secret is a variable name")
}

#[cfg(test)]
mod tests {
    use pirap_domain::request::Request;

    use super::*;

    fn name(text: &str) -> VarName {
        VarName::parse(text).unwrap()
    }

    fn renamed(script: &str, renames: &[(&str, &str)]) -> String {
        let mut request = Request::default();
        request.scripts.before_request = script.to_owned();
        let renames = renames.iter();
        let renames = renames.map(|(old, new)| (name(old), name(new))).collect();
        let changed = with_other_names(&Document::Request(Box::new(request)), &renames);
        let scripts = changed.scripts().unwrap();
        scripts.before_request.clone()
    }

    #[test]
    fn the_fields_of_a_group_say_where_a_variable_can_stand() {
        let text = r#"{"version":"2","headers":[{"name":"X-Tenant","value":"shop"}],
            "presets":{"kind":"http","method":"POST","url":"u"},
            "proxy":{"custom":{"url":"p","username":"ann","bypass":["b"]}},
            "client_certificates":[{"id":"c1","host":"h","kind":"pem","passphrase":"{{pass}}"}]}"#;
        let document = Document::Collection(serde_json::from_str(text).unwrap());
        let fields = text_fields(&document);
        let of = |kind: FieldKind| -> Vec<&str> {
            let fields = fields.iter().filter(|field| field.kind == kind);
            fields.map(|field| field.pointer.as_str()).collect()
        };
        assert_eq!(
            of(FieldKind::AcceptsVariables),
            [
                "/headers/0/name",
                "/headers/0/value",
                "/presets/url",
                "/proxy/custom/url",
                "/proxy/custom/username",
                "/proxy/custom/bypass/0",
                "/client_certificates/0/passphrase",
            ]
        );
        assert_eq!(
            of(FieldKind::Choice),
            [
                "/presets/kind",
                "/presets/method",
                "/client_certificates/0/id",
                "/client_certificates/0/kind",
            ]
        );
        assert_eq!(
            of(FieldKind::Prose),
            ["/version", "/client_certificates/0/host"]
        );
        let header = fields
            .iter()
            .find(|field| field.pointer == "/headers/0/value");
        assert_eq!(header.unwrap().hint.as_deref(), Some("X-Tenant"));
        let off = Document::Folder(serde_json::from_str(r#"{"proxy":"off"}"#).unwrap());
        assert_eq!(text_fields(&off)[0].kind, FieldKind::Choice);
    }

    #[test]
    fn a_name_written_inside_another_name_is_replaced_once() {
        let script = "{{pm.variables.get('x')ก}} + pm.variables.get('x')";
        let whole = "pm.variables.get('x')ก";
        let both = [("x", "a_longer_name"), (whole, "y")];
        assert_eq!(
            renamed(script, &both),
            "{{y}} + pm.variables.get('a_longer_name')"
        );
        assert_eq!(
            renamed(script, &both[..1]),
            "{{pm.variables.get('a_longer_name')ก}} + pm.variables.get('a_longer_name')"
        );
    }
}
