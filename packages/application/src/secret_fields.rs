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
        let is_kept = !is_cleared(slot, edited);
        is_kept.then(|| stored.get(slot)).flatten()
    };
    let value = edited.get(slot).or_else(in_the_file);
    value.filter(|value| !value.expose().is_empty())
}

pub fn is_cleared(slot: &SecretSlot, edited: &SecretMap) -> bool {
    edited.contains_key(&cleared(slot))
}

pub fn forget_edit(slot: &SecretSlot, edited: &mut SecretMap) {
    edited.remove(slot);
    edited.remove(&cleared(slot));
}

pub fn put(slot: &SecretSlot, value: SecretValue, edited: &mut SecretMap, stored: &SecretMap) {
    forget_edit(slot, edited);
    if value.expose().is_empty() {
        if value_of(slot, edited, stored).is_some() {
            edited.insert(cleared(slot), SecretValue::new(""));
        }
    } else if stored.get(slot) != Some(&value) {
        edited.insert(slot.clone(), value);
    }
}

fn one_for_each_slot(fields: Vec<SecretField>) -> Vec<SecretField> {
    let mut chosen: Vec<SecretField> = Vec::new();
    for field in fields {
        match chosen.iter_mut().find(|other| other.slot == field.slot) {
            Some(other) if field.is_typed() || other.text.is_none() => *other = field,
            Some(_) => {}
            None => chosen.push(field),
        }
    }
    chosen
}

pub fn keep_apart(
    document: &mut Document,
    before: &Document,
    edited: &mut SecretMap,
    stored: &SecretMap,
) {
    let before = one_for_each_slot(before.secret_fields());
    for field in one_for_each_slot(document.secret_fields()) {
        let old = before.iter().find(|old| old.slot == field.slot);
        let had_a_text = old.is_some_and(|old| old.text.is_some());
        let is_changed = old.is_none_or(|old| old.text != field.text);
        let is_emptied = is_changed && (field.text.is_some() || had_a_text);
        if field.is_filled_by_a_variable() {
            forget_edit(&field.slot, edited);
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
