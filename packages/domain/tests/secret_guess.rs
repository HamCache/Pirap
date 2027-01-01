use std::time::{Duration, Instant};

use pirap_domain::secret_guess::{
    Provider, SecretPart, SecretReason, guess, guess_in_a_body, guess_in_file, guess_in_text,
};

use SecretReason::{
    BasicAuth, Bearer, JsonWebToken, KnownToken, LooksRandom, Name, PrivateKey, UrlPassword,
};

struct Letters(u64);

impl Letters {
    fn take(&mut self, alphabet: &str, length: usize) -> String {
        let alphabet: Vec<char> = alphabet.chars().collect();
        (0..length)
            .map(|_| {
                self.0 = self
                    .0
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1);
                alphabet[(self.0 >> 33) as usize % alphabet.len()]
            })
            .collect()
    }
}

const BASE62: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
const HEX: &str = "0123456789abcdef";

fn fake(length: usize) -> String {
    Letters(7).take(BASE62, length)
}

fn hex(length: usize) -> String {
    Letters(11).take(HEX, length)
}

fn joined(pieces: &[&str]) -> String {
    pieces.concat()
}

fn found<'a>(name: &str, value: &'a str) -> Vec<(&'a str, SecretReason)> {
    guess(name, value)
        .into_iter()
        .map(|SecretPart { range, reason }| (&value[range], reason))
        .collect()
}

