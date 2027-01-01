#![expect(clippy::unwrap_used, reason = "a failed step of a test should stop it")]

mod files;

use std::fs;
use std::num::NonZeroU32;
use std::os::unix::fs::MetadataExt;

use files::{branch, dev, environment, open, root, save, secret, snapshot, temporary, write};
use pirap_application::ports::{
    DocumentStore, LocalChanges, PrivateFiles, SecretChanges, StoreError,
};
use pirap_domain::{
    ContentHash, DocKind, Document, Draft, FormatVersion, SecretMap, Timestamp, VarName,
    VariableValue,
};
use pirap_store::{FileOptions, Formats, Upgrade, WorkspaceFiles};

const FILE: &str = "pirap/environments/dev.yaml";

fn newer(file: &str) -> StoreError {
    StoreError::NewerFormat {
        file: file.to_owned(),
        needed: FormatVersion::new(NonZeroU32::new(2).unwrap()),
    }
}

fn values(document: &Document) -> Vec<&str> {
    document
        .variables()
        .iter()
        .map(|variable| match &variable.value {
            VariableValue::Plain(value) => value.as_str(),
            VariableValue::Secret => "a secret",
        })
        .collect()
}

#[test]
fn an_older_format_opens_through_every_later_step_and_stays_as_it_is() {
    let vars_to_values: Upgrade = |kind, text| {
        assert_eq!(kind, DocKind::Environment);
        Some(
            text.replace("pirap: 1", "pirap: 2")
                .replace("vars:", "values:"),
        )
    };
    let values_to_variables: Upgrade = |_, text| {
        Some(
            text.replace("pirap: 2", "pirap: 3")
                .replace("values:", "variables:"),
        )
    };
    let options = FileOptions {
        formats: Formats::with_upgrades([vars_to_values, values_to_variables]),
        ..FileOptions::default()
    };
    for (text, value) in [
        ("vars: [{name: a, value: 1.10}]\n", "1.10"),
        ("pirap: 1\nvars: [{name: a, value: one}]\n", "one"),
        ("pirap: 2\nvalues: [{name: a, value: two}]\n", "two"),
        ("pirap: 3\nvariables: [{name: a, value: three}]\n", "three"),
    ] {
        let folder = temporary();
        let file = folder.path().join(FILE);
        write(&file, text);
        let documents = WorkspaceFiles::open(&root(folder.path()), options.clone())
            .unwrap()
            .documents;
        let loaded = documents.load(&dev()).unwrap();
        assert_eq!(values(&loaded.document), [value], "{text}");
        assert_eq!(loaded.hash, ContentHash::of(text.as_bytes()));
        assert_eq!(fs::read_to_string(&file).unwrap(), text);

        write(&file, "pirap: 4\nother: 1\n");
        assert!(matches!(
            documents.load(&dev()),
            Err(StoreError::NewerFormat { needed, .. }) if needed.get() == 4
        ));
    }
}

#[test]
fn an_upgrade_that_gives_up_leaves_the_file_unreadable_and_unchanged() {
    let folder = temporary();
    let text = "pirap: 1\nvariables: []\n";
    write(&folder.path().join(FILE), text);
    let gives_up: Upgrade = |_, _| None;
    let options = FileOptions {
        formats: Formats::with_upgrades([gives_up]),
        ..FileOptions::default()
    };
    let files = WorkspaceFiles::open(&root(folder.path()), options).unwrap();
    assert!(matches!(
        files.documents.load(&dev()),
        Err(StoreError::Parse { line: None, .. })
    ));
    assert_eq!(fs::read_to_string(folder.path().join(FILE)).unwrap(), text);
}

#[test]
fn a_file_without_a_number_is_the_first_format() {
    for text in ["", "# nothing yet\n", "{}", "variables:\n"] {
        let folder = temporary();
        write(&folder.path().join(FILE), text);
        let loaded = open(folder.path()).documents.load(&dev()).unwrap();
        assert_eq!(loaded.document, Document::Environment(Default::default()));
    }
}

#[test]
fn a_newer_format_is_refused_and_keeps_every_byte() {
    let folder = temporary();
    let documents = open(folder.path()).documents;
    let text = "pirap: 2\r\nvariables: {a: {shape: unknown}}\r\n# end";
    write(&folder.path().join(FILE), text);
    let hash = ContentHash::of(text.as_bytes());
    let before = snapshot(folder.path());

    let file = "environments/dev.yaml";
    assert_eq!(documents.load(&dev()), Err(newer(file)));
    let message = newer(file).to_string();
    assert!(message.contains("format 2") && message.contains("up to 1"));
    for base in [None, Some(hash)] {
        assert_eq!(documents.save(save("mine", base)), Err(newer(file)));
    }
    assert_eq!(
        documents.delete(&dev(), &hash, PrivateFiles::Remove),
        Err(newer(file))
    );
    let secrets = SecretChanges {
        set: secret("s"),
        ..SecretChanges::default()
    };
    assert_eq!(documents.change_secrets(&dev(), secrets), Err(newer(file)));
    assert_eq!(snapshot(folder.path()), before);
}

