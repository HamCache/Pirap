use std::collections::BTreeSet;

use pirap_domain::{Document, SecretMap, SecretSlot, SecretValue, VarName};
use serde_json::{Map, Value};

use crate::document_fields::{FieldKind, TextField, body_of, with_body, with_changed_text};
use crate::privacy::Privacy;

const TYPED: &str = "typed/";
const WITHOUT_A_PLACE: &str = "without_a_place/";
const FIELD: &str = "field/";
const NUMBER: &str = "number/";
const VALUE: &str = "value/";
const NAME: &str = "name/";
const OVER_A_SCRIPT: &str = "over_a_script/";
const SCRIPT_WROTE_LAST: &str = "script_wrote_last/";
const LABEL: &str = "label/";
const NO_KEY: &str = "%";
const HINT: &str = "%=";

#[derive(Debug, Clone, PartialEq)]
pub struct Restored {
    pub document: Document,
    pub edited: SecretMap,
    pub without_a_place: SecretMap,
}

pub fn take_secrets_out(
    document: &Document,
    edited: &SecretMap,
    privacy: &Privacy,
) -> (Document, SecretMap) {
    let is_secret = |hint: Option<&str>, text: &str| privacy.finds_a_secret_in(hint, text);
    let mut secrets = edited.clone();
    let mut clean = with_changed_text(document, |field| {
        let has_a_secret_name = field
            .variable_with_a_value()
            .is_some_and(|name| privacy.secret_names.has(&name));
        (has_a_secret_name || is_secret(field.hint.as_deref(), &field.text)).then(|| {
            secrets.insert(slot_of(field), SecretValue::new(field.text.clone()));
            String::new()
        })
    });
    for variable in document.variables().iter().filter(|v| v.is_secret()) {
        if !secrets.contains_key(&SecretSlot::variable(&variable.name)) {
            let slot = typed_slot(LABEL, variable.name.as_str());
            secrets.insert(slot, SecretValue::new(""));
        }
    }
    let mut used: BTreeSet<VarName> = names_in(&clean);
    for variable in clean.variables_mut().into_iter().flatten() {
        if is_secret(None, variable.name.as_str()) {
            let stand_in = free_stand_in(&used);
            let slot = typed_slot(NAME, stand_in.as_str());
            secrets.insert(slot, SecretValue::new(variable.name.as_str()));
            used.insert(stand_in.clone());
            variable.name = stand_in;
        }
    }
    (clean, secrets)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameList {
    TypedOverScripts,
    ScriptsWroteLast,
}

impl NameList {
    fn area(self) -> &'static str {
        match self {
            Self::TypedOverScripts => OVER_A_SCRIPT,
            Self::ScriptsWroteLast => SCRIPT_WROTE_LAST,
        }
    }
}

pub fn take_names_out(
    list: NameList,
    names: &BTreeSet<VarName>,
    secrets: &mut SecretMap,
    privacy: &Privacy,
) -> BTreeSet<VarName> {
    let (hidden, clean): (BTreeSet<_>, _) = names
        .iter()
        .cloned()
        .partition(|name| privacy.finds_a_secret_in(None, name.as_str()));
    for (index, name) in hidden.iter().enumerate() {
        let slot = typed_slot(list.area(), &index.to_string());
        secrets.insert(slot, SecretValue::new(name.as_str()));
    }
    clean
}

pub fn take_names_back(list: NameList, secrets: &mut SecretMap) -> BTreeSet<VarName> {
    let hidden = secrets.extract_if(.., |slot, name| {
        let key = slot.as_str().strip_prefix(TYPED);
        key.is_some_and(|key| key.starts_with(list.area())) && VarName::parse(name.expose()).is_ok()
    });
    hidden
        .filter_map(|(_, name)| VarName::parse(name.expose()).ok())
        .collect()
}

fn names_in(document: &Document) -> BTreeSet<VarName> {
    let variables = document.variables().iter();
    variables.map(|variable| variable.name.clone()).collect()
}

fn free_stand_in(used: &BTreeSet<VarName>) -> VarName {
    (1_u32..)
        .filter_map(|number| VarName::parse(&format!("hidden_name_{number}")).ok())
        .find(|name| !used.contains(name))
        .expect("numbers never run out before names do")
}

