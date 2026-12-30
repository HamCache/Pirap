use std::collections::BTreeMap;

use pirap_domain::{ContentHash, Document, Redactor, SecretMap, SecretSlot, SecretValue};

use crate::document_fields::{TextField, with_changed_text};
use crate::secret_finder::SecretFinder;

const TYPED: &str = "typed";

pub fn take_secrets_out(
    document: &Document,
    edited: &SecretMap,
    finder: &SecretFinder,
    known: &Redactor,
) -> (Document, SecretMap) {
    let mut secrets = edited.clone();
    let clean = with_changed_text(document, |field| {
        let is_secret = finder.looks_secret(field.hint.as_deref(), &field.text)
            || known.finds_a_secret_in(&field.text);
        is_secret.then(|| {
            secrets.insert(slot_of(field), SecretValue::new(field.text.clone()));
            String::new()
        })
    });
    (clean, secrets)
}

pub fn put_secrets_back(document: &Document, secrets: SecretMap) -> (Document, SecretMap) {
    let is_typed = |slot: &SecretSlot| {
        let area = slot.as_str().split_once('/').map(|(area, _)| area);
        area == Some(TYPED)
    };
    let (mut typed, edited): (BTreeMap<_, _>, BTreeMap<_, _>) =
        secrets.into_iter().partition(|(slot, _)| is_typed(slot));
    let whole = with_changed_text(document, |field| {
        typed
            .remove(&slot_of(field))
            .map(|text| text.expose().to_owned())
    });
    (whole, edited)
}

fn slot_of(field: &TextField) -> SecretSlot {
    SecretSlot::parse(&format!("{TYPED}/{}", field.draft_key))
        .or_else(|_| {
            let hash = ContentHash::of(field.draft_key.as_bytes());
            SecretSlot::parse(&format!("{TYPED}/{hash}"))
        })
        .expect("a hash is a usable slot name")
}
