use pirap_domain::env_file::{
    Change, ExportRow, ImportedVariable, SecretsInExport, Sensitivity, export_rows, import_rows,
    source_changes,
};
use pirap_domain::{
    Environment, ImportKind, ImportSource, LevelValues, LocalMap, Origin, SecretMap, SecretSlot,
    SecretValue, VarName, Variable,
};

fn name(text: &str) -> VarName {
    text.parse().expect("a valid name")
}

fn incoming(values: &[(&str, &str)]) -> Vec<ImportedVariable> {
    values
        .iter()
        .enumerate()
        .map(|(index, (text, value))| ImportedVariable {
            name: name(text),
            value: SecretValue::new(*value),
            line: index + 1,
        })
        .collect()
}

fn secrets(values: &[(&str, &str)]) -> SecretMap {
    values
        .iter()
        .map(|(text, value)| (SecretSlot::variable(&name(text)), SecretValue::new(*value)))
        .collect()
}

fn environment(variables: Vec<Variable>) -> Environment {
    Environment {
        variables,
        ..Environment::default()
    }
}

fn off(variable: Variable) -> Variable {
    Variable {
        enabled: false,
        ..variable
    }
}

fn imported(variable: Variable, kind: ImportKind) -> Variable {
    Variable {
        origin: Origin::Imported(kind),
        ..variable
    }
}

#[test]
fn a_row_is_compared_with_the_value_that_is_in_use() {
    let environment = environment(vec![
        Variable::plain(name("same"), "1"),
        Variable::plain(name("changed"), "1"),
        Variable::plain(name("repeated"), "old"),
        Variable::plain(name("repeated"), "1"),
        off(Variable::plain(name("repeated"), "off")),
        off(Variable::plain(name("off"), "1")),
        Variable::secret(name("secret_same")),
        Variable::secret(name("secret_changed")),
        Variable::secret(name("secret_not_here")),
    ]);
    let secrets = secrets(&[("secret_same", "1"), ("secret_changed", "2")]);
    for (text, change) in [
        ("new", Change::Added),
        ("same", Change::Same),
        ("changed", Change::Changed),
        ("repeated", Change::Same),
        ("off", Change::Same),
        ("secret_same", Change::Same),
        ("secret_changed", Change::Changed),
        ("secret_not_here", Change::Changed),
    ] {
        let value = if text == "changed" { "2" } else { "1" };
        let rows = import_rows(
            &incoming(&[(text, value)]),
            &environment,
            &secrets,
            |_, _| false,
        );
        assert_eq!(rows[0].change, change, "{text}");
    }
}

#[test]
fn a_label_stays_and_a_value_that_is_not_secret_gets_none() {
    let environment = environment(vec![Variable::secret(name("plain_name"))]);
    let values = incoming(&[
        ("plain_name", "1"),
        ("api_token", "demo"),
        ("other_token", "x"),
    ]);
    let rows = import_rows(&values, &environment, &SecretMap::new(), |name, value| {
        name.as_str() == "api_token" && value == "demo"
    });
    let labels: Vec<_> = rows
        .iter()
        .map(|row| (row.is_secret, row.secret_parts.len()))
        .collect();
    assert_eq!(labels, [(true, 0), (false, 0), (true, 1)]);
}

#[test]
fn a_changed_source_lists_what_differs_and_what_is_gone() {
    let source = |path: &str| ImportSource {
        kind: ImportKind::Dotenv,
        path: path.to_owned(),
        group: None,
        extra: Default::default(),
    };
    let mut environment = environment(vec![
        imported(Variable::plain(name("same"), "1"), ImportKind::Dotenv),
        imported(Variable::plain(name("changed"), "1"), ImportKind::Dotenv),
        imported(Variable::plain(name("gone"), "1"), ImportKind::Dotenv),
        imported(Variable::plain(name("from_cargo"), "1"), ImportKind::Cargo),
        Variable::plain(name("typed"), "1"),
    ]);
    environment.sources = vec![source(".env")];
    let values = incoming(&[("same", "1"), ("changed", "2"), ("new", "1")]);
    let changes = |environment: &Environment| {
        let changes = source_changes(
            &source(".env"),
            &values,
            environment,
            &SecretMap::new(),
            |_, _| false,
        );
        let rows: Vec<_> = changes
            .rows
            .iter()
            .map(|row| (row.variable.name.to_string(), row.change))
            .collect();
        (rows, changes.gone)
    };
    let expected = vec![
        ("changed".to_owned(), Change::Changed),
        ("new".to_owned(), Change::Added),
    ];
    assert_eq!(
        changes(&environment),
        (expected.clone(), vec![name("gone")])
    );
    environment.sources.push(source(".env.local"));
    assert_eq!(changes(&environment), (expected.clone(), vec![]));

    environment.variables[2].source = Some(".env".to_owned());
    assert_eq!(
        changes(&environment),
        (expected.clone(), vec![name("gone")])
    );
    environment.variables[2].source = Some(".env.local".to_owned());
    environment.sources.pop();
    assert_eq!(changes(&environment), (expected, vec![]));
}

