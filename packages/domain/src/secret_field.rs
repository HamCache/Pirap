use crate::document::{AuthData, Document};
use crate::request::{AuthKind, ClientCertificate, ProxyChoice};
use crate::secret::SecretSlot;
use crate::template::is_only_a_placeholder;
use serde_json::Value;

#[derive(Clone, PartialEq, Eq)]
pub struct SecretField {
    pub slot: SecretSlot,
    pub text: Option<String>,
}

impl SecretField {
    pub fn is_typed(&self) -> bool {
        let text = self.text.as_deref().unwrap_or_default();
        !text.is_empty() && !is_only_a_placeholder(text)
    }

    pub fn is_filled_by_a_variable(&self) -> bool {
        self.text.as_deref().is_some_and(is_only_a_placeholder)
    }
}

impl Document {
    pub fn auth(&self) -> Option<&AuthData> {
        match self {
            Self::Collection(group) | Self::Folder(group) => group.auth.as_ref(),
            Self::Request(request) => request.auth.as_ref(),
            Self::Workspace(_) | Self::Globals(_) | Self::Environment(_) => None,
        }
    }

    fn auth_mut(&mut self) -> Option<&mut AuthData> {
        match self {
            Self::Collection(group) | Self::Folder(group) => group.auth.as_mut(),
            Self::Request(request) => request.auth.as_mut(),
            Self::Workspace(_) | Self::Globals(_) | Self::Environment(_) => None,
        }
    }

    pub fn secret_fields(&self) -> Vec<SecretField> {
        let in_auth = self.auth().into_iter().flat_map(|auth| {
            let kind = AuthKind::of(auth).unwrap_or(AuthKind::None);
            kind.secret_fields().iter().map(|name| SecretField {
                slot: SecretSlot::auth_field(name),
                text: auth.0.get(*name).and_then(text_of),
            })
        });
        let server = self.proxy().and_then(ProxyChoice::server);
        let password = server.map(|server| (SecretSlot::proxy_password(), &*server.password));
        let in_settings = password.into_iter().chain(self.passphrases());
        let in_settings = in_settings.map(|(slot, text)| SecretField {
            slot,
            text: (!text.is_empty()).then(|| text.to_owned()),
        });
        in_auth.chain(in_settings).collect()
    }

    pub fn set_secret_field(&mut self, slot: &SecretSlot, text: Option<String>) {
        let field = self
            .auth()
            .and_then(|auth| AuthKind::of(auth).ok())
            .and_then(|kind| {
                let mut fields = kind.secret_fields().iter();
                fields.find(|name| SecretSlot::auth_field(name) == *slot)
            });
        if let (Some(field), Some(auth)) = (field, self.auth_mut()) {
            match text {
                Some(text) => auth.0.insert((*field).to_owned(), Value::String(text)),
                None => auth.0.shift_remove(*field),
            };
            return;
        }
        let places = if *slot == SecretSlot::proxy_password() {
            let server = self.proxy_mut().and_then(ProxyChoice::server_mut);
            server
                .map(|server| &mut server.password)
                .into_iter()
                .collect()
        } else {
            self.passphrases_mut(slot)
        };
        let text = text.unwrap_or_default();
        for place in places {
            place.clone_from(&text);
        }
    }

    fn passphrases_mut(&mut self, slot: &SecretSlot) -> Vec<&mut String> {
        match self {
            Self::Collection(group) | Self::Folder(group) => {
                let rows = group.client_certificates.iter_mut();
                rows.filter(|row| SecretSlot::certificate_of_a_row(&row.id) == *slot)
                    .map(|row| &mut row.passphrase)
                    .collect()
            }
            Self::Request(request) => {
                let certificate = request.settings.client_certificate.as_mut();
                certificate
                    .filter(|certificate| certificate.passphrase_slot() == *slot)
                    .map(ClientCertificate::passphrase_mut)
                    .into_iter()
                    .collect()
            }
            Self::Workspace(_) | Self::Globals(_) | Self::Environment(_) => Vec::new(),
        }
    }