#[test]
fn a_secret_is_found_and_only_its_own_part_is_marked() {
    let jwt = joined(&[
        "ey",
        "JhbGciOiJIUzI1NiJ9",
        ".",
        "ey",
        "JzdWIiOiIxMjM0In0",
        ".",
        "c2lnbmF0dXJl",
    ]);
    let aws = joined(&["AK", "IA", "ABCDEFGHIJKLMN23"]);
    let key = joined(&[
        "-----BEGIN RSA PRIV",
        "ATE KEY-----\nabc\n-----END RSA PRIV",
        "ATE KEY-----",
    ]);
    let escaped_key = key.replace('\n', "\\n");
    let long = fake(40);
    let hook = format!("T1/B2/{long}");
    let hex_64 = hex(64);
    let dsn_user = hex(32);
    let known = |start: &[&str]| format!("{}{long}", start.concat());

    let cases: Vec<(&str, String, &str, SecretReason)> = vec![
        ("password", "hunter2".into(), "hunter2", Name),
        ("DB_PASSWORD", "12345".into(), "12345", Name),
        ("dbPassword", " padded ".into(), "padded", Name),
        ("db-password-prod", "x".into(), "x", Name),
        ("PGPASSWORD", "postgres".into(), "postgres", Name),
        ("SMTP_PASS", "mail".into(), "mail", Name),
        ("MYSQL_PWD", "root".into(), "root", Name),
        ("JWT_SECRET", "dev-only".into(), "dev-only", Name),
        ("jwtSecret", "dev-only".into(), "dev-only", Name),
        ("SECRET_KEY_BASE", "abc".into(), "abc", Name),
        ("client_secret", "abc".into(), "abc", Name),
        ("api_token", "abc".into(), "abc", Name),
        ("apiToken", "abc".into(), "abc", Name),
        ("Api-Token", "abc".into(), "abc", Name),
        ("ACCESSTOKEN", "abc".into(), "abc", Name),
        ("API_KEY", "abc".into(), "abc", Name),
        ("apiKey2", "abc".into(), "abc", Name),
        ("APIKEY", "abc".into(), "abc", Name),
        ("X-Api-Key", "abc".into(), "abc", Name),
        ("stripe_key", "abc".into(), "abc", Name),
        ("AWS_SECRET_ACCESS_KEY", "abc".into(), "abc", Name),
        ("PRIVATE_KEY", "abc".into(), "abc", Name),
        ("API_KEY_PROD", "abc".into(), "abc", Name),
        ("SMTP_PASS_OLD_2", "abc".into(), "abc", Name),
        ("ENCRYPTION_KEY", "abc".into(), "abc", Name),
        ("PASSWORD_SALT", "abc".into(), "abc", Name),
        ("PASSWORD_HASH", "$2b$12$abc".into(), "$2b$12$abc", Name),
        ("SENTRY_DSN", "abc".into(), "abc", Name),
        ("SSH_PASSPHRASE", "two words".into(), "two words", Name),
        ("GITHUB_PAT", "abc".into(), "abc", Name),
        ("DB_CREDENTIALS", "me:pw".into(), "me:pw", Name),
        ("PASSWORD", "$ecret".into(), "$ecret", Name),
        ("PASSWORD", "รหัส".into(), "รหัส", Name),
        (
            "DB_PASSWORD",
            "${DB_PASSWORD:-hunter2}".into(),
            "hunter2",
            Name,
        ),
        ("cookie", "sid=abc".into(), "sid=abc", Name),
        ("Authorization", "Bearer abc".into(), "abc", Bearer),
        ("Authorization", "Token abc".into(), "abc", Name),
        ("header", "bearer abc".into(), "abc", Bearer),
        (
            "note",
            "send Authorization: Bearer abcd1234 now".into(),
            "abcd1234",
            Bearer,
        ),
        (
            "header",
            "Basic dXNlcjpwYXNz".into(),
            "dXNlcjpwYXNz",
            BasicAuth,
        ),
        (
            "DATABASE_URL",
            "postgres://shop:hunter2@localhost:5432/shop".into(),
            "hunter2",
            UrlPassword,
        ),
        (
            "DATABASE_URL",
            "postgres://shop:p/w@localhost/shop".into(),
            "p/w",
            UrlPassword,
        ),
        (
            "DATABASE_URL",
            "postgres://shop:p@w@localhost/shop".into(),
            "p@w",
            UrlPassword,
        ),
        (
            "DATABASE_URL",
            "postgres://${U:-shop}:${P:-hunter2}@db/shop".into(),
            "hunter2",
            UrlPassword,
        ),
        (
            "REDIS_URL",
            "redis://:hunter2@cache:6379".into(),
            "hunter2",
            UrlPassword,
        ),
        (
            "SENTRY_DSN",
            format!("https://{dsn_user}@o1.example.com/2"),
            &dsn_user,
            UrlPassword,
        ),
        (
            "base",
            "https://api.example.com/v1?page=2&api_key=abc#top".into(),
            "abc",
            Name,
        ),
        (
            "request",
            "{{base_url}}/orders?access_token=abc".into(),
            "abc",
            Name,
        ),
        (
            "db",
            "host=localhost;Password=hunter2;port=1".into(),
            "hunter2",
            Name,
        ),
        (
            "db",
            "host=localhost password='two words' port=1".into(),
            "two words",
            Name,
        ),
        ("value", jwt.clone(), &jwt, JsonWebToken),
        ("API_TOKEN", jwt.clone(), &jwt, JsonWebToken),
        ("note", format!("jwt is {jwt}."), &jwt, JsonWebToken),
        ("value", key.clone(), &key, PrivateKey),
        ("value", escaped_key.clone(), &escaped_key, PrivateKey),
        (
            "AWS_ACCESS_KEY_ID",
            aws.clone(),
            &aws,
            KnownToken(Provider::Aws),
        ),
        ("a", known(&["gh", "p_"]), "", KnownToken(Provider::GitHub)),
        (
            "a",
            known(&["github", "_pat_"]),
            "",
            KnownToken(Provider::GitHub),
        ),
        (
            "a",
            known(&["gl", "pat-"]),
            "",
            KnownToken(Provider::GitLab),
        ),
        (
            "a",
            known(&["sk", "_live_"]),
            "",
            KnownToken(Provider::Stripe),
        ),
        (
            "a",
            known(&["sk", "_test_"]),
            "",
            KnownToken(Provider::Stripe),
        ),
        (
            "a",
            known(&["wh", "sec_"]),
            "",
            KnownToken(Provider::Stripe),
        ),
        (
            "a",
            known(&["xo", "xb-1234-"]),
            "",
            KnownToken(Provider::Slack),
        ),
        ("a", known(&["AI", "za"]), "", KnownToken(Provider::Google)),
        (
            "a",
            known(&["GOC", "SPX-"]),
            "",
            KnownToken(Provider::Google),
        ),
        (
            "a",
            known(&["sk-", "ant-"]),
            "",
            KnownToken(Provider::Anthropic),
        ),
        (
            "a",
            known(&["sk-", "proj-"]),
            "",
            KnownToken(Provider::OpenAi),
        ),
        ("a", known(&["np", "m_"]), "", KnownToken(Provider::Npm)),
        (
            "a",
            known(&["SG", ".abc."]),
            "",
            KnownToken(Provider::SendGrid),
        ),
        (
            "a",
            known(&["shp", "at_"]),
            "",
            KnownToken(Provider::Shopify),
        ),
        (
            "hook",
            format!("https://hooks.slack.com/services/{hook}"),
            &hook,
            KnownToken(Provider::Slack),
        ),
        ("value", long.clone(), &long, LooksRandom),
        ("value", hex_64.clone(), &hex_64, LooksRandom),
        (
            "link",
            format!("https://example.com/in/{long}/open"),
            &long,
            LooksRandom,
        ),
    ];
    assert!(cases.len() >= 60);
    for (name, value, expected, reason) in &cases {
        let expected = if expected.is_empty() {
            value
        } else {
            *expected
        };
        assert_eq!(found(name, value), [(expected, *reason)], "{name}={value}");
    }
}

