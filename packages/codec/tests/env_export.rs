use std::collections::BTreeSet;
use std::path::Path;

use pirap_application::ports::EnvironmentFiles;
use pirap_codec::EnvironmentCodec;
use pirap_domain::env_file::{
    ExportFormat, ExportRow, LeftOutReason, SecretsInExport, Sensitivity, export_rows,
};
use pirap_domain::{
    ImportKind, LevelValues, LocalMap, SecretMap, SecretSlot, SecretValue, VarName, Variable,
};
use serde_json::{Value, json};

const FORMATS: [ExportFormat; 3] = [
    ExportFormat::Dotenv,
    ExportFormat::Json,
    ExportFormat::Postman,
];

fn name(text: &str) -> VarName {
    text.parse().expect("a valid name")
}

fn write(format: ExportFormat, rows: &[ExportRow], secrets: SecretsInExport) -> String {
    let file = EnvironmentCodec.export(format, "dev", rows, secrets);
    assert_eq!(format!("{:?}", file.text), "***");
    file.text.expose().to_owned()
}

fn plain_row(name: VarName, value: &str) -> ExportRow {
    ExportRow {
        name,
        value: Some(SecretValue::new(value)),
        sensitivity: Sensitivity::Plain,
        is_local: false,
        enabled: true,
    }
}

fn values_in_postman(text: &str) -> Vec<(String, String)> {
    let file: Value = serde_json::from_str(text).expect("the export is JSON");
    let text = |value: &Value| {
        value
            .as_str()
            .expect("names and values are text")
            .to_owned()
    };
    file["values"]
        .as_array()
        .expect("the export has a list of values")
        .iter()
        .map(|entry| (text(&entry["key"]), text(&entry["value"])))
        .collect()
}

fn read_back(format: ExportFormat, text: &str) -> Vec<(String, String)> {
    let kind = match format {
        ExportFormat::Dotenv => ImportKind::Dotenv,
        ExportFormat::Json => ImportKind::Json,
        ExportFormat::Postman => return values_in_postman(text),
    };
    let file = EnvironmentCodec
        .import(&kind, Path::new("dev.env"), text)
        .expect("the export reads back");
    assert_eq!(file.warnings, []);
    file.groups[0]
        .variables
        .iter()
        .map(|v| (v.name.to_string(), v.value.expose().to_owned()))
        .collect()
}

struct Shop {
    variables: Vec<Variable>,
    locals: LocalMap,
    secrets: SecretMap,
}

fn shop() -> Shop {
    let secret =
        |text: &str, value: &str| (SecretSlot::variable(&name(text)), SecretValue::new(value));
    Shop {
        variables: vec![
            Variable::plain(name("base_url"), "http://localhost:3000"),
            Variable::secret(name("api_token")),
            Variable::secret(name("not_here")),
            Variable::plain(name("stripe_key"), "saved-as-is"),
            Variable::plain(name("database_url"), "postgres://shop:hunter2@db/shop"),
            Variable::plain(name("note"), "the token is topsecret9"),
            Variable::plain(name("copy"), "hunter2 again"),
            Variable::plain(name("test_password"), "public-demo"),
            Variable {
                enabled: false,
                ..Variable::plain(name("old_url"), "http://old")
            },
            Variable::plain(name("order_id"), "1"),
        ],
        locals: LocalMap::from([
            (name("order_id"), "42".to_owned()),
            (name("session"), "from-a-script".to_owned()),
        ]),
        secrets: SecretMap::from([
            secret("api_token", "topsecret9"),
            secret("of_another_branch", "another-one"),
            secret("base_url", "labelled-on-another-branch"),
        ]),
    }
}

fn shop_rows(shop: &Shop) -> Vec<ExportRow> {
    export_rows(
        LevelValues {
            variables: &shop.variables,
            locals: &shop.locals,
            secrets: &shop.secrets,
        },
        &[],
        |name, value| name.as_str() == "test_password" && value == "public-demo",
    )
}