pub fn labelled_name(slot: &SecretSlot) -> Option<VarName> {
    slot.as_variable().or_else(|| label_without_a_value(slot))
}

fn label_without_a_value(slot: &SecretSlot) -> Option<VarName> {
    let key = slot.as_str().strip_prefix(TYPED)?;
    VarName::parse(key.strip_prefix(LABEL)?).ok()
}

pub fn put_secrets_back(document: &Document, secrets: SecretMap) -> Restored {
    let mut restored = Restored {
        document: document.clone(),
        edited: SecretMap::new(),
        without_a_place: SecretMap::new(),
    };
    let mut names = Vec::new();
    let mut texts = Vec::new();
    for (slot, text) in secrets {
        if label_without_a_value(&slot).is_some() {
            continue;
        }
        if slot.as_str().starts_with(WITHOUT_A_PLACE) {
            restored.without_a_place.insert(slot, text);
        } else if let Some(key) = slot.as_str().strip_prefix(TYPED) {
            let is_a_name = key.starts_with(NAME);
            let typed = Typed {
                key: key.to_owned(),
                text,
            };
            if is_a_name {
                names.push(typed);
            } else {
                texts.push(typed);
            }
        } else {
            restored.edited.insert(slot, text);
        }
    }
    names.retain(|typed| !typed.name_is_put_in(&mut restored.document));
    let all_at_once = with_body(&restored.document, |body| {
        texts.iter().all(|typed| typed.is_put_in(body))
    });
    match all_at_once {
        Some(whole) if all_are_in(&texts, &whole) => {
            restored.document = whole;
            texts.clear();
        }
        Some(_) | None => texts.retain(|typed| {
            let whole = with_body(&restored.document, |body| typed.is_put_in(body));
            match whole.filter(|whole| all_are_in(std::slice::from_ref(typed), whole)) {
                Some(whole) => {
                    restored.document = whole;
                    false
                }
                None => true,
            }
        }),
    }
    for typed in names.into_iter().chain(texts) {
        restored.keep(typed);
    }
    restored
}

impl Restored {
    fn keep(&mut self, typed: Typed) {
        let slot = (1_u32..)
            .filter_map(|number| {
                SecretSlot::parse(&format!("{WITHOUT_A_PLACE}{number}/{}", typed.key)).ok()
            })
            .find(|slot| !self.without_a_place.contains_key(slot))
            .expect("numbers never run out before memory does");
        self.without_a_place.insert(slot, typed.text);
    }
}

struct Typed {
    key: String,
    text: SecretValue,
}

impl Typed {
    fn name_is_put_in(&self, document: &mut Document) -> bool {
        let stand_in = self.key.strip_prefix(NAME);
        let variable = document.variables_mut().and_then(|variables| {
            variables
                .iter_mut()
                .find(|v| Some(v.name.as_str()) == stand_in)
        });
        match (variable, VarName::parse(self.text.expose())) {
            (Some(variable), Ok(name)) => {
                variable.name = name;
                true
            }
            _ => false,
        }
    }

    fn is_put_in(&self, body: &mut Value) -> bool {
        let Some((pointer, value)) = self.place(body) else {
            return false;
        };
        let Some(place) = place_at(body, &pointer) else {
            return false;
        };
        let is_free = place.is_null() || place.as_str() == Some("");
        if is_free {
            *place = value.clone();
        }
        *place == value
    }

    fn place(&self, body: &Value) -> Option<(String, Value)> {
        let text = || Value::String(self.text.expose().to_owned());
        if let Some(key) = self.key.strip_prefix(FIELD) {
            return Some((pointer_from(key)?, text()));
        }
        if let Some(key) = self.key.strip_prefix(NUMBER) {
            let number = serde_json::from_str(self.text.expose()).ok()?;
            return Some((pointer_from(key)?, Value::Number(number)));
        }
        let (earlier, name) = self.key.strip_prefix(VALUE)?.split_once('/')?;
        let variables = body.get("variables")?.as_array()?;
        let (index, _) = variables
            .iter()
            .enumerate()
            .filter(|(_, variable)| variable.get("name").and_then(Value::as_str) == Some(name))
            .nth(earlier.parse().ok()?)?;
        Some((format!("/variables/{index}/value"), text()))
    }
}

