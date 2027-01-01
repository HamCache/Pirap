use gpui_kit::base::TestSupportExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Rgba, Role, SharedString, div, px};
use pirap_application::ports::CallbackError;
use pirap_application::{LoginProblem, SendProblem};
use pirap_components::{Button, Named as _, words};
use pirap_domain::request::{AuthKind, OAuth2Grant, Place, Request, TokenChoice};
use pirap_text::{Moment, Msg};
use pirap_themes::tokens;

use super::fields::{Choosing, Field, Typed, line, line_of, secret, switch, text_of};
use super::kinds::Form;
use crate::screens::request::RequestScreen;
use crate::screens::request::model::{Page, RequestCommand, TokenCommand, TokenModel};
use crate::screens::request::outcome::Reply;

const CALLBACK_URL: &str = "http://127.0.0.1:7473/callback";

pub(super) fn starting_fields(kind: AuthKind) -> Option<(&'static str, &'static str)> {
    let takes_a_token = matches!(kind, AuthKind::OAuth2 | AuthKind::OpenIdConnect);
    takes_a_token.then_some(("callback_url", CALLBACK_URL))
}

pub(super) fn placeholder(key: &str, cx: &App) -> Option<SharedString> {
    let example = match key {
        "auth_url" => "https://auth.example.com/authorize",
        "token_url" => "https://auth.example.com/token",
        "discovery_url" => "https://auth.example.com/.well-known/openid-configuration",
        "scope" => "orders:read orders:write",
        "state" => return Some(Msg::AuthStateMade.text(cx)),
        _ => return None,
    };
    Some(example.into())
}

fn grant_of(request: &Request) -> OAuth2Grant {
    let usual = OAuth2Grant::AuthorizationCodeWithPkce;
    OAuth2Grant::from_key(&text_of(request, "grant", usual.key())).unwrap_or(usual)
}

fn goes_to_the_browser(grant: OAuth2Grant) -> bool {
    match grant {
        OAuth2Grant::AuthorizationCodeWithPkce
        | OAuth2Grant::AuthorizationCode
        | OAuth2Grant::Implicit => true,
        OAuth2Grant::ClientCredentials | OAuth2Grant::Password => false,
    }
}

fn grant_choice(grant: OAuth2Grant) -> Choosing {
    let (title, about) = match grant {
        OAuth2Grant::AuthorizationCodeWithPkce => {
            ("Authorization Code + PKCE", Msg::AuthGrantPkceAbout)
        }
        OAuth2Grant::AuthorizationCode => ("Authorization Code", Msg::AuthGrantCodeAbout),
        OAuth2Grant::ClientCredentials => ("Client Credentials", Msg::AuthGrantClientAbout),
        OAuth2Grant::Password => ("Password Credentials", Msg::AuthGrantPasswordAbout),
        OAuth2Grant::Implicit => ("Implicit", Msg::AuthGrantImplicitAbout),
    };
    Choosing {
        value: grant.key(),
        title: title.into(),
        about,
    }
}

fn choosing(value: &'static str, title: impl Into<SharedString>, about: Msg) -> Choosing {
    Choosing {
        value,
        title: title.into(),
        about,
    }
}

fn pick(
    key: &'static str,
    label: impl Into<SharedString>,
    usual: &'static str,
    choices: Vec<Choosing>,
) -> Field {
    Field::Pick {
        key,
        label: label.into(),
        usual,
        choices,
    }
}

fn client_place(cx: &App) -> Field {
    Field::Either {
        key: "sends_client_in_body",
        label: Msg::AuthSendClient.text(cx),
        off: choosing(
            "header",
            "Basic Auth header",
            Msg::AuthSendClientHeaderAbout,
        ),
        on: choosing("body", "Body", Msg::AuthSendClientBodyAbout),
    }
}

fn challenge_choice() -> Field {
    Field::Either {
        key: "plain_challenge",
        label: "Code challenge".into(),
        off: choosing("s256", "SHA-256", Msg::AuthRecommended),
        on: choosing("plain", "Plain", Msg::AuthPlainChallengeAbout),
    }
}

fn token_choice(cx: &App) -> Field {
    let access = TokenChoice::Access.key();
    let choices = vec![
        choosing(access, "Access token", Msg::AuthAccessTokenAbout),
        choosing(TokenChoice::Id.key(), "ID token", Msg::AuthIdTokenAbout),
    ];
    pick("token", Msg::AuthTokenToUse.text(cx), access, choices)
}

fn token_place(cx: &App) -> Field {
    let choices = vec![
        choosing(Place::Header.key(), "Header", Msg::AuthHeaderAbout),
        choosing(Place::Query.key(), "Query Params", Msg::AuthQueryAbout),
    ];
    pick(
        "place",
        Msg::AuthAddTo.text(cx),
        Place::Header.key(),
        choices,
    )
}

