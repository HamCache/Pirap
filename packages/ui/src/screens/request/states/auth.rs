use pirap_application::session::{AuthAbove, FieldState, SecretFieldView};
use pirap_domain::{AuthData, SecretSlot};

use super::{changed, path};
use crate::screens::request::model::RequestModel;

fn data(fields: &[(&str, &str)]) -> AuthData {
    let fields = fields.iter();
    AuthData(
        fields
            .map(|&(key, value)| (key.to_owned(), value.into()))
            .collect(),
    )
}

fn secret(field: &str, state: FieldState) -> SecretFieldView {
    SecretFieldView {
        slot: SecretSlot::auth_field(field),
        state,
    }
}

fn filled(field: &str, variable: &str) -> SecretFieldView {
    secret(field, FieldState::FilledByAVariable(variable.to_owned()))
}

fn hidden(field: &str) -> SecretFieldView {
    secret(field, FieldState::OnThisComputer)
}

fn chosen(fields: &[(&str, &str)], secrets: Vec<SecretFieldView>) -> RequestModel {
    changed(|page| {
        page.request.auth = Some(data(fields));
        page.secrets = secrets;
    })
}

pub(super) fn state(name: &str) -> Option<RequestModel> {
    Some(match name {
        "auth" => chosen(
            &[("type", "bearer"), ("token", "{{api_token}}")],
            vec![filled("token", "{{api_token}}")],
        ),
        "auth-hidden" => chosen(
            &[("type", "basic"), ("username", "shop-admin")],
            vec![hidden("password")],
        ),
        "auth-inherit" => changed(|page| {
            page.around.auth_above = Some(AuthAbove {
                path: path("collections/orders/collection.yaml"),
                title: "Orders".to_owned(),
                auth: data(&[("type", "bearer"), ("token", "{{api_token}}")]),
            });
        }),
        "auth-none" => chosen(&[("type", "none")], Vec::new()),
        "auth-api-key" => chosen(
            &[
                ("type", "api_key"),
                ("key", "X-API-Key"),
                ("value", "{{api_token}}"),
            ],
            vec![filled("value", "{{api_token}}")],
        ),
        "auth-jwt" => chosen(
            &[("type", "jwt"), ("payload", "{ \"sub\": \"user-1\" }")],
            vec![hidden("secret")],
        ),
        "auth-digest" => chosen(
            &[("type", "digest"), ("username", "shop-admin")],
            vec![hidden("password")],
        ),
        "auth-oauth1" => chosen(
            &[("type", "oauth1"), ("consumer_key", "shop")],
            vec![
                hidden("consumer_secret"),
                secret("token_secret", FieldState::Empty),
                secret("private_key", FieldState::Empty),
            ],
        ),
        "auth-aws" => chosen(
            &[
                ("type", "aws_signature"),
                ("region", "ap-southeast-1"),
                ("service", "execute-api"),
            ],
            vec![
                hidden("secret_key"),
                secret("session_token", FieldState::Empty),
            ],
        ),
        "auth-ntlm" => chosen(
            &[("type", "ntlm"), ("username", "shop-admin")],
            vec![hidden("password")],
        ),
        "auth-hawk" => chosen(&[("type", "hawk"), ("id", "shop")], vec![hidden("key")]),
        "auth-edgegrid" => chosen(
            &[("type", "akamai_edgegrid")],
            vec![
                hidden("access_token"),
                hidden("client_token"),
                hidden("client_secret"),
            ],
        ),
        _ => return None,
    })
}