#[test]
fn an_ordinary_value_is_left_alone() {
    let commit = hex(40);
    let digest = format!("app@sha256:{}", hex(64));
    let publishable = format!("{}{}", ["pk", "_live_"].concat(), fake(40));
    let certificate = format!(
        "-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----",
        fake(64)
    );
    let public_key = format!("ssh-ed25519 AAAAC3Nza{}", fake(50));
    let picture = format!("data:image/png;base64,{}", fake(80));
    let access_key_name = fake(32);
    for (name, value) in [
        ("PORT", "3000"),
        ("RUST_LOG", "shop=debug"),
        ("RUST_LOG", "info,sqlx=warn,tower_http=debug"),
        ("TOKEN_TTL", "3600"),
        ("tokenTtl", "3600"),
        ("TOKEN_TTL_PROD", "3600"),
        ("ACCESS_TOKEN_EXPIRES_IN", "15m"),
        ("PASSWORD_MIN_LENGTH", "12"),
        ("MAX_TOKENS", "4096"),
        ("TOKENIZER", "cl100k_base"),
        ("next_page_token", "abc"),
        ("AUTH_TOKEN_URL", "https://auth.example.com/token"),
        ("SECRET_NAME", "prod/db"),
        ("PASSWORD_FILE", "/run/secrets/db"),
        ("GOOGLE_APPLICATION_CREDENTIALS", "/home/me/key.json"),
        ("REQUIRE_PASSWORD", "true"),
        ("PRIMARY_KEY", "id"),
        ("SORT_KEY", "created_at"),
        ("CACHE_KEY", "users"),
        ("KEY", "value"),
        ("KEYBOARD", "us"),
        ("STRIPE_PUBLISHABLE_KEY", publishable.as_str()),
        ("stripe", publishable.as_str()),
        ("PASSENGER", "anna"),
        ("COMPASS", "north"),
        ("PATH", "/usr/local/bin:/usr/bin"),
        ("PWD", "/Users/me/shop"),
        ("api_token", ""),
        ("api_token", "   "),
        ("api_token", "{{api_token}}"),
        ("api_token", "{{ user }}:{{ pass }}"),
        ("api_token", "${API_TOKEN}"),
        ("api_token", "${API_TOKEN:?set it}"),
        ("api_token", "$API_TOKEN"),
        ("api_token", "***"),
        ("api_token", "<your token>"),
        ("Authorization", "Bearer {{api_token}}"),
        ("Authorization", "Basic {{credentials}}"),
        ("Authorization", "Bearer <token>"),
        ("AUTH_TYPE", "Bearer token"),
        ("plan", "Basic plan"),
        ("note", "the bearer walks away"),
        ("order_id", "550e8400-e29b-41d4-a716-446655440000"),
        ("order", "550e8400-e29b-41d4-a716-446655440000"),
        ("order", "order-550e8400-e29b-41d4-a716-446655440000"),
        (
            "url",
            "https://example.com/orders/550e8400-e29b-41d4-a716-446655440000",
        ),
        ("ulid", "01HZX3V5K8W9Q2R4T6Y8A0B1C3"),
        ("base_url", "http://localhost:3000"),
        ("base_url", "http://localhost:3000/a@b"),
        ("base_url", "http://127.0.0.1:8080/api/v1?page=2"),
        ("base_url", "http://[::1]:3000/a@b"),
        ("base_url", "{{host}}:{{port}}/orders"),
        ("DATABASE_URL", "postgres://localhost:5432/shop"),
        ("DATABASE_URL", "postgres://shop@localhost/shop"),
        (
            "DATABASE_URL",
            "postgres://shop:{{password}}@localhost/shop",
        ),
        ("DATABASE_URL", "postgres://shop:${PASSWORD}@localhost/shop"),
        ("DATABASE_URL", "postgres://${U}:${P:?no password}@db/shop"),
        ("repository", "ssh://git@github.com/me/shop.git"),
        ("GIT_COMMIT", commit.as_str()),
        ("IMAGE", digest.as_str()),
        ("image_used", digest.as_str()),
        ("certificate", certificate.as_str()),
        ("machine", public_key.as_str()),
        ("logo", picture.as_str()),
        ("AWS_ACCESS_KEY_ID", access_key_name.as_str()),
        ("path", "/Users/james/Projects/MyShopServer2026/src"),
        (
            "script",
            "const customerAddressLine2FromOrder1 = getOrder(1)",
        ),
        (
            "script",
            "pm.environment.set(\"token\", pm.response.json().token)",
        ),
        ("script", "const token=pm.environment.get(\"token\")"),
        ("release", "my-shop-server-2026-12-30-release-14"),
        ("created", "2026-12-30T14:18:00.000Z"),
        ("greeting", "สวัสดีชาวโลก ยินดีต้อนรับสู่ร้านของเรา"),
        (
            "sentence",
            "The quick brown fox jumps over the lazy dog 1234567890 times",
        ),
    ] {
        assert_eq!(found(name, value), [], "{name}={value}");
    }
}