fn exported(variables: &[Variable], locals: &LocalMap, secrets: &SecretMap) -> Vec<ExportRow> {
    export_rows(
        LevelValues {
            variables,
            locals,
            secrets,
        },
        &[],
        |_, _| false,
    )
}

#[test]
fn each_name_is_exported_once_with_the_value_in_use() {
    let variables = [
        Variable::plain(name("repeated"), "first"),
        Variable::plain(name("repeated"), "second"),
        off(Variable::plain(name("repeated"), "third")),
        off(Variable::plain(name("off"), "kept")),
        Variable::secret(name("labelled")),
    ];
    let locals = LocalMap::from([
        (name("off"), "local".to_owned()),
        (name("labelled"), "local".to_owned()),
    ]);
    let rows = exported(&variables, &locals, &secrets(&[("labelled", "s")]));
    let shown: Vec<_> = rows
        .iter()
        .map(|row| {
            let value = row.value.as_ref().map_or("", SecretValue::expose);
            (
                row.name.as_str(),
                value,
                row.sensitivity,
                row.is_local,
                row.enabled,
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            ("repeated", "second", Sensitivity::Plain, false, true),
            ("off", "kept", Sensitivity::Plain, false, false),
            ("labelled", "local", Sensitivity::Secret, true, true),
        ]
    );
}

#[test]
fn a_secret_that_a_script_set_is_exported_as_a_secret() {
    let variables = [Variable::plain(name("session"), "from-the-file")];
    let by_a_script = |text: &str| SecretSlot::set_by_a_script(&name(text));
    let secrets = SecretMap::from([
        (by_a_script("session"), SecretValue::new("blue")),
        (by_a_script("login"), SecretValue::new("horse")),
    ]);
    let rows = exported(&variables, &LocalMap::new(), &secrets);
    for (row, value) in rows.iter().zip(["blue", "horse"]) {
        assert_eq!(row.sensitivity, Sensitivity::Secret);
        assert_eq!(row.text_in_file(SecretsInExport::LeaveEmpty), "");
        assert_eq!(row.text_in_file(SecretsInExport::Write), value);
    }
    assert_eq!(rows.len(), 2);
}

#[test]
fn a_short_secret_does_not_empty_every_value_that_has_its_letters() {
    let variables = [
        Variable::plain(name("stage"), "development"),
        Variable::plain(name("note"), "uses longer-secret here"),
    ];
    let secrets = secrets(&[("pin", "dev"), ("long", "longer-secret")]);
    let rows = exported(&variables, &LocalMap::new(), &secrets);
    assert_eq!(rows[0].sensitivity, Sensitivity::Plain);
    assert_eq!(rows[1].sensitivity, Sensitivity::LooksSecret);
    assert_eq!(
        rows[0].text_in_file(SecretsInExport::LeaveEmpty),
        "development"
    );
    assert_eq!(rows[1].text_in_file(SecretsInExport::LeaveEmpty), "");
    assert_eq!(
        rows[1].text_in_file(SecretsInExport::Write),
        "uses longer-secret here"
    );
}

#[test]
fn an_encoded_copy_of_a_labelled_secret_is_hidden_in_an_export() {
    let variables = [
        Variable::secret(name("door")),
        Variable::plain(name("base64"), "Ymx1ZS1ob3JzZS03"),
        Variable::plain(name("in_a_url"), "https://a.test/?q=blue%2Dhorse%2D7"),
        Variable::plain(name("other_file"), "Z3JlZW4tb3dsLTk5"),
        Variable::plain(name("harmless"), "blue-horses"),
        Variable::plain(name("marked"), "Ymx1ZS1ob3JzZS03"),
    ];
    let values = LevelValues {
        variables: &variables,
        locals: &LocalMap::new(),
        secrets: &secrets(&[("door", "blue-horse-7")]),
    };
    let others = [SecretValue::new("green-owl-99"), SecretValue::new("short")];
    let rows = export_rows(values, &others, |name, _| name.as_str() == "marked");
    let hidden: Vec<&str> = rows
        .iter()
        .filter(|row| row.sensitivity != Sensitivity::Plain)
        .map(|row| row.name.as_str())
        .collect();
    assert_eq!(hidden, ["door", "base64", "in_a_url", "other_file"]);
}