#[test]
fn a_newer_file_beside_the_document_is_refused_too() {
    let folder = temporary();
    let documents = open(folder.path()).documents;
    let hash = documents.save(save("a", None)).unwrap();
    let secrets = SecretChanges {
        set: secret("s"),
        ..SecretChanges::default()
    };
    let locals = LocalChanges {
        set: [(VarName::parse("a").unwrap(), "1".into())].into(),
        ..LocalChanges::default()
    };
    let beside = folder.path().join("pirap/environments");

    write(&beside.join("dev.local"), "pirap: 2\nvalues: 1\n");
    let before = snapshot(folder.path());
    let file = "environments/dev.local";
    assert_eq!(documents.load(&dev()), Err(newer(file)));
    assert_eq!(documents.change_locals(&dev(), locals), Err(newer(file)));
    assert_eq!(snapshot(folder.path()), before);

    write(&beside.join("dev.secret"), "pirap: 2\nsecrets: 1\n");
    let before = snapshot(folder.path());
    let file = "environments/dev.secret";
    assert_eq!(documents.load(&dev()), Err(newer(file)));
    let mut request = save("b", Some(hash));
    request.secrets = secrets;
    let inode = || fs::metadata(beside.join("dev.secret")).unwrap().ino();
    let inode_before = inode();
    assert_eq!(documents.save(request), Err(newer(file)));
    assert_eq!(snapshot(folder.path()), before);
    assert_eq!(inode(), inode_before, "the file is not written again");
}

#[test]
fn a_document_is_not_deleted_while_a_newer_file_is_beside_it() {
    for name in ["dev.secret", "dev.local"] {
        let folder = temporary();
        let documents = open(folder.path()).documents;
        let hash = documents.save(save("a", None)).unwrap();
        let beside = folder.path().join("pirap/environments").join(name);
        write(&beside, "pirap: 2\nnew: shape\n");
        let before = snapshot(folder.path());
        let deleted = documents.delete(&dev(), &hash, PrivateFiles::Remove);
        assert_eq!(snapshot(folder.path()), before, "{name}");
        assert_eq!(deleted, Err(newer(&format!("environments/{name}"))));

        documents.delete(&dev(), &hash, PrivateFiles::Keep).unwrap();
        assert!(beside.exists());
        write(&folder.path().join(FILE), "");
        write(&beside, "values: [broken\n");
        let hash = ContentHash::of(b"");
        documents
            .delete(&dev(), &hash, PrivateFiles::Remove)
            .unwrap();
        assert!(!beside.exists());
    }
}

#[test]
fn a_newer_draft_is_refused_and_still_listed() {
    let folder = temporary();
    let documents = open(folder.path()).documents;
    let main = branch("branch:main");
    let draft = Draft {
        path: dev(),
        branch: main.clone(),
        base: None,
        changed_at: Timestamp::from_millis(1),
        typed_over_scripts: Default::default(),
        scripts_wrote_last: Default::default(),
        document: environment("a"),
    };
    documents.save_draft(&draft, &SecretMap::new()).unwrap();
    let file = "drafts/main/environments/dev.yaml";
    write(
        &folder.path().join("pirap").join(file),
        "pirap: 2\nnew: 1\n",
    );
    assert_eq!(documents.load_draft(&main, &dev()), Err(newer(file)));
    assert_eq!(documents.list_drafts().unwrap().len(), 1);
}

#[test]
fn a_file_typed_by_hand_keeps_its_text() {
    let folder = temporary();
    let documents = open(folder.path()).documents;
    let text = "pirap: 1\nvariables:\n- {name: a, value: 1.10}\n- {name: b, value: no}\n- {name: c, value: 0755}\n- {name: d, value: 1e3}\nfuture: {version: 1.10, code: 0755, flag: no}\n";
    write(&folder.path().join(FILE), text);
    let loaded = documents.load(&dev()).unwrap();
    assert_eq!(values(&loaded.document), ["1.10", "no", "0755", "1e3"]);
    let mut request = save("x", Some(loaded.hash));
    request.document = pirap_application::save_guard::clear(loaded.document.clone());
    documents.save(request).unwrap();
    assert_eq!(documents.load(&dev()).unwrap().document, loaded.document);
    let written = fs::read_to_string(folder.path().join(FILE)).unwrap();
    for kept in ["1.10", "0755", "1e3"] {
        assert!(written.contains(kept), "{written}");
    }
    let Document::Environment(environment) = loaded.document else {
        panic!("an environment");
    };
    assert_eq!(
        environment.extra["future"],
        serde_json::json!({"version": "1.10", "code": "0755", "flag": "no"})
    );
}

#[test]
fn a_broken_file_names_its_line_and_never_its_text() {
    let folder = temporary();
    let documents = open(folder.path()).documents;
    documents.save(save("a", None)).unwrap();
    for (name, text, line) in [
        ("dev.yaml", "pirap: 1\nname: \"hunter2\n", 2),
        ("dev.yaml", "pirap: 1\n<<<<<<< HEAD\nname: hunter2\n", 2),
        ("dev.yaml", "pirap: zero\n", 1),
        (
            "dev.yaml",
            "pirap: 1\nvariables:\n- {name: a, secret: true, value: hunter2}\n",
            3,
        ),
    ] {
        write(&folder.path().join("pirap/environments").join(name), text);
        let error = documents.load(&dev()).unwrap_err();
        assert!(!format!("{error} {error:?}").contains("hunter2"));
        assert_eq!(
            error,
            StoreError::Parse {
                file: format!("environments/{name}"),
                line: Some(line)
            }
        );
    }
}

#[test]
fn a_kind_of_a_later_phase_is_named() {
    let folder = temporary();
    write(&folder.path().join("pirap/nfts/a.yaml"), "pirap: 1\n");
    let loaded = open(folder.path())
        .documents
        .load(&files::path("nfts/a.yaml"));
    assert_eq!(loaded, Err(StoreError::UnsupportedKind(DocKind::Nft)));
}