fn client_fields() -> [Field; 2] {
    [
        line("client_id", "Client ID"),
        secret("client_secret", "Client Secret"),
    ]
}

fn callback_field() -> Field {
    line("callback_url", "Callback URL")
}

fn main_fields(kind: AuthKind, grant: OAuth2Grant, cx: &App) -> Vec<Field> {
    let is_openid = kind == AuthKind::OpenIdConnect;
    let is_implicit = grant == OAuth2Grant::Implicit;
    let in_the_browser = goes_to_the_browser(grant);
    let mut fields = Vec::new();
    if is_openid {
        fields.push(line("discovery_url", "Discovery URL"));
    } else {
        let usual = OAuth2Grant::AuthorizationCodeWithPkce.key();
        let grants = OAuth2Grant::ALL.iter().copied().map(grant_choice).collect();
        fields.push(pick("grant", "Grant type", usual, grants));
        if in_the_browser {
            fields.push(line("auth_url", "Auth URL"));
        }
        if !is_implicit {
            fields.push(line("token_url", "Access Token URL"));
        }
    }
    if in_the_browser {
        fields.push(callback_field());
    }
    if grant == OAuth2Grant::Password {
        fields.push(line("username", "Username"));
        fields.push(secret("password", "Password"));
    }
    let [id, client_secret] = client_fields();
    fields.push(id);
    if !is_implicit {
        fields.push(client_secret);
    }
    fields.push(line("scope", "Scope"));
    if is_openid {
        fields.push(token_choice(cx));
    } else {
        if in_the_browser {
            fields.push(line("state", "State"));
        }
        if !is_implicit {
            fields.push(client_place(cx));
        }
    }
    fields.push(token_place(cx));
    if !is_implicit {
        fields.push(switch("refreshes_itself", Msg::AuthRefreshes, true));
    }
    fields
}

fn advanced_fields(kind: AuthKind, grant: OAuth2Grant, request: &Request, cx: &App) -> Vec<Field> {
    let mut fields = Vec::new();
    if text_of(request, "place", Place::Header.key()) == Place::Header.key() {
        fields.push(line_of("prefix", "Header prefix", "Bearer", Typed::Text));
    }
    if grant == OAuth2Grant::Implicit {
        return fields;
    }
    fields.push(line("refresh_url", "Refresh Token URL"));
    if grant == OAuth2Grant::AuthorizationCodeWithPkce {
        fields.push(challenge_choice());
    }
    if kind == AuthKind::OpenIdConnect {
        fields.push(client_place(cx));
    }
    fields.push(Field::Lines {
        key: "more_token_fields",
        label: Msg::AuthMoreFields.text(cx),
        about: Msg::AuthMoreFieldsAbout,
    });
    fields
}

pub(super) fn of(kind: AuthKind, request: &Request, cx: &App) -> Option<Form> {
    starting_fields(kind)?;
    let grant = grant_of(request);
    Some(Form {
        main: main_fields(kind, grant, cx),
        advanced: advanced_fields(kind, grant, request, cx),
    })
}

fn not_filled(field: &str) -> &str {
    match field {
        "client_id" => "Client ID",
        "auth_url" => "Auth URL",
        "token_url" => "Access Token URL",
        "callback_url" => "Callback URL",
        "discovery_url" => "Discovery URL",
        other => other,
    }
}

fn why_refused(error: &str, description: &str) -> Msg {
    let reason = if description.is_empty() {
        error.to_owned()
    } else {
        format!("{error}: {description}")
    };
    Msg::AuthTokenRefused { reason }
}

fn of_a_login(problem: &LoginProblem) -> Msg {
    let reason = || problem.to_string();
    match problem {
        LoginProblem::Refused { error, description } => why_refused(error, description),
        LoginProblem::NotFilled(field) => Msg::AuthTokenFill {
            field: not_filled(field).to_owned(),
        },
        LoginProblem::BadCallback => Msg::AuthTokenBadCallback,
        LoginProblem::Callback(CallbackError::PortTaken(port)) => Msg::AuthTokenPortTaken {
            port: port.to_string(),
        },
        LoginProblem::Browser(_) => Msg::AuthTokenNoBrowser,
        LoginProblem::WrongState => Msg::AuthTokenWrongState,
        LoginProblem::WrongIssuer => Msg::AuthTokenWrongIssuer,
        LoginProblem::WrongIdToken => Msg::AuthTokenWrongIdToken,
        LoginProblem::BadDiscovery => Msg::AuthTokenBadDiscovery,
        LoginProblem::NoToken { status } => Msg::AuthTokenNone {
            status: status.to_string(),
        },
        LoginProblem::NotAnswered(_) => Msg::AuthTokenNotAnswered { reason: reason() },
        LoginProblem::Callback(CallbackError::Stopped | CallbackError::Failed(_))
        | LoginProblem::BadAddress(_)
        | LoginProblem::NoLogin
        | LoginProblem::NeedsToken
        | LoginProblem::TokenIsOver
        | LoginProblem::Stopped => Msg::AuthTokenFailed { reason: reason() },
    }
}