    fn passphrases(&self) -> Vec<(SecretSlot, &str)> {
        match self {
            Self::Collection(group) | Self::Folder(group) => {
                let rows = group.client_certificates.iter();
                rows.map(|row| {
                    let slot = SecretSlot::certificate_of_a_row(&row.id);
                    (slot, row.passphrase.as_str())
                })
                .collect()
            }
            Self::Request(request) => {
                let certificate = request.settings.client_certificate.iter();
                certificate
                    .map(|certificate| (certificate.passphrase_slot(), certificate.passphrase()))
                    .collect()
            }
            Self::Workspace(_) | Self::Globals(_) | Self::Environment(_) => Vec::new(),
        }
    }
}

fn text_of(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Null | Value::Bool(_) | Value::Array(_) | Value::Object(_) => None,
    }
}

impl AuthData {
    pub fn text(&self, field: &str) -> Option<String> {
        match self.0.get(field)? {
            Value::Bool(is_on) => Some(is_on.to_string()),
            other => text_of(other),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(text: &str) -> Document {
        Document::Request(Box::new(serde_json::from_str(text).unwrap()))
    }

    fn fields(document: &Document) -> Vec<(String, Option<String>)> {
        let fields = document.secret_fields().into_iter();
        fields
            .map(|field| (field.slot.to_string(), field.text))
            .collect()
    }

    #[test]
    fn the_kind_of_auth_and_the_settings_decide_which_fields_are_secret() {
        let mut document = request(
            r#"{"auth":{"type":"basic","username":"ann","password":12345},
                "settings":{"proxy":{"custom":{"url":"http://p"}},
                            "client_certificate":{"pfx":{"file":"c.pfx","passphrase":"{{pass}}"}}}}"#,
        );
        assert_eq!(
            fields(&document),
            [
                ("auth/password".to_owned(), Some("12345".to_owned())),
                ("proxy/password".to_owned(), None),
                (
                    "certificate/pfx_passphrase".to_owned(),
                    Some("{{pass}}".to_owned())
                ),
            ]
        );
        for field in document.secret_fields() {
            document.set_secret_field(&field.slot, Some(format!("new {}", field.slot)));
        }
        for (slot, text) in fields(&document) {
            assert_eq!(text, Some(format!("new {slot}")));
        }
        for field in document.secret_fields() {
            document.set_secret_field(&field.slot, None);
        }
        assert!(fields(&document).iter().all(|(_, text)| text.is_none()));
        assert_eq!(document.auth().unwrap().text("username").unwrap(), "ann");
    }

    #[test]
    fn a_group_has_a_secret_for_its_proxy_and_for_each_certificate() {
        let text = r#"{"auth":{"type":"bearer"},"proxy":{"custom":{"url":"http://p"}},
            "client_certificates":[{"id":"c1","host":"a.test","kind":"pem"},
                                   {"id":"c2","host":"b.test","kind":"pfx","passphrase":"{{pass}}"}]}"#;
        for of in [Document::Collection, Document::Folder] {
            let mut document = of(serde_json::from_str(text).unwrap());
            let slots: Vec<String> = fields(&document)
                .into_iter()
                .map(|(slot, _)| slot)
                .collect();
            let expected = [
                "auth/token",
                "proxy/password",
                "certificate/c1",
                "certificate/c2",
            ];
            assert_eq!(slots, expected);
            assert_eq!(fields(&document)[3].1.as_deref(), Some("{{pass}}"));
            for field in document.secret_fields() {
                assert!(field.slot.is_of_a_field());
                document.set_secret_field(&field.slot, Some(format!("new {}", field.slot)));
            }
            for (slot, text) in fields(&document) {
                assert_eq!(text, Some(format!("new {slot}")));
            }
        }
    }

    #[test]
    fn rows_that_share_an_id_are_changed_together() {
        let text = r#"{"client_certificates":[
            {"id":"c1","host":"a.test","kind":"pem"},
            {"id":"c1","host":"b.test","kind":"pfx","passphrase":"made-up-words"}]}"#;
        let mut document = Document::Collection(serde_json::from_str(text).unwrap());
        let slot = document.secret_fields()[1].slot.clone();
        document.set_secret_field(&slot, None);
        assert!(fields(&document).iter().all(|(_, text)| text.is_none()));
    }

    #[test]
    fn an_auth_of_a_newer_app_has_no_known_fields() {
        assert_eq!(
            fields(&request(r#"{"auth":{"type":"future","token":"a"}}"#)),
            []
        );
        assert_eq!(fields(&request("{}")), []);
    }
}