#[test]
fn several_secrets_in_one_text_are_all_found_in_order() {
    let token = format!("{}{}", ["gh", "p_"].concat(), fake(36));
    let text =
        format!("curl -u x https://me:hunter2@host/a?token=abc -H 'Authorization: Bearer {token}'");
    let parts: Vec<&str> = guess_in_text(&text)
        .into_iter()
        .map(|part| &text[part.range])
        .collect();
    assert_eq!(parts, ["hunter2", "abc", token.as_str()]);
}

#[test]
fn overlapping_guesses_become_one_part() {
    let random = fake(32);
    let value = format!("https://me:{random}@host/");
    assert_eq!(found("url", &value), [(random.as_str(), UrlPassword)]);
    let value = format!("https://host/?token={random}.{random}");
    assert_eq!(
        found("url", &value),
        [(&value["https://host/?token=".len()..], Name)]
    );
    assert_eq!(
        found("url", "db://me:pa;password=zz@host"),
        [("pa;password=zz@host", UrlPassword)]
    );
}

#[test]
fn random_text_is_found_whatever_its_letters() {
    for (alphabet, length) in [
        (BASE62, 32),
        (BASE62, 40),
        (
            "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/",
            44,
        ),
        ("abcdefghijklmnopqrstuvwxyz0123456789", 40),
        (HEX, 32),
        (HEX, 64),
    ] {
        let mut letters = Letters(length as u64);
        let rounds = 1000;
        let missed = (0..rounds)
            .filter(|_| guess_in_text(&letters.take(alphabet, length)).is_empty())
            .count();
        assert!(
            missed * 50 < rounds,
            "missed {missed} of {rounds}: {alphabet} {length}"
        );
    }
}

#[test]
fn eight_times_the_text_takes_about_eight_times_as_long() {
    const SHORT: usize = 10_000;
    const TOO_QUICK_TO_COMPARE: Duration = Duration::from_millis(100);
    const MOST_GROWTH: u32 = 30;
    const TRIES: usize = 10;

    for piece in [
        "://",
        "token=",
        "eyJ",
        "Bearer ",
        "bearer a ",
        "a",
        "?token=a",
        "{{",
        "x://a:",
        "sk-",
        "=",
        "/",
        "${",
        "://${",
        "-",
        "aB1",
        "-----BEGIN ",
        "-----BEGIN PUBLIC KEY-----",
        "-----END ",
        "-----BEGIN PRIVATE KEY-----",
        ":",
        "\"",
        "\\\"",
        "\"token\":",
        "token:\"",
        " ",
        " :",
        "'token' : ",
        "\"a\":\"b\",",
        "@",
        "x://a@",
        "}}",
        "a.",
        "\\",
        "\n",
        "token='",
        "ก",
        "token: a ",
        "{token: a,",
        "token: a # ",
        "token: a\n",
        "id: \n- ",
    ] {
        for start in [
            "",
            "aaaa",
            "    ",
            "////",
            "\"token\":\"",
            "token=",
            "x://",
            "${{{",
        ] {
            for name in ["", "token"] {
                let run = |length: usize| {
                    let is_repeated = start.len() == 4;
                    let start = start.repeat(if is_repeated { length / 8 } else { 1 });
                    let text = format!("{start}{}", piece.repeat(length / 2 / piece.len()));
                    let started = Instant::now();
                    let _ = if name.is_empty() {
                        guess_in_file(&text)
                    } else {
                        guess(name, &text)
                    };
                    started.elapsed()
                };
                let quickest = |length: usize| (0..3).map(|_| run(length)).min();
                let grows_too_fast =
                    || quickest(8 * SHORT) > quickest(SHORT).map(|time| MOST_GROWTH * time);
                assert!(
                    run(8 * SHORT) < TOO_QUICK_TO_COMPARE || !(0..TRIES).all(|_| grows_too_fast()),
                    "{name:?} {start:?} {piece:?}"
                );
            }
        }
    }
}