#[test]
fn every_row_says_what_the_screen_shows() {
    let shop = shop();
    let rows = shop_rows(&shop);
    let shown: Vec<_> = rows
        .iter()
        .map(|row| {
            let value = row.value.as_ref().map(SecretValue::expose);
            (row.name.as_str(), value, row.sensitivity, row.is_local)
        })
        .collect();
    use Sensitivity::{LooksSecret, Plain, Secret};
    assert_eq!(
        shown,
        [
            ("base_url", Some("http://localhost:3000"), Plain, false),
            ("api_token", Some("topsecret9"), Secret, false),
            ("not_here", None, Secret, false),
            ("stripe_key", Some("saved-as-is"), LooksSecret, false),
            (
                "database_url",
                Some("postgres://shop:hunter2@db/shop"),
                LooksSecret,
                false
            ),
            ("note", Some("the token is topsecret9"), LooksSecret, false),
            ("copy", Some("hunter2 again"), LooksSecret, false),
            ("test_password", Some("public-demo"), Plain, false),
            ("old_url", Some("http://old"), Plain, false),
            ("order_id", Some("42"), Plain, true),
            ("session", Some("from-a-script"), Plain, true),
        ]
    );
}

#[test]
fn an_export_without_secrets_keeps_the_names_and_no_secret() {
    let shop = shop();
    let rows = shop_rows(&shop);
    for format in FORMATS {
        let text = write(format, &rows, SecretsInExport::LeaveEmpty);
        for secret in ["topsecret9", "saved-as-is", "hunter2", "another-one"] {
            assert!(!text.contains(secret), "{format:?} has {secret}");
        }
        assert!(text.contains("public-demo"));
        assert!(text.contains("from-a-script"));
        let names: BTreeSet<String> = read_back(format, &text).into_iter().map(|v| v.0).collect();
        let expected: BTreeSet<String> = rows
            .iter()
            .filter(|row| row.enabled || format == ExportFormat::Postman)
            .map(|row| row.name.to_string())
            .collect();
        assert_eq!(names, expected);
    }
}

#[test]
fn an_export_with_secrets_has_every_value() {
    let shop = shop();
    let rows = shop_rows(&shop);
    for format in FORMATS {
        let text = write(format, &rows, SecretsInExport::Write);
        let expected: Vec<(String, String)> = rows
            .iter()
            .filter(|row| row.enabled || format == ExportFormat::Postman)
            .map(|row| {
                let value = row.value.as_ref().map_or("", SecretValue::expose);
                (row.name.to_string(), value.to_owned())
            })
            .collect();
        assert_eq!(read_back(format, &text), expected);
    }
}

#[test]
fn each_format_looks_as_its_readers_expect() {
    let mut rows = vec![
        plain_row(name("base_url"), "http://localhost:3000"),
        plain_row(name("api_token"), "abc"),
        plain_row(name("old"), "a b"),
    ];
    rows[1].sensitivity = Sensitivity::LooksSecret;
    rows[2].enabled = false;
    let without = SecretsInExport::LeaveEmpty;

    assert_eq!(
        write(ExportFormat::Dotenv, &rows, without),
        "base_url=http://localhost:3000\napi_token=\n"
    );
    assert_eq!(
        write(ExportFormat::Json, &rows, without),
        "{\n  \"base_url\": \"http://localhost:3000\",\n  \"api_token\": \"\"\n}\n"
    );
    for (value, line) in [
        ("it's", "a=\"it's\"\n"),
        ("$HOME", "a='$HOME'\n"),
        ("1\r2", "a=\"1\\r2\"\n"),
        ("1\n2", "a=\"1\\n2\"\n"),
    ] {
        let row = [plain_row(name("a"), value)];
        assert_eq!(write(ExportFormat::Dotenv, &row, without), line);
    }
    let postman: Value =
        serde_json::from_str(&write(ExportFormat::Postman, &rows, without)).unwrap();
    assert_eq!(
        postman,
        json!({
            "name": "dev",
            "values": [
                {"key": "base_url", "value": "http://localhost:3000", "type": "default", "enabled": true},
                {"key": "api_token", "value": "", "type": "secret", "enabled": true},
                {"key": "old", "value": "a b", "type": "default", "enabled": false},
            ],
            "_postman_variable_scope": "environment",
        })
    );
    let endings = FORMATS.map(ExportFormat::file_ending);
    assert_eq!(endings, [".env", ".json", ".postman_environment.json"]);
}

