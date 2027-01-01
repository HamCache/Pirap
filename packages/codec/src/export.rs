use pirap_domain::SecretValue;
use pirap_domain::env_file::{
    ExportFormat, ExportRow, ExportedFile, LeftOut, LeftOutReason, SecretsInExport, Sensitivity,
};
use serde_json::{Map, Value, json};

use crate::import::is_a_dotenv_name;

pub(crate) fn export(
    format: ExportFormat,
    environment_name: &str,
    rows: &[ExportRow],
    secrets: SecretsInExport,
) -> ExportedFile {
    let why_left_out = |row: &ExportRow| match format {
        ExportFormat::Postman => None,
        ExportFormat::Dotenv | ExportFormat::Json if !row.enabled => {
            Some(LeftOutReason::SwitchedOff)
        }
        ExportFormat::Dotenv if !is_a_dotenv_name(row.name.as_str()) => {
            Some(LeftOutReason::NameNotPossibleInFormat)
        }
        ExportFormat::Dotenv | ExportFormat::Json => None,
    };
    let left_out = rows
        .iter()
        .filter_map(|row| {
            Some(LeftOut {
                name: row.name.clone(),
                reason: why_left_out(row)?,
            })
        })
        .collect();
    let written = rows.iter().filter(|row| why_left_out(row).is_none());
    let text = match format {
        ExportFormat::Dotenv => written
            .map(|row| format!("{}={}\n", row.name, quoted(row.text_in_file(secrets))))
            .collect(),
        ExportFormat::Json => pretty(&Value::Object(
            written
                .map(|row| {
                    (
                        row.name.as_str().to_owned(),
                        Value::from(row.text_in_file(secrets)),
                    )
                })
                .collect::<Map<_, _>>(),
        )),
        ExportFormat::Postman => pretty(&json!({
            "name": environment_name,
            "values": written
                .map(|row| {
                    json!({
                        "key": row.name.as_str(),
                        "value": row.text_in_file(secrets),
                        "type": postman_type(row.sensitivity),
                        "enabled": row.enabled,
                    })
                })
                .collect::<Vec<_>>(),
            "_postman_variable_scope": "environment",
        })),
    };
    ExportedFile {
        text: SecretValue::new(text),
        left_out,
    }
}

fn pretty(value: &Value) -> String {
    format!("{value:#}\n")
}

fn postman_type(sensitivity: Sensitivity) -> &'static str {
    match sensitivity {
        Sensitivity::Plain => "default",
        Sensitivity::LooksSecret | Sensitivity::Secret => "secret",
    }
}

fn quoted(value: &str) -> String {
    let is_safe = |c: char| c.is_ascii_alphanumeric() || "_-./:@%+,".contains(c);
    if value.chars().all(is_safe) {
        value.to_owned()
    } else if !value.contains(['\'', '\n', '\r']) {
        format!("'{value}'")
    } else {
        let mut quoted = String::with_capacity(value.len() + 2);
        quoted.push('"');
        for character in value.chars() {
            match character {
                '"' | '\\' | '$' | '`' => quoted.extend(['\\', character]),
                '\n' => quoted.push_str("\\n"),
                '\r' => quoted.push_str("\\r"),
                _ => quoted.push(character),
            }
        }
        quoted.push('"');
        quoted
    }
}
