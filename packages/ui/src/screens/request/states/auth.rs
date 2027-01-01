use std::time::Instant;

use pirap_application::session::{AuthAbove, FieldState, SecretFieldView, TokenView};
use pirap_application::{LoginProblem, SendProblem};
use pirap_domain::{AuthData, SecretSlot, Timestamp};

use super::{changed, path};
use crate::dev::states::NOW;
use crate::screens::request::model::{RequestModel, TokenModel};
use crate::screens::request::outcome::Reply;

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

pub(super) fn filled(field: &str, variable: &str) -> SecretFieldView {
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

fn token_view(is_there: bool, is_for_this_login: bool) -> TokenView {
    TokenView {
        holder: path("collections/orders/create-order.yaml"),
        is_there,
        is_for_this_login,
        expires_at: is_there.then(|| Timestamp::from_millis(NOW + 3_600_000)),
        can_refresh: is_there,
    }
}

fn logging_in(grant: &str, view: TokenView, getting: Reply) -> RequestModel {
    let mut model = chosen(
        &[
            ("type", "oauth2"),
            ("grant", grant),
            ("auth_url", "https://auth.example.com/authorize"),
            ("token_url", "https://auth.example.com/token"),
            ("callback_url", "http://127.0.0.1:7473/callback"),
            ("client_id", "shop"),
        ],
        vec![
            hidden("client_secret"),
            secret("password", FieldState::Empty),
        ],
    );
    if let Some(page) = &mut model.page {
        page.token = Some(TokenModel {
            view: Some(view),
            getting,
        });
    }
    model
}

fn oauth(grant: &str) -> RequestModel {
    logging_in(grant, token_view(false, false), Reply::NotSent)
}

fn openid() -> RequestModel {
    let mut model = chosen(
        &[
            ("type", "openid_connect"),
            (
                "discovery_url",
                "https://auth.example.com/.well-known/openid-configuration",
            ),
            ("callback_url", "http://127.0.0.1:7473/callback"),
            ("client_id", "shop"),
        ],
        vec![
            secret("client_secret", FieldState::Empty),
            secret("password", FieldState::Empty),
        ],
    );
    if let Some(page) = &mut model.page {
        page.token = Some(TokenModel {
            view: Some(token_view(false, false)),
            getting: Reply::NotSent,
        });
    }
    model
}

fn refused() -> Reply {
    Reply::Failed(SendProblem::Login(LoginProblem::Refused {
        error: "access_denied".to_owned(),
        description: "The user said no".to_owned(),
    }))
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
        "auth-oauth2" => oauth("authorization_code_pkce"),
        "auth-oauth2-client" => oauth("client_credentials"),
        "auth-oauth2-password" => oauth("password"),
        "auth-oauth2-implicit" => oauth("implicit"),
        "auth-openid" => openid(),
        "auth-token-waiting" => logging_in(
            "client_credentials",
            token_view(false, false),
            Reply::Sending {
                since: Instant::now(),
            },
        ),
        "auth-token-waiting-browser" => logging_in(
            "implicit",
            token_view(false, false),
            Reply::Sending {
                since: Instant::now(),
            },
        ),
        "auth-token-got" => {
            logging_in("client_credentials", token_view(true, true), Reply::NotSent)
        }
        "auth-token-other" => logging_in(
            "client_credentials",
            token_view(true, false),
            Reply::NotSent,
        ),
        "auth-token-refused" => logging_in("implicit", token_view(false, false), refused()),
        "auth-token-stopped" => logging_in(
            "client_credentials",
            token_view(false, false),
            Reply::Stopped,
        ),
        _ => return None,
    })
}