#[test]
fn what_a_format_cannot_hold_is_reported() {
    let mut rows = vec![
        plain_row(name("fine"), "1"),
        plain_row(name("two words"), "2"),
        plain_row(name("a=b"), "3"),
        plain_row(name("off"), "4"),
    ];
    rows[3].enabled = false;
    let left_out = |format| {
        EnvironmentCodec
            .export(format, "dev", &rows, SecretsInExport::Write)
            .left_out
            .into_iter()
            .map(|left| (left.name.to_string(), left.reason))
            .collect::<Vec<_>>()
    };
    let not_possible = LeftOutReason::NameNotPossibleInFormat;
    assert_eq!(
        left_out(ExportFormat::Dotenv),
        [
            ("two words".to_owned(), not_possible),
            ("a=b".to_owned(), not_possible),
            ("off".to_owned(), LeftOutReason::SwitchedOff),
        ]
    );
    assert_eq!(
        left_out(ExportFormat::Json),
        [("off".to_owned(), LeftOutReason::SwitchedOff)]
    );
    assert_eq!(left_out(ExportFormat::Postman), []);
}

struct Pieces(u64);

impl Pieces {
    fn below(&mut self, limit: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (self.0 >> 33) as usize % limit
    }

    fn text(&mut self, pieces: &[&str], longest: usize) -> String {
        (0..self.below(longest + 1))
            .map(|_| pieces[self.below(pieces.len())])
            .collect()
    }
}

#[test]
fn every_name_and_value_comes_back_exactly() {
    const IN_NAMES: [&str; 16] = [
        "a", "B", "0", "_", "-", ".", "/", ":", "ก", "่", "é", "#", " ", "=", "export", "\"",
    ];
    const IN_VALUES: [&str; 32] = [
        "a",
        "Z",
        "0",
        " ",
        "\t",
        "\n",
        "\r",
        "\r\n",
        "'",
        "\"",
        "`",
        "\\",
        "\\n",
        "$",
        "${A}",
        "$(id)",
        "$$",
        "#",
        " #",
        "=",
        "{{x}}",
        "ก่",
        "\u{1f600}",
        "\u{feff}",
        "\u{a0}",
        "\0",
        ",",
        ";",
        "%41",
        "null",
        "\u{2028}",
        "\\u0041",
    ];
    let mut pieces = Pieces(1);
    let mut written = 0;
    for _ in 0..5_000 {
        let Ok(name) = VarName::parse(&pieces.text(&IN_NAMES, 6)) else {
            continue;
        };
        let value = pieces.text(&IN_VALUES, 8);
        let rows = [
            plain_row(name.clone(), &value),
            plain_row(self::name("after"), "last"),
        ];
        for format in FORMATS {
            let file = EnvironmentCodec.export(format, "dev", &rows, SecretsInExport::Write);
            let mut expected = vec![
                (name.to_string(), value.clone()),
                ("after".to_owned(), "last".to_owned()),
            ];
            if !file.left_out.is_empty() {
                assert_eq!(format, ExportFormat::Dotenv, "{name:?}");
                assert!(name.as_str().contains([' ', '#', '=', '"']), "{name:?}");
                expected.remove(0);
            }
            written += expected.len();
            assert_eq!(
                read_back(format, file.text.expose()),
                expected,
                "{format:?} {name:?} {value:?}"
            );
        }
    }
    assert!(written > 10_000);
}