const NAMES_OF_SECRETS: &str = "
    FACEBOOK_PAGE_TOKEN API_SITE_KEY SECRET_PAGE_TOKEN PAGE_ACCESS_TOKEN FACEBOOK_PAGE_ACCESS_TOKEN NEXT_API_TOKEN SYNC_API_TOKEN NEXTAUTH_SECRET
    SITE_API_KEY SITE_SECRET_KEY RECAPTCHA_SITE_SECRET_KEY RECAPTCHA_SECRET_KEY CACHE_API_KEY
    INDEX_ACCESS_KEY PUBLIC_API_SECRET_KEY NEXT_PUBLIC_API_KEY VITE_PUBLIC_SITE_API_KEY
    PRIMARY_ACCESS_KEY AWS_SECRET_ACCESS_KEY AWS_SESSION_TOKEN AZURE_CLIENT_SECRET
    AZURE_STORAGE_KEY GCP_PRIVATE_KEY DIGITALOCEAN_ACCESS_TOKEN HCLOUD_TOKEN LINODE_TOKEN
    CLOUDFLARE_API_TOKEN CLOUDFLARE_GLOBAL_API_KEY CF_API_KEY FASTLY_API_KEY HEROKU_API_KEY
    VERCEL_TOKEN NETLIFY_AUTH_TOKEN RAILWAY_TOKEN FLY_API_TOKEN GITHUB_TOKEN GH_TOKEN
    CI_JOB_TOKEN BITBUCKET_APP_PASSWORD NPM_TOKEN NODE_AUTH_TOKEN npm_config__authToken
    CARGO_REGISTRY_TOKEN PYPI_PASSWORD TWINE_PASSWORD DOCKER_PASSWORD SONAR_TOKEN SNYK_TOKEN
    CODECOV_TOKEN STRIPE_SECRET_KEY STRIPE_KEY STRIPE_WEBHOOK_SECRET OMISE_SECRET_KEY
    PAYPAL_CLIENT_SECRET BRAINTREE_PRIVATE_KEY ADYEN_API_KEY SQUARE_ACCESS_TOKEN PLAID_SECRET
    TWILIO_AUTH_TOKEN TWILIO_API_SECRET SENDGRID_API_KEY MAILGUN_API_KEY MAILGUN_SIGNING_KEY
    POSTMARK_SERVER_TOKEN SMTP_PASSWORD EMAIL_HOST_PASSWORD SLACK_BOT_TOKEN
    SLACK_SIGNING_SECRET DISCORD_TOKEN TELEGRAM_BOT_TOKEN LINE_CHANNEL_SECRET
    LINE_CHANNEL_ACCESS_TOKEN SHOPIFY_API_SECRET OPENAI_API_KEY ANTHROPIC_API_KEY HF_TOKEN
    SENTRY_AUTH_TOKEN DD_API_KEY DD_APP_KEY NEW_RELIC_LICENSE_KEY ROLLBAR_ACCESS_TOKEN
    PAGERDUTY_TOKEN ALGOLIA_ADMIN_KEY ALGOLIA_ADMIN_API_KEY MAPBOX_ACCESS_TOKEN
    GOOGLE_MAPS_API_KEY SUPABASE_SERVICE_ROLE_KEY SUPABASE_JWT_SECRET FIREBASE_PRIVATE_KEY
    AUTH0_CLIENT_SECRET OKTA_API_TOKEN KEYCLOAK_ADMIN_PASSWORD VAPID_PRIVATE_KEY
    POSTGRES_PASSWORD PGPASSWORD MYSQL_ROOT_PASSWORD MYSQL_PWD MONGO_INITDB_ROOT_PASSWORD
    REDIS_PASSWORD REDIS_AUTH RABBITMQ_DEFAULT_PASS ELASTIC_PASSWORD VAULT_TOKEN
    CONSUL_HTTP_TOKEN APP_KEY APP_SECRET DJANGO_SECRET_KEY SECRET_KEY_BASE RAILS_MASTER_KEY
    SESSION_SECRET COOKIE_SECRET JWT_PRIVATE_KEY JWT_SECRET_KEY REFRESH_TOKEN DEPLOY_KEY
    SSH_PRIVATE_KEY KEYSTORE_PASSWORD MATCH_PASSWORD ENCRYPTION_KEY HMAC_KEY API_TOKENS
    ADMIN_PASSWORDS PASSWORDS BASIC_AUTH HTTP_BASIC_AUTH PROXY_AUTH clientSecret accessToken
    refresh_token id_token private_token x-api-key X-Auth-Token X-Amz-Security-Token
";

const NAMES_OF_PUBLIC_VALUES: &str = "
    NEXT_PAGE_TOKEN nextPageToken page_token nextToken NextToken continuation_token
    continuationToken SYNC_TOKEN syncToken RECAPTCHA_SITE_KEY HCAPTCHA_SITEKEY TURNSTILE_SITE_KEY
    siteKey STRIPE_PUBLISHABLE_KEY STRIPE_PUBLIC_KEY OMISE_PUBLIC_KEY BRAINTREE_PUBLIC_KEY
    VAPID_PUBLIC_KEY JWT_PUBLIC_KEY TWILIO_ACCOUNT_SID AWS_ACCESS_KEY_ID KMS_KEY_ID
    FIREBASE_PRIVATE_KEY_ID AUTH0_CLIENT_ID PLAID_CLIENT_ID GITHUB_SHA GITHUB_RUN_ID
    VERCEL_GIT_COMMIT_SHA RENDER_GIT_COMMIT SOURCE_COMMIT IMAGE_DIGEST ETAG order_id requestId
";