fn all_are_in(texts: &[Typed], document: &Document) -> bool {
    let body = body_of(document);
    texts.iter().all(|typed| {
        typed
            .place(&body)
            .is_some_and(|(pointer, value)| body.pointer(&pointer) == Some(&value))
    })
}

fn place_at<'a>(body: &'a mut Value, pointer: &str) -> Option<&'a mut Value> {
    let mut place = body;
    for step in pointer.split('/').skip(1) {
        let is_a_number = !step.is_empty() && step.bytes().all(|byte| byte.is_ascii_digit());
        if place.is_null() && !is_a_number {
            *place = Value::Object(Map::new());
        }
        place = match place {
            Value::Object(fields) => {
                let key = step.replace("~1", "/").replace("~0", "~");
                fields.entry(key).or_insert(Value::Null)
            }
            Value::Array(items) => items.get_mut(step.parse::<usize>().ok()?)?,
            Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => return None,
        };
    }
    Some(place)
}

fn slot_of(field: &TextField) -> SecretSlot {
    if let (FieldKind::VariableValue, Some(name)) = (field.kind, &field.hint) {
        let earlier = field.earlier_of_this_name;
        return typed_slot(VALUE, &format!("{earlier}/{name}"));
    }
    let area = if field.is_a_number { NUMBER } else { FIELD };
    let hint = escaped(field.hint.as_deref().unwrap_or_default());
    typed_slot(area, &format!("{}{HINT}{hint}", key_of(&field.pointer)))
}

fn typed_slot(area: &str, key: &str) -> SecretSlot {
    SecretSlot::parse(&format!("{TYPED}{area}{key}")).expect("a key has no control characters")
}

fn key_of(pointer: &str) -> String {
    let key = pointer.strip_prefix('/').unwrap_or(pointer);
    if key.is_empty() {
        return NO_KEY.to_owned();
    }
    escaped(key)
}

fn escaped(text: &str) -> String {
    text.chars().fold(String::new(), |mut key, character| {
        if character.is_control() || character == '%' {
            key.push_str(&format!("%{:x};", u32::from(character)));
        } else {
            key.push(character);
        }
        key
    })
}

fn pointer_from(key: &str) -> Option<String> {
    let (key, _) = key.split_once(HINT).unwrap_or((key, ""));
    if key == NO_KEY {
        return Some("/".to_owned());
    }
    Some(format!("/{}", unescaped(key)?))
}

fn unescaped(key: &str) -> Option<String> {
    let mut parts = key.split('%');
    let mut text = parts.next()?.to_owned();
    for part in parts {
        let (code, rest) = part.split_once(';')?;
        text.push(char::from_u32(u32::from_str_radix(code, 16).ok()?)?);
        text.push_str(rest);
    }
    Some(text)
}

