#![expect(clippy::unwrap_used, reason = "a failed step of a test should stop it")]

mod common;

use std::collections::BTreeSet;
use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};

use common::{Host, order, run};
use serde_json::Value;
use sha2::{Digest, Sha256};

fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("libraries")
}

fn listed() -> Vec<Value> {
    let text = fs::read_to_string(folder().join("libraries.json")).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn text<'a>(library: &'a Value, field: &str) -> &'a str {
    library[field]
        .as_str()
        .unwrap_or_else(|| panic!("no {field} in {library}"))
}

#[test]
fn every_library_is_the_published_file_with_its_source_and_licence() {
    let mut known = BTreeSet::from([folder().join("libraries.json")]);
    for library in listed() {
        let own = folder().join(text(&library, "folder"));
        for field in ["name", "version", "licence", "authors"] {
            assert!(!text(&library, field).is_empty(), "{field} of {library}");
        }
        let source = text(&library, "source");
        assert!(
            source.starts_with("https://registry.npmjs.org/")
                && source.ends_with(&format!("-{}.tgz", text(&library, "version"))),
            "{source}"
        );
        if let Some(notice) = library["notice"].as_str() {
            let notice = own.join(notice);
            assert!(
                fs::read_to_string(&notice).unwrap().len() > 400,
                "{notice:?}"
            );
            known.insert(notice);
        }
        if library["part_of"].is_string() {
            continue;
        }
        assert!(library["notice"].is_string(), "{library}");
        let file = own.join(text(&library, "file"));
        let mut hash = String::new();
        for byte in Sha256::digest(fs::read(&file).unwrap()) {
            write!(hash, "{byte:02x}").unwrap();
        }
        assert_eq!(hash, text(&library, "sha256"), "{file:?}");
        known.insert(file);
    }
    let mut found = BTreeSet::new();
    let mut folders = vec![folder()];
    while let Some(next) = folders.pop() {
        for entry in fs::read_dir(next).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else {
                found.insert(path);
            }
        }
    }
    assert_eq!(found, known);
}

#[test]
fn the_versions_in_the_list_are_the_ones_that_run() {
    let host = Host::silent();
    let source = "for (const name of ['chai', 'lodash', 'moment']) {\n\
                    const found = require(name); console.log(`${name} ${found.version ?? found.VERSION}`);\n\
                  }\n\
                  console.log(`lodash ${_.VERSION}`);";
    assert_eq!(run(&order(source), &host).error, None);
    let lines = host.lines();
    assert_eq!(lines.len(), 4);
    let listed: Vec<String> = listed()
        .iter()
        .map(|library| format!("{} {}", text(library, "name"), text(library, "version")))
        .collect();
    for line in lines {
        let is_known = listed.contains(&line) || line == "chai 4.3.8";
        assert!(is_known, "{line}");
    }
}