const NAMES_OF_SETTINGS: &str = "
    AWS_REGION AWS_PROFILE GOOGLE_CLOUD_PROJECT NODE_ENV PORT HOST LOG_LEVEL DATABASE_URL
    POSTGRES_USER POSTGRES_DB MYSQL_DATABASE REDIS_HOST SMTP_HOST SMTP_USERNAME MAIL_FROM
    AUTH0_DOMAIN KEYCLOAK_REALM OIDC_ISSUER JWT_AUDIENCE JWT_ALGORITHM JWT_EXPIRES_IN
    ACCESS_TOKEN_TTL REFRESH_TOKEN_EXPIRY SESSION_TIMEOUT PASSWORD_MIN_LENGTH PASSWORD_RESET_URL
    OPENAI_ORG_ID OPENAI_MODEL OPENAI_MAX_TOKENS MAX_TOKENS TOKEN_LIMIT API_KEY_HEADER
    CSRF_HEADER_NAME SECRET_NAME TOKEN_ENDPOINT CACHE_KEY S3_OBJECT_KEY PARTITION_KEY SORT_KEY
    PRIMARY_KEY FOREIGN_KEY IDEMPOTENCY_KEY SSH_KEY_PATH TLS_KEY_FILE KEYBOARD_LAYOUT
    COMPASS_MODE PASSENGER_COUNT AUTH_MODE AUTHOR TOKENIZERS_PARALLELISM
";

#[test]
fn the_names_that_services_use_for_secrets_are_all_known() {
    let random = Letters(3).take(BASE62, 40);
    let missed: Vec<&str> = NAMES_OF_SECRETS
        .split_whitespace()
        .filter(|name| {
            [random.as_str(), "dev-only"]
                .iter()
                .any(|value| whole_parts(name, value) != [*value])
        })
        .collect();
    assert_eq!(missed, [] as [&str; 0]);
}

#[test]
fn the_names_that_services_use_for_public_values_are_left_alone() {
    let random = Letters(5).take(BASE62, 40);
    let settings = ["shop", "3000", "http://localhost:3000"];
    let is_marked = |name: &str, values: &[&str]| {
        values
            .iter()
            .any(|value| !whole_parts(name, value).is_empty())
    };
    let marked: Vec<&str> = NAMES_OF_PUBLIC_VALUES
        .split_whitespace()
        .filter(|name| is_marked(name, &[&random]))
        .chain(
            NAMES_OF_SETTINGS
                .split_whitespace()
                .filter(|name| is_marked(name, &settings)),
        )
        .collect();
    assert_eq!(marked, [] as [&str; 0]);
}

#[test]
fn a_random_value_is_seen_under_a_name_that_only_describes_a_secret() {
    let random = fake(40);
    for name in [
        "VAULT_SECRET_ID",
        "TOKEN_NAME",
        "PASSWORD_FILE",
        "PRIMARY_KEY",
    ] {
        assert_eq!(whole_parts(name, &random), [random.as_str()], "{name}");
    }
}

fn whole_parts<'a>(name: &str, value: &'a str) -> Vec<&'a str> {
    found(name, value).into_iter().map(|part| part.0).collect()
}

#[test]
fn a_secret_that_starts_like_a_path_is_still_a_secret() {
    let slashes = format!("/{}/{}", fake(18), hex(20));
    for value in [
        slashes.as_str(),
        "/pa/ss",
        "/a/b/c",
        "/a/b.c+",
        "Pa1://b",
        "/",
        "//",
    ] {
        for name in ["AWS_SECRET_ACCESS_KEY", "password"] {
            assert_eq!(whole_parts(name, value), [value], "{name}");
        }
    }
    assert_eq!(whole_parts("setting", &slashes), [slashes.as_str()]);
    let pair = format!("aws?secret_access_key={slashes}");
    assert_eq!(whole_parts("setting", &pair), [slashes.as_str()]);
    for path in [
        "/run/secrets/db",
        "/home/me/key.json",
        "/Users/me/Projects/shop/token",
        "/work/shop/service-account.json",
        "./keys/dev.pem",
        "../keys/dev",
        "~/.ssh/id_ed25519",
        "https://auth.example.com/token",
        "s3://bucket/key",
    ] {
        assert_eq!(whole_parts("credentials", path), [] as [&str; 0], "{path}");
    }
}

#[test]
fn a_block_without_an_end_stops_at_the_next_block() {
    let begin = |title: &str| format!("-----BEGIN {title}-----\n");
    let end = |title: &str| format!("-----END {title}-----");
    let key = ["PRIV", "ATE KEY"].concat();
    let private = format!("{}abc\n{}", begin(&key), end(&key));
    let cut_private = format!("{}abc\n", begin(&key));
    let cut_certificate = format!("{}abc\n", begin("CERTIFICATE"));
    let certificate = format!("{cut_certificate}{}", end("CERTIFICATE"));

    for before in [&cut_certificate, &certificate] {
        let text = format!("{before}\n{private}\nlater");
        assert_eq!(found("text", &text), [(private.as_str(), PrivateKey)]);
    }
    let text = format!("{cut_private}{certificate}");
    assert_eq!(found("text", &text), [(cut_private.as_str(), PrivateKey)]);

    let random = fake(40);
    let text = format!("{cut_certificate}token {random}");
    assert_eq!(found("text", &text), [(random.as_str(), LooksRandom)]);
}