pub fn hint_of(slot: &SecretSlot) -> Option<String> {
    let slot = slot.as_str();
    let kept = slot.strip_prefix(WITHOUT_A_PLACE);
    let kept = kept.and_then(|kept| Some(kept.split_once('/')?.1));
    let key = kept.or_else(|| slot.strip_prefix(TYPED)).unwrap_or(slot);
    if let Some(value) = key.strip_prefix(VALUE) {
        return value.split_once('/').map(|(_, name)| name.to_owned());
    }
    if [NAME, OVER_A_SCRIPT, SCRIPT_WROTE_LAST]
        .iter()
        .any(|area| key.starts_with(area))
    {
        return None;
    }
    match key.split_once(HINT) {
        Some((_, hint)) => unescaped(hint).filter(|hint| !hint.is_empty()),
        None => key.rsplit('/').next().map(str::to_owned),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Document {
        serde_json::from_str(text).unwrap()
    }

    fn parked(texts: &[(&str, &str)]) -> SecretMap {
        texts
            .iter()
            .map(|(slot, text)| (SecretSlot::parse(slot).unwrap(), SecretValue::new(*text)))
            .collect()
    }

    #[test]
    fn a_text_whose_place_is_gone_is_kept() {
        let document = read(
            r#"{"collection":{"name":"typed by hand","auth":{"pin":true},"variables":[{"name":"a","value":"1"},{"name":"b","secret":true}]}}"#,
        );
        let kept = [
            ("typed/field/name", "other name"),
            ("typed/field/auth/pin", "a pin"),
            ("typed/field/auth/more/0/value", "one of a list"),
            ("typed/field/variables/7/description", "description"),
            ("typed/field/scripts/new/deep", "new script field"),
            ("typed/number/auth/port", "not a number"),
            ("typed/value/0/a", "another value"),
            ("typed/value/0/b", "value of a secret"),
            ("typed/value/1/a", "second a"),
            (
                "typed/field/variables/1/value",
                "value of a secret by index",
            ),
            ("typed/field/variables/0/source/deep", "wrong shape"),
            ("typed/name/hidden_name_1", "name"),
            ("typed/5f3a", "an older key"),
        ];
        let mut secrets = parked(&kept);
        secrets.extend(parked(&[
            ("variables/b", "labelled"),
            ("typed/field/variables/0/description", "placed"),
            ("typed/field/variables/0/origin", "typed"),
            ("without_a_place/1/value/0/a", "kept before"),
        ]));
        let restored = put_secrets_back(&document, secrets);
        assert_eq!(restored.edited, parked(&[("variables/b", "labelled")]));
        let mut wanted = document;
        wanted.variables_mut().unwrap()[0].description = "placed".to_owned();
        let texts: BTreeSet<&str> = restored
            .without_a_place
            .values()
            .map(SecretValue::expose)
            .collect();
        let is_in_the_document = |text: &str| {
            serde_json::to_string(&restored.document)
                .unwrap()
                .contains(text)
        };
        for (slot, text) in kept {
            assert!(texts.contains(text) || is_in_the_document(text), "{slot}");
        }
        assert!(texts.contains("kept before"));
        assert!(texts.contains("typed"), "the document does not write it");
        assert_eq!(restored.document.variables(), wanted.variables());

        let again = put_secrets_back(&restored.document, restored.without_a_place.clone());
        assert_eq!(
            again,
            Restored {
                edited: SecretMap::new(),
                ..restored
            }
        );
    }

    #[test]
    fn a_hidden_name_that_no_longer_is_a_name_stays_with_the_secrets() {
        let mut secrets = parked(&[
            ("typed/over_a_script/0", "a"),
            ("typed/over_a_script/1", " not a name "),
            ("typed/name/hidden_name_1", "b"),
        ]);
        let names = take_names_back(NameList::TypedOverScripts, &mut secrets);
        assert_eq!(names, BTreeSet::from([VarName::parse("a").unwrap()]));
        let left = [
            ("typed/over_a_script/1", " not a name "),
            ("typed/name/hidden_name_1", "b"),
        ];
        assert_eq!(secrets, parked(&left));
    }

    #[test]
    fn a_slot_gives_the_name_that_its_text_was_judged_by() {
        for (slot, hint) in [
            ("typed/value/0/api_key/prod", Some("api_key/prod")),
            (
                "without_a_place/7/value/12/api_key/prod",
                Some("api_key/prod"),
            ),
            (
                "typed/field/auth/more/0/value%=X-Api%25;/Key",
                Some("X-Api%/Key"),
            ),
            ("without_a_place/7/field/auth/a~1b%=a/b", Some("a/b")),
            ("typed/number/auth/pin%=pin", Some("pin")),
            ("typed/field/scripts/before_request%=", None),
            ("typed/field/auth/password", Some("password")),
            ("typed/name/hidden_name_1", None),
            ("typed/over_a_script/0", None),
        ] {
            let slot = SecretSlot::parse(slot).unwrap();
            assert_eq!(hint_of(&slot).as_deref(), hint, "{slot:?}");
        }
    }

    #[test]
    fn a_key_leads_back_to_its_place() {
        for pointer in ["/", "//", "/a/0/b", "/50%/a\n;%a;", "/~0~1/é"] {
            let slot = typed_slot(FIELD, &key_of(pointer));
            let key = slot.as_str().strip_prefix("typed/field/").unwrap();
            assert_eq!(pointer_from(key).as_deref(), Some(pointer));
        }
    }
}
