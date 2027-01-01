use gpui_kit::{App, SharedString};
use pirap_domain::request::{
    AuthKind, DigestAlgorithm, HawkAlgorithm, JwtAlgorithm, OAuth1Method, Place,
};
use pirap_domain::request::{EdgeGrid, Request};
use pirap_text::Msg;

use super::fields::{Choosing, Field, Typed, block, line, line_of, secret, switch, text_of};

#[derive(Debug, Clone, Default)]
pub(super) struct Form {
    pub main: Vec<Field>,
    pub advanced: Vec<Field>,
}

fn form(main: impl IntoIterator<Item = Field>, advanced: impl IntoIterator<Item = Field>) -> Form {
    Form {
        main: main.into_iter().collect(),
        advanced: advanced.into_iter().collect(),
    }
}

pub(super) fn title(kind: AuthKind) -> &'static str {
    match kind {
        AuthKind::None => "No Auth",
        AuthKind::Bearer => "Bearer Token",
        AuthKind::Basic => "Basic Auth",
        AuthKind::ApiKey => "API Key",
        AuthKind::Jwt => "JWT Bearer",
        AuthKind::OAuth2 => "OAuth 2.0",
        AuthKind::OpenIdConnect => "OpenID Connect",
        AuthKind::Digest => "Digest Auth",
        AuthKind::OAuth1 => "OAuth 1.0",
        AuthKind::AwsSignature => "AWS Signature",
        AuthKind::Ntlm => "NTLM",
        AuthKind::Hawk => "Hawk",
        AuthKind::EdgeGrid => "Akamai EdgeGrid",
    }
}

pub(super) fn about(kind: AuthKind) -> Msg {
    match kind {
        AuthKind::None => Msg::AuthNoneAbout,
        AuthKind::Bearer => Msg::AuthBearerAbout,
        AuthKind::Basic => Msg::AuthBasicAbout,
        AuthKind::ApiKey => Msg::AuthApiKeyAbout,
        AuthKind::Jwt => Msg::AuthJwtAbout,
        AuthKind::OAuth2 => Msg::AuthOauth2About,
        AuthKind::OpenIdConnect => Msg::AuthOpenidAbout,
        AuthKind::Digest => Msg::AuthDigestAbout,
        AuthKind::OAuth1 => Msg::AuthOauth1About,
        AuthKind::AwsSignature => Msg::AuthAwsAbout,
        AuthKind::Ntlm => Msg::AuthNtlmAbout,
        AuthKind::Hawk => Msg::AuthHawkAbout,
        AuthKind::EdgeGrid => Msg::AuthEdgegridAbout,
    }
}

fn choosing(value: &'static str, title: &'static str, about: Msg) -> Choosing {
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
    choices: impl IntoIterator<Item = Choosing>,
) -> Field {
    Field::Pick {
        key,
        label: label.into(),
        usual,
        choices: choices.into_iter().collect(),
    }
}

fn place_choice(place: Place) -> Choosing {
    let (title, about) = match place {
        Place::Header => ("Header", Msg::AuthHeaderAbout),
        Place::Query => ("Query Params", Msg::AuthQueryAbout),
        Place::Cookie => ("Cookie", Msg::AuthCookieAbout),
    };
    choosing(place.key(), title, about)
}

fn add_to(places: &[Place], cx: &App) -> Field {
    let choices = places.iter().copied().map(place_choice);
    pick(
        "place",
        Msg::AuthAddTo.text(cx),
        Place::Header.key(),
        choices,
    )
}

const HEADER_OR_QUERY: [Place; 2] = [Place::Header, Place::Query];

fn is_in_the_header(request: &Request) -> bool {
    text_of(request, "place", Place::Header.key()) == Place::Header.key()
}