#[test]
fn a_member_with_a_secret_name_is_found_in_json_and_in_code() {
    for (text, expected) in [
        (r#"{"password": "hunter2"}"#, vec!["hunter2"]),
        (r#"{"user":"a","apiKey":"x\"y\\","n":1}"#, vec![r#"x\"y\\"#]),
        (
            "{\n  \"client_secret\" :\n    \"abc\",\n  \"access_token\": \"def\"\n}",
            vec!["abc", "def"],
        ),
        (r#"{"password": 123456, "pin": 1}"#, vec!["123456"]),
        (
            r#"{"body": "{\"password\":\"hunter2\",\"a\":1}"}"#,
            vec!["hunter2"],
        ),
        (r#"{"b": "{\"password\":\"a\\\"b\"}"}"#, vec![r#"a\\\"b"#]),
        ("{ password: 'hunter2', user: 'a' }", vec!["hunter2"]),
        ("password: \"hunter2\"\n", vec!["hunter2"]),
        (r#"{"password": "{{password}}"}"#, vec![]),
        (r#"{"client secret": "abc"}"#, vec!["abc"]),
        (r#"{"password": ""}"#, vec![]),
        (
            r#"{"password": null, "secret": true, "token": {"a": "b"}}"#,
            vec![],
        ),
        (r#"{"token_type": "Bearer", "expires_in": 3600}"#, vec![]),
        (r#"{"nextPageToken": "abc", "username": "anna"}"#, vec![]),
        ("const label = token ? token : \"none given\"", vec![]),
        ("time 12:30, token: string", vec![]),
    ] {
        assert_eq!(whole_parts("body", text), expected, "{text}");
        assert_eq!(whole_parts("", text), expected, "{text}");
    }
}

#[test]
fn a_secret_name_covers_the_whole_value_when_only_a_part_has_a_name() {
    for (name, value) in [
        ("PASSWORDS", "a:hunter2"),
        ("Cookie", "token=abc; sid=hunter2"),
        ("DB_CREDENTIALS", "password=abc;other=hunter2"),
        (
            "SERVICE_CREDENTIALS",
            r#"{"token": "abc", "other": "hunter2"}"#,
        ),
    ] {
        assert_eq!(whole_parts(name, value), [value], "{name}");
    }
    let address = "https://o1.example.com/2?token=abc";
    assert_eq!(whole_parts("SENTRY_DSN", address), ["abc"]);
}

fn found_in_file(text: &str) -> Vec<String> {
    let parts = guess_in_file(text).into_iter();
    parts.map(|part| text[part.range].to_owned()).collect()
}

#[test]
fn a_secret_in_a_line_of_a_file_is_found_by_its_name_or_its_shape() {
    let token = format!("{}{}", ["gh", "p_"].concat(), fake(36));
    let random = fake(40);
    let bearer = format!("Bearer {random}");
    for (text, secret) in [
        ("password: hunter2\n", "hunter2"),
        ("  api_key: hunter2\r\nname: x\n", "hunter2"),
        ("# password: hunter2\n", "hunter2"),
        ("- token: hunter2 # the old one\n", "hunter2"),
        ("name: dev # password: hunter2\n", "hunter2"),
        ("\"password\": \"hunter 2\",\n", "hunter 2"),
        ("password: 'hunter2'\n", "hunter2"),
        ("password = hunter2\n", "hunter2"),
        ("PASSWORD=hunter2\n", "hunter2"),
        ("{user: me, password: hunter2, port: 1}\n", "hunter2"),
        ("the token is\n\n\t{T}\n", "{T}"),
        ("# {T}\n", "{T}"),
        ("authorization: Bearer {R}\n", "{R}"),
        ("url: https://me:hunter2@host/\n", "hunter2"),
        ("authorization: Token hunter2\n", "hunter2"),
        ("proxy-authorization: Basic aHVudGVyMg==\n", "aHVudGVyMg=="),
        ("value: {R}\n", "{R}"),
        ("commits:\n- one\nkey: {R}\n", "{R}"),
    ] {
        let fill = |text: &str| text.replace("{T}", &token).replace("{R}", &random);
        assert_eq!(found_in_file(&fill(text)), [fill(secret)], "{text:?}");
    }
    assert_eq!(found_in_file(&format!("x: {bearer}\n")), [random]);
    let dashes = "-----";
    let title = "PRIVATE KEY";
    let key = format!("{dashes}BEGIN {title}{dashes}\nabc\ndef\n{dashes}END {title}{dashes}");
    let file = format!("one\n{key}\ntwo\n");
    assert_eq!(found_in_file(&file), [key]);
}

#[test]
fn ordinary_lines_of_a_file_are_not_taken_for_secrets() {
    let commit = "3f786850e387550fdab836ed7e6dc881de23001b";
    let digest = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";
    for text in [
        "commit: {C}\n",
        "- commit: {C}\n",
        "\"commit\": \"{C}\",\n",
        "commits:\n  - {C}\n  - {C}\n",
        "This reverts commit {C}.\n",
        "see https://example.test/shop/commit/{C}\n",
        "sha256: {D}\n",
        "image: nginx@sha256:{D}\n",
        "checksum = {D}\n",
        "etag: \"{D}\"\n",
        "etag: W/\"{D}\"\n",
        "id: 01HV8Z6Q3M4N5P6R7S8T9V0W1X\n",
        "id: 123e4567-e89b-12d3-a456-426614174000\n",
        "integrity: sha512-q83vEjRWeJCrze8SNFZ4kKvN7xI0VniQq83vEjRWeJA=\n",
        "url: https://example.test/v1/orders/9812?page=2&sort=-created_at\n",
        "url: '{{base_url}}/orders/{{order_id}}'\n",
        "token: '{{token}}'\n",
        "authorization: Bearer {{token}}\n",
        "password: ${PASSWORD}\n",
        "password: <your password>\n",
        "password: required\n",
        "secret: true\n",
        "password_length: 12\n",
        "Password: the one that you got by mail\n",
        "next_page_token: abc\n",
        "time: 12:30:15\n",
        "password:\n  type: string\n",
        "token: |\n",
        "auth: {type: bearer, token: '{{token}}'}\n",
        "*.secret\n**/*.local\n/pirap/history/\n!pirap/keep.txt\n# keep it\n",
        "feat(shop): sign the token of an order\n\nThe key is read from the Environment.\n",
        "",
    ] {
        let text = text.replace("{C}", commit).replace("{D}", digest);
        assert_eq!(found_in_file(&text), [""; 0], "{text:?}");
    }
}

#[test]
fn a_secret_in_an_xml_element_is_found_by_the_name_of_the_element() {
    let found = |text: &str| -> Vec<String> {
        let parts = guess_in_text(text).into_iter();
        parts.map(|part| text[part.range].to_owned()).collect()
    };
    for (text, secret) in [
        ("<a><password>made-up-1</password></a>", "made-up-1"),
        (
            "<x:ApiKey kind=\"b\">\n  made-up-2\n</x:ApiKey>",
            "made-up-2",
        ),
        ("<password><![CDATA[made-up<3]]></password>", "made-up<3"),
    ] {
        assert_eq!(found(text), [secret], "{text}");
    }
    for text in [
        "<password>{{password}}</password>",
        "<password></password>",
        "<password>true</password>",
        "<user>ann</user>",
        "<password><a>made-up-1</a></password>",
        "1 > 2 </password>",
    ] {
        assert!(found(text).is_empty(), "{text}");
    }
}

#[test]
fn a_secret_that_a_script_sets_is_found_by_its_name() {
    let found = |text: &str| -> Vec<String> {
        let parts = guess_in_text(text).into_iter();
        parts.map(|part| text[part.range].to_owned()).collect()
    };
    for text in [
        "pm.variables.set(\"ops_key\", \"made-up-1\");",
        "pm.environment.set( 'api_key' , 'made-up-1' )",
        "request.setRequestHeader('X-Api-Key', 'made-up-1')",
        "const api_key = 'made-up-1';",
        "password\t=\t\"made-up-1\"",
    ] {
        assert_eq!(found(text), ["made-up-1"], "{text}");
    }
    for text in [
        "pm.variables.set('ops_key', pm.response.json().key)",
        "pm.variables.set('ops_key', '{{key}}')",
        "pm.variables.set('user', 'ann')",
        "pick('password', 'username')",
        "[\"password\", \"username\"]",
        "if (token === 'made-up-1') {}",
        "if (token != 'made-up-1') {}",
        "const api_key = read();",
    ] {
        assert!(found(text).is_empty(), "{text}");
    }
}

#[test]
fn a_body_holds_every_part_that_its_text_and_its_lines_hold() {
    let token = joined(&["ghp", "_", &fake(36)]);
    let random = hex(40);
    let mut only_in_the_lines = 0;
    for text in [
        format!(r#"{{"password":"blue horse","key":"{token}"}}"#),
        format!("password: blue horse\ncommit: {random}"),
        "export password = blue-horse-river".to_owned(),
        "password = \"blue horse\"".to_owned(),
        "nothing to hide".to_owned(),
    ] {
        let (of_the_text, of_the_lines) = (guess_in_text(&text), guess_in_file(&text));
        let in_the_lines = of_the_lines.iter();
        only_in_the_lines += in_the_lines
            .filter(|part| !of_the_text.contains(part))
            .count();
        let both = [of_the_text, of_the_lines].concat();
        assert_eq!(guess_in_a_body(&text), both, "{text}");
    }
    assert!(only_in_the_lines > 0);
}
