use pirap_domain::secret_guess::{Provider, SecretPart, SecretReason, guess, guess_in_text};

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
fn a_huge_text_is_read_in_one_pass() {
    let limit = std::time::Duration::from_secs(10);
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
        "-----BEGIN ",
        "-----BEGIN PUBLIC KEY-----",
        "=",
        "/",
        "${",
        "://${",
        "-",
        "aB1",
    ] {
        let text = piece.repeat(2_000_000 / piece.len());
        let started = std::time::Instant::now();
        let _ = guess("name", &text);
        assert!(
            started.elapsed() < limit,
            "{piece} took {:?}",
            started.elapsed()
        );
    }
}
