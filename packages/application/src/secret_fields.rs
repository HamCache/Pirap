use pirap_domain::request::AuthKind;
use pirap_domain::{Document, SecretField, SecretMap, SecretSlot, SecretValue};

const CLEARED: &str = "cleared/";

fn cleared(slot: &SecretSlot) -> SecretSlot {
    SecretSlot::parse(&format!("{CLEARED}{slot}")).expect("a slot fits in a slot")
}

pub fn value_of<'a>(
    slot: &SecretSlot,
    edited: &'a SecretMap,
    stored: &'a SecretMap,
) -> Option<&'a SecretValue> {
    let in_the_file = || {
        let is_cleared = edited.contains_key(&cleared(slot));
        (!is_cleared).then(|| stored.get(slot)).flatten()
    };
    edited.get(slot).or_else(in_the_file)
}

pub fn put(slot: &SecretSlot, value: SecretValue, edited: &mut SecretMap, stored: &SecretMap) {
    edited.remove(slot);
    edited.remove(&cleared(slot));
    if value.expose().is_empty() {
        if stored.contains_key(slot) {
            edited.insert(cleared(slot), SecretValue::new(""));
        }
    } else if stored.get(slot) != Some(&value) {
        edited.insert(slot.clone(), value);
    }
}

pub fn keep_apart(
    document: &mut Document,
    before: &Document,
    edited: &mut SecretMap,
    stored: &SecretMap,
) {
    let before = before.secret_fields();
    for field in document.secret_fields() {
        let old = before.iter().find(|old| old.slot == field.slot);
        let had_a_text = old.is_some_and(|old| old.text.is_some());
        let is_changed = old.is_none_or(|old| old.text != field.text);
        let is_emptied = is_changed && (field.text.is_some() || had_a_text);
        if field.is_filled_by_a_variable() {
            edited.remove(&field.slot);
        } else if field.is_typed() || is_emptied {
            let text = field.text.unwrap_or_default();
            put(&field.slot, SecretValue::new(text), edited, stored);
            document.set_secret_field(&field.slot, None);
        }
    }
}

pub fn typed_in(document: &Document) -> SecretMap {
    let fields = document.secret_fields().into_iter();
    let typed = fields.filter(SecretField::is_typed);
    typed
        .filter_map(|field| Some((field.slot, SecretValue::new(field.text?))))
        .collect()
}

pub fn asks_for_a_token(document: &Document) -> bool {
    let kind = document.auth().and_then(|auth| AuthKind::of(auth).ok());
    matches!(kind, Some(AuthKind::OAuth2 | AuthKind::OpenIdConnect))
}