pub(super) fn of(kind: AuthKind, request: &Request, cx: &App) -> Form {
    match kind {
        AuthKind::None => Form::default(),
        AuthKind::Bearer => form(
            [
                secret("token", "Token"),
                line_of("prefix", "Prefix", "Bearer", Typed::Text),
            ],
            [],
        ),
        AuthKind::Basic => form(
            [line("username", "Username"), secret("password", "Password")],
            [],
        ),
        AuthKind::ApiKey => form(
            [
                line("key", "Key"),
                secret("value", "Value"),
                add_to(&[Place::Header, Place::Query, Place::Cookie], cx),
            ],
            [],
        ),
        AuthKind::Jwt => jwt(request, cx),
        AuthKind::OAuth2 | AuthKind::OpenIdConnect => form(
            kind.secret_fields().iter().map(|name| secret(name, *name)),
            [],
        ),
        AuthKind::Digest => digest(cx),
        AuthKind::OAuth1 => oauth1(request, cx),
        AuthKind::AwsSignature => form(
            [
                line("access_key", "Access Key"),
                secret("secret_key", "Secret Key"),
                line_of("region", "Region", "us-east-1", Typed::Text),
                line("service", "Service"),
                add_to(&HEADER_OR_QUERY, cx),
            ],
            [secret("session_token", "Session Token")],
        ),
        AuthKind::Ntlm => form(
            [
                line("username", "Username"),
                secret("password", "Password"),
                switch("never_retries", Msg::AuthNeverRetries, false),
            ],
            [line("domain", "Domain"), line("workstation", "Workstation")],
        ),
        AuthKind::Hawk => hawk(),
        AuthKind::EdgeGrid => edge_grid(),
    }
}

fn algorithm_choice(algorithm: JwtAlgorithm) -> Choosing {
    let key = algorithm.key();
    let family = match key.get(..2) {
        Some("HS") => "HMAC",
        Some("RS") => "RSA",
        Some("ES") => "ECDSA",
        _ => "RSA-PSS",
    };
    let about = Msg::AuthAlgorithmAbout {
        family: family.to_owned(),
        hash: format!("SHA-{}", key.get(2..).unwrap_or_default()),
    };
    choosing(key, key, about)
}

fn jwt(request: &Request, cx: &App) -> Form {
    let usual = JwtAlgorithm::Hs256.key();
    let is_shared = text_of(request, "algorithm", usual).starts_with("HS");
    let mut main = vec![add_to(&HEADER_OR_QUERY, cx)];
    if !is_in_the_header(request) {
        let label = Msg::AuthQueryName.text(cx);
        main.push(line_of("query_name", label, "token", Typed::Text));
    }
    let algorithms = JwtAlgorithm::ALL.iter().copied().map(algorithm_choice);
    main.push(pick("algorithm", "Algorithm", usual, algorithms));
    if is_shared {
        main.push(secret("secret", "Secret"));
        main.push(switch("secret_is_base64", Msg::AuthSecretBase64, false));
    } else {
        main.push(secret("secret", "Private Key"));
    }
    main.push(block("payload", "Payload"));
    let prefix = line_of("prefix", "Header prefix", "Bearer", Typed::Text);
    let prefix = is_in_the_header(request).then_some(prefix);
    form(
        main,
        prefix.into_iter().chain([block("headers", "JWT headers")]),
    )
}

fn digest_choice(algorithm: DigestAlgorithm) -> Choosing {
    let about = match algorithm {
        DigestAlgorithm::Md5 => Msg::AuthMd5About,
        DigestAlgorithm::Md5Session => Msg::AuthMd5SessionAbout,
        DigestAlgorithm::Sha256 => Msg::AuthSha256About,
        DigestAlgorithm::Sha256Session => Msg::AuthSha256SessionAbout,
        DigestAlgorithm::Sha512Half => Msg::AuthSha512About,
        DigestAlgorithm::Sha512HalfSession => Msg::AuthSha512SessionAbout,
    };
    choosing(algorithm.key(), algorithm.key(), about)
}

fn digest(cx: &App) -> Form {
    let automatic = Choosing {
        value: "",
        title: Msg::AuthAutomatic.text(cx),
        about: Msg::AuthAutomaticAbout,
    };
    let algorithms = DigestAlgorithm::ALL.iter().copied().map(digest_choice);
    form(
        [
            line("username", "Username"),
            secret("password", "Password"),
            switch("never_retries", Msg::AuthNeverRetries, false),
        ],
        [
            line("realm", "Realm"),
            line("nonce", "Nonce"),
            pick(
                "algorithm",
                "Algorithm",
                "",
                std::iter::once(automatic).chain(algorithms),
            ),
            line("qop", "qop"),
            line("nonce_count", "Nonce Count"),
            line("client_nonce", "Client Nonce"),
            line("opaque", "Opaque"),
        ],
    )
}