fn why_not(problem: &SendProblem) -> Msg {
    match problem {
        SendProblem::Login(problem) => of_a_login(problem),
        SendProblem::NotAgreed(_) => Msg::AuthTokenNotAgreed,
        other => Msg::AuthTokenFailed {
            reason: other.to_string(),
        },
    }
}

fn kept_token(token: &TokenModel, page: &Page, cx: &App) -> Option<SharedString> {
    let view = token.view.as_ref()?;
    if !view.is_there {
        return Some(Msg::AuthNoToken.text(cx));
    }
    if !view.is_for_this_login {
        return Some(Msg::AuthTokenOfAnother.text(cx));
    }
    let got = match &page.around.environment {
        Some(name) => Msg::AuthTokenGotFor { name: name.clone() },
        None => Msg::AuthTokenGot,
    };
    let Some(end) = view.expires_at else {
        return Some(got.text(cx));
    };
    let end = Moment::new(end, cx);
    let when = format!("{} {}", end.date(cx), end.hour_and_minute());
    let until = Msg::AuthTokenUntil { when }.text(cx);
    Some(format!("{} {until}", got.text(cx)).into())
}

fn ask(button: Button, command: TokenCommand, cx: &mut Context<RequestScreen>) -> Button {
    let command = RequestCommand::Token(command);
    button.on_click(cx.listener(move |screen, _, _, cx| screen.send(command.clone(), cx)))
}

fn buttons(token: &TokenModel, page: &Page, cx: &mut Context<RequestScreen>) -> Vec<Button> {
    let path = &page.item.path;
    if token.getting.is_sending() {
        let stop = Button::new("auth-get-token", Msg::AuthTokenStop.text(cx));
        return vec![ask(stop, TokenCommand::Stop(path.clone()), cx)];
    }
    let get = Button::new("auth-get-token", Msg::AuthGetToken.text(cx)).primary();
    let mut buttons = vec![ask(get, TokenCommand::Get(path.clone()), cx)];
    if token.view.as_ref().is_some_and(|view| view.is_there) {
        let forget = Button::new("auth-forget-token", Msg::AuthForgetToken.text(cx));
        buttons.push(ask(forget, TokenCommand::Forget(path.clone()), cx));
    }
    buttons
}

fn status(token: &TokenModel, page: &Page, cx: &App) -> Option<SharedString> {
    if !token.getting.is_sending() {
        return kept_token(token, page, cx);
    }
    let inherited = page.around.auth_above.as_ref().map(|above| &above.auth);
    let auth = page.request.auth.as_ref().or(inherited);
    let grant = auth.and_then(|auth| auth.text("grant"));
    let grant = grant.and_then(|key| OAuth2Grant::from_key(&key));
    let waits_for = if grant.is_none_or(goes_to_the_browser) {
        Msg::AuthWaitingForBrowser
    } else {
        Msg::AuthAskingForToken
    };
    Some(waits_for.text(cx))
}

fn problem(token: &TokenModel, cx: &App) -> Option<(SharedString, bool)> {
    match &token.getting {
        Reply::Failed(problem) => Some((why_not(problem).text(cx), true)),
        Reply::Stopped | Reply::StoppedBeforeSending => {
            Some((Msg::AuthTokenStopped.text(cx), false))
        }
        Reply::NotSent | Reply::Sending { .. } | Reply::Answered(_) | Reply::NoSchema(_) => None,
    }
}

fn said(id: &'static str, text: SharedString, color: Rgba) -> impl IntoElement {
    div()
        .id(id)
        .test_support()
        .role(Role::Status)
        .named(text.clone())
        .min_w_0()
        .text_color(color)
        .child(words(text))
}

pub(super) fn token_row(page: &Page, cx: &mut Context<RequestScreen>) -> Option<AnyElement> {
    let token = page.token.as_ref()?;
    let buttons = buttons(token, page, cx);
    let colors = tokens(cx);
    let status = status(token, page, cx).map(|text| said("auth-token-status", text, colors.muted));
    let problem = problem(token, cx).map(|(text, is_wrong)| {
        let color = if is_wrong { colors.red } else { colors.muted };
        said("auth-token-problem", text, color)
    });
    let row = div()
        .flex()
        .flex_1()
        .min_w_0()
        .flex_col()
        .gap(px(6.))
        .child(div().flex().items_center().gap(px(8.)).children(buttons))
        .children(status)
        .children(problem);
    Some(row.into_any_element())
}