fn method_choice(method: OAuth1Method) -> Choosing {
    let about = match method {
        OAuth1Method::HmacSha1 => Msg::AuthHmacSha1About,
        OAuth1Method::HmacSha256 => Msg::AuthHmacSha256About,
        OAuth1Method::HmacSha512 => Msg::AuthHmacSha512About,
        OAuth1Method::RsaSha1 => Msg::AuthRsaSha1About,
        OAuth1Method::RsaSha256 => Msg::AuthRsaSha256About,
        OAuth1Method::RsaSha512 => Msg::AuthRsaSha512About,
        OAuth1Method::Plaintext => Msg::AuthPlaintextAbout,
    };
    choosing(method.key(), method.key(), about)
}

fn oauth1(request: &Request, cx: &App) -> Form {
    let usual = OAuth1Method::HmacSha1.key();
    let is_rsa = text_of(request, "method", usual).starts_with("RSA");
    let methods = OAuth1Method::ALL.iter().copied().map(method_choice);
    let mut main = vec![
        pick("method", Msg::AuthSignatureMethod.text(cx), usual, methods),
        line("consumer_key", "Consumer Key"),
    ];
    if is_rsa {
        main.push(secret("private_key", "Private Key"));
        main.push(line("token", "Access Token"));
    } else {
        main.push(secret("consumer_secret", "Consumer Secret"));
        main.push(line("token", "Access Token"));
        main.push(secret("token_secret", "Token Secret"));
    }
    main.push(add_to(&HEADER_OR_QUERY, cx));
    let mut advanced = vec![
        line("callback", "Callback URL"),
        line("verifier", "Verifier"),
        line_of("timestamp", "Timestamp", "", Typed::Seconds),
        line("nonce", "Nonce"),
        line_of("version", "Version", "1.0", Typed::Text),
    ];
    if is_in_the_header(request) {
        advanced.push(line("realm", "Realm"));
    }
    advanced.push(switch("adds_body_hash", Msg::AuthBodyHash, false));
    advanced.push(switch("signs_empty_values", Msg::AuthSignEmpty, false));
    if is_in_the_header(request) {
        advanced.push(switch("encodes_header", Msg::AuthEncodeHeader, true));
    }
    form(main, advanced)
}

fn hawk() -> Form {
    let algorithms = HawkAlgorithm::ALL.iter().map(|algorithm| {
        let about = match algorithm {
            HawkAlgorithm::Sha256 => Msg::AuthRecommended,
            HawkAlgorithm::Sha1 => Msg::AuthOlderServers,
        };
        choosing(algorithm.key(), algorithm.key(), about)
    });
    let usual = HawkAlgorithm::Sha256.key();
    let algorithm = pick("algorithm", "Algorithm", usual, algorithms);
    form(
        [line("id", "Auth ID"), secret("key", "Auth Key"), algorithm],
        [
            line("user", "User"),
            line("nonce", "Nonce"),
            line("ext", "ext"),
            line("app", "app"),
            line("dlg", "dlg"),
            line_of("timestamp", "Timestamp", "", Typed::Seconds),
            switch("adds_payload_hash", Msg::AuthPayloadHash, false),
        ],
    )
}

fn edge_grid() -> Form {
    const USUAL: &str = "131072";
    const _: () = assert!(EdgeGrid::USUAL_BODY_BYTES == 131_072);
    form(
        [
            secret("access_token", "Access Token"),
            secret("client_token", "Client Token"),
            secret("client_secret", "Client Secret"),
        ],
        [
            line("nonce", "Nonce"),
            line("timestamp", "Timestamp"),
            line("base_url", "Base URL"),
            line("headers_to_sign", "Headers to sign"),
            line_of("most_body_bytes", "Max body size", USUAL, Typed::Bytes),
        ],
    )
}
