use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use proc_macro2::{Delimiter, Group, Ident, TokenStream, TokenTree};
use quote::ToTokens;
use serde_json::Value;

const DOMAIN: &str = "pirap-domain";
const APPLICATION: &str = "pirap-application";
const COMPOSITION_ROOT: &str = "pirap";
const CROSS_CRATE_TESTS: &str = "pirap-e2e";
const SCREENS: &str = "pirap-ui";
const COMPONENTS: &str = "pirap-components";
const DESIGN_BASE: [&str; 3] = ["pirap-icons", "pirap-themes", "pirap-text"];

const DOMAIN_MAY_USE: [&str; 8] = [
    "idna",
    "indexmap",
    "psl",
    "serde",
    "serde_json",
    "sha2",
    "thiserror",
    "unicode-normalization",
];
const APPLICATION_MAY_USE: [&str; 7] = [
    DOMAIN,
    "indexmap",
    "serde",
    "serde_json",
    "sha2",
    "thiserror",
    "unicode-normalization",
];

const STANDARD_ROOTS: [&str; 3] = ["std", "core", "alloc"];
const OUTSIDE_WORLD: [&str; 5] = ["fs", "net", "process", "env", "os"];
const FILE_TYPES: [&str; 2] = ["File", "OpenOptions"];
const DISK_METHODS: [&str; 10] = [
    "exists",
    "try_exists",
    "is_file",
    "is_dir",
    "is_symlink",
    "metadata",
    "symlink_metadata",
    "canonicalize",
    "read_dir",
    "read_link",
];
const CODE_FROM_ELSEWHERE: [&str; 3] = ["include", "include_str", "include_bytes"];
const SAVE_GUARD: &str = "application/src/save_guard.rs";
const TESTING: &str = "testing";
const TESTING_OF_APPLICATION: &str = "pirap-application/testing";
const YAML_WRITER: &str = "write_file";
const YAML_CRATE: &str = "serde_saphyr";

#[derive(Debug, PartialEq, Eq)]
struct Violation {
    line: usize,
    what: String,
}

fn violation(at: &Ident, what: impl Into<String>) -> Violation {
    Violation {
        line: at.span().start().line,
        what: what.into(),
    }
}

fn plain(ident: &Ident) -> String {
    let text = ident.to_string();
    text.strip_prefix("r#").map(str::to_owned).unwrap_or(text)
}

fn is_punct(token: Option<&TokenTree>, wanted: char) -> bool {
    matches!(token, Some(TokenTree::Punct(punct)) if punct.as_char() == wanted)
}

fn is_path_separator(tokens: &[TokenTree]) -> bool {
    is_punct(tokens.first(), ':') && is_punct(tokens.get(1), ':')
}

fn parse(source: &str) -> TokenStream {
    syn::parse_file(source)
        .expect("the source of this workspace parses")
        .into_token_stream()
}

fn reaches_outside(source: &str) -> Vec<Violation> {
    let mut found = Vec::new();
    find_outside_world(parse(source), Place::Code, &mut found);
    found
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Code,
    Attribute,
}

fn find_outside_world(stream: TokenStream, place: Place, found: &mut Vec<Violation>) {
    let tokens: Vec<TokenTree> = stream.into_iter().collect();
    for (index, token) in tokens.iter().enumerate() {
        let before = &tokens[..index];
        let after = &tokens[index + 1..];
        match token {
            TokenTree::Group(group) => {
                let opens_an_attribute = group.delimiter() == Delimiter::Bracket
                    && (is_punct(before.last(), '#')
                        || (is_punct(before.last(), '!')
                            && is_punct(before.iter().rev().nth(1), '#')));
                let inside = if opens_an_attribute {
                    Place::Attribute
                } else {
                    place
                };
                find_outside_world(group.stream(), inside, found);
            }
            TokenTree::Ident(ident) => {
                found.extend(outside_world_at(ident, before, after));
                if place == Place::Attribute && is_module_path(ident, after) {
                    found.push(violation(ident, "a module from another path"));
                }
            }
            TokenTree::Punct(_) | TokenTree::Literal(_) => {}
        }
    }
}

fn is_module_path(ident: &Ident, after: &[TokenTree]) -> bool {
    plain(ident) == "path" && is_punct(after.first(), '=')
}

fn outside_world_at(ident: &Ident, before: &[TokenTree], after: &[TokenTree]) -> Vec<Violation> {
    let name = plain(ident);
    let name = name.as_str();
    let follows_path = before.len() >= 2 && is_path_separator(&before[before.len() - 2..]);
    let follows_dot = is_punct(before.last(), '.');
    let is_called = matches!(
        after.first(),
        Some(TokenTree::Group(group)) if group.delimiter() == Delimiter::Parenthesis
    ) || is_path_separator(after);

    if STANDARD_ROOTS.contains(&name) && !follows_dot {
        return below_the_standard_root(ident, after);
    }
    if FILE_TYPES.contains(&name) {
        return vec![violation(ident, format!("the file type {name}"))];
    }
    if DISK_METHODS.contains(&name) && (follows_path || (follows_dot && is_called)) {
        return vec![violation(ident, format!("the disk method {name}"))];
    }
    if CODE_FROM_ELSEWHERE.contains(&name) && is_punct(after.first(), '!') {
        return vec![violation(ident, format!("the macro {name}!"))];
    }
    Vec::new()
}

fn below_the_standard_root(root: &Ident, after: &[TokenTree]) -> Vec<Violation> {
    if !is_path_separator(after) {
        return vec![violation(root, "the whole standard library under a name")];
    }
    match after.get(2) {
        Some(TokenTree::Ident(module)) => outside_module(module).into_iter().collect(),
        Some(TokenTree::Group(group)) if group.delimiter() == Delimiter::Brace => {
            inside_a_use_group(group)
        }
        Some(_) | None => vec![violation(root, "every module of the standard library")],
    }
}

fn outside_module(module: &Ident) -> Option<Violation> {
    let name = plain(module);
    OUTSIDE_WORLD
        .contains(&name.as_str())
        .then(|| violation(module, format!("std::{name}")))
}

fn inside_a_use_group(group: &Group) -> Vec<Violation> {
    let tokens: Vec<TokenTree> = group.stream().into_iter().collect();
    tokens
        .split(|token| is_punct(Some(token), ','))
        .flat_map(|item| match item.first() {
            Some(TokenTree::Ident(module)) if plain(module) == "self" => {
                vec![violation(module, "the whole standard library under a name")]
            }
            Some(TokenTree::Ident(module)) => outside_module(module).into_iter().collect(),
            Some(TokenTree::Group(nested)) => inside_a_use_group(nested),
            Some(TokenTree::Punct(star)) => vec![Violation {
                line: star.span().start().line,
                what: "every module of the standard library".to_owned(),
            }],
            Some(TokenTree::Literal(_)) | None => Vec::new(),
        })
        .collect()
}

fn makes_cleared(source: &str) -> Vec<Violation> {
    let mut found = Vec::new();
    find_cleared(parse(source), &mut found);
    found
}

fn find_cleared(stream: TokenStream, found: &mut Vec<Violation>) {
    let tokens: Vec<TokenTree> = stream.into_iter().collect();
    for (index, token) in tokens.iter().enumerate() {
        match token {
            TokenTree::Group(group) => find_cleared(group.stream(), found),
            TokenTree::Ident(ident) if plain(ident) == "Cleared" => {
                let follows_for = matches!(
                    index.checked_sub(1).and_then(|before| tokens.get(before)),
                    Some(TokenTree::Ident(before)) if plain(before) == "for"
                );
                let after = after_generics(&tokens[index + 1..]);
                let is_built = matches!(
                    after.first(),
                    Some(TokenTree::Group(group))
                        if group.delimiter() == Delimiter::Parenthesis
                ) || is_path_separator(after);
                let is_renamed = matches!(
                    after.first(),
                    Some(TokenTree::Ident(next)) if plain(next) == "as"
                );
                if follows_for || is_built || is_renamed {
                    found.push(violation(ident, "Cleared is made outside the save guard"));
                }
            }
            TokenTree::Ident(_) | TokenTree::Punct(_) | TokenTree::Literal(_) => {}
        }
    }
}

fn after_generics(tokens: &[TokenTree]) -> &[TokenTree] {
    let start = if is_path_separator(tokens) && is_punct(tokens.get(2), '<') {
        2
    } else {
        0
    };
    if !is_punct(tokens.get(start), '<') {
        return tokens;
    }
    let mut depth = 0_usize;
    for (index, token) in tokens.iter().enumerate().skip(start) {
        if is_punct(Some(token), '<') {
            depth += 1;
        } else if is_punct(Some(token), '>') {
            depth -= 1;
            if depth == 0 {
                return &tokens[index + 1..];
            }
        }
    }
    &[]
}

fn public_ways_to_make_cleared(source: &str) -> Vec<String> {
    let file = syn::parse_file(source).expect("the source of this workspace parses");
    let is_public =
        |visibility: &syn::Visibility| !matches!(visibility, syn::Visibility::Inherited);
    let gives_cleared = |signature: &syn::Signature| {
        let output = signature.output.to_token_stream();
        output.to_string().contains("Cleared") || has_ident(output, "Self")
    };
    let mut ways = Vec::new();
    for item in file.items {
        match item {
            syn::Item::Struct(item) if item.ident == "Cleared" => {
                if item.fields.iter().any(|field| is_public(&field.vis)) {
                    ways.push("a public field".to_owned());
                }
                let derives = item.attrs.iter().map(ToTokens::to_token_stream);
                for name in ["Default", "Deserialize"] {
                    if derives.clone().any(|derive| has_ident(derive, name)) {
                        ways.push(format!("derive {name}"));
                    }
                }
            }
            syn::Item::Fn(item) if is_public(&item.vis) && gives_cleared(&item.sig) => {
                ways.push(item.sig.ident.to_string());
            }
            syn::Item::Impl(item) if has_ident(item.self_ty.to_token_stream(), "Cleared") => {
                for member in item.items {
                    if let syn::ImplItem::Fn(member) = member
                        && (item.trait_.is_some() || is_public(&member.vis))
                        && gives_cleared(&member.sig)
                    {
                        ways.push(format!("Cleared::{}", member.sig.ident));
                    }
                }
            }
            _ => {}
        }
    }
    ways
}

struct Function {
    signature: TokenStream,
    body: TokenStream,
    attributes: TokenStream,
    name: Ident,
    serializes: Option<String>,
}

fn functions_outside_tests(items: Vec<syn::Item>) -> Vec<Function> {
    let mut functions = Vec::new();
    for item in items {
        match item {
            syn::Item::Fn(item) if !is_for_tests(&item.attrs) => {
                functions.push(function(item.sig, item.block, &item.attrs, None));
            }
            syn::Item::Mod(module) if !is_for_tests(&module.attrs) => {
                let inside = module.content.map(|(_, items)| items).unwrap_or_default();
                functions.extend(functions_outside_tests(inside));
            }
            syn::Item::Impl(item) if !is_for_tests(&item.attrs) => {
                let serializes = item
                    .trait_
                    .as_ref()
                    .is_some_and(|(path, _)| has_ident(path.to_token_stream(), "Serialize"))
                    .then(|| first_ident(item.self_ty.to_token_stream()))
                    .flatten();
                for member in item.items {
                    if let syn::ImplItem::Fn(member) = member {
                        let block = Box::new(member.block);
                        functions.push(function(
                            member.sig,
                            block,
                            &member.attrs,
                            serializes.clone(),
                        ));
                    }
                }
            }
            syn::Item::Trait(item) => {
                for member in item.items {
                    if let syn::TraitItem::Fn(member) = member
                        && let Some(block) = member.default
                    {
                        functions.push(function(member.sig, Box::new(block), &member.attrs, None));
                    }
                }
            }
            _ => {}
        }
    }
    functions
}

fn function(
    signature: syn::Signature,
    body: Box<syn::Block>,
    attributes: &[syn::Attribute],
    serializes: Option<String>,
) -> Function {
    Function {
        name: signature.ident.clone(),
        signature: signature.into_token_stream(),
        body: body.into_token_stream(),
        attributes: attributes.iter().map(ToTokens::to_token_stream).collect(),
        serializes,
    }
}

fn is_for_tests(attributes: &[syn::Attribute]) -> bool {
    attributes.iter().any(|attribute| {
        let text = attribute.to_token_stream().to_string().replace(' ', "");
        text == "#[cfg(test)]" || text == "#[test]"
    })
}

fn first_ident(stream: TokenStream) -> Option<String> {
    stream.into_iter().find_map(|token| match token {
        TokenTree::Ident(ident) => Some(plain(&ident)),
        TokenTree::Group(group) => first_ident(group.stream()),
        TokenTree::Punct(_) | TokenTree::Literal(_) => None,
    })
}

fn makers_of_cleared(source: &str) -> Vec<(String, bool)> {
    let file = syn::parse_file(source).expect("the source of this workspace parses");
    functions_outside_tests(file.items)
        .into_iter()
        .filter(|function| {
            let mut made = Vec::new();
            find_cleared(function.body.clone(), &mut made);
            !made.is_empty()
        })
        .map(|function| {
            let attributes = function.attributes.to_string().replace(' ', "");
            let is_only_for_tests = attributes == "#[cfg(feature=\"testing\")]";
            (function.name.to_string(), is_only_for_tests)
        })
        .collect()
}

fn unguarded_yaml(source: &str) -> Vec<Violation> {
    let file = syn::parse_file(source).expect("the source of this workspace parses");
    let guarded: Vec<String> = file
        .items
        .iter()
        .filter_map(|item| match item {
            syn::Item::Struct(item) => Some(item),
            _ => None,
        })
        .filter(|item| has_ident(item.fields.to_token_stream(), "Cleared"))
        .map(|item| plain(&item.ident))
        .collect();
    let functions = functions_outside_tests(file.items);
    let writes_a_document = |function: &Function| has_ident(function.body.clone(), YAML_WRITER);
    let wrappers: Vec<&String> = functions
        .iter()
        .filter(|function| writes_a_document(function))
        .filter_map(|function| function.serializes.as_ref())
        .filter(|name| !guarded.contains(name))
        .collect();
    functions
        .iter()
        .filter(|function| function.serializes.is_none())
        .filter(|function| !has_ident(function.signature.clone(), "Cleared"))
        .filter(|function| {
            let names = |stream: &TokenStream, name: &str| has_ident(stream.clone(), name);
            let takes_a_document = names(&function.signature, "Document");
            writes_a_document(function)
                || wrappers.iter().any(|name| names(&function.body, name))
                || (takes_a_document
                    && names(&function.body, YAML_CRATE)
                    && writes_with_the_yaml_crate(function.body.clone()))
        })
        .map(|function| violation(&function.name, "YAML of a document without the save guard"))
        .collect()
}

fn writes_with_the_yaml_crate(stream: TokenStream) -> bool {
    let tokens: Vec<TokenTree> = stream.into_iter().collect();
    tokens.iter().enumerate().any(|(index, token)| match token {
        TokenTree::Group(group) => writes_with_the_yaml_crate(group.stream()),
        TokenTree::Ident(ident) if plain(ident) == YAML_CRATE => {
            let after = &tokens[index + 1..];
            let is_writer = matches!(
                after.get(2),
                Some(TokenTree::Ident(name)) if plain(name).starts_with("to_") || plain(name) == "Serializer"
            );
            is_path_separator(after) && is_writer
        }
        TokenTree::Ident(_) | TokenTree::Punct(_) | TokenTree::Literal(_) => false,
    })
}

fn has_ident(stream: TokenStream, wanted: &str) -> bool {
    stream.into_iter().any(|token| match token {
        TokenTree::Ident(ident) => plain(&ident) == wanted,
        TokenTree::Group(group) => has_ident(group.stream(), wanted),
        TokenTree::Punct(_) | TokenTree::Literal(_) => false,
    })
}

struct Package {
    name: String,
    folder: PathBuf,
    has_build_script: bool,
    dependencies: Vec<Dependency>,
    turns_on: Vec<String>,
}

struct Dependency {
    name: String,
    is_for_tests: bool,
    features: Vec<String>,
}

fn text(value: &Value) -> &str {
    value.as_str().expect("cargo metadata gives text here")
}

fn list(value: &Value) -> &[Value] {
    value.as_array().expect("cargo metadata gives a list here")
}

fn texts(value: &Value) -> Vec<String> {
    list(value)
        .iter()
        .map(|item| text(item).to_owned())
        .collect()
}

fn opens_the_save_guard(package: &Package) -> bool {
    let has_testing = |dependency: &Dependency| {
        dependency.name == APPLICATION
            && !dependency.is_for_tests
            && dependency.features.iter().any(|feature| feature == TESTING)
    };
    package.name != CROSS_CRATE_TESTS
        && (package.dependencies.iter().any(has_testing)
            || (package.turns_on.iter()).any(|feature| feature == TESTING_OF_APPLICATION))
}

fn packages() -> Vec<Package> {
    let output = Command::new(env!("CARGO"))
        .args([
            "metadata",
            "--no-deps",
            "--format-version",
            "1",
            "--offline",
        ])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("cargo runs");
    assert!(output.status.success(), "cargo metadata failed");
    let metadata: Value = serde_json::from_slice(&output.stdout).expect("cargo prints JSON");
    list(&metadata["packages"])
        .iter()
        .map(|package| Package {
            name: text(&package["name"]).to_owned(),
            folder: Path::new(text(&package["manifest_path"]))
                .parent()
                .expect("a manifest is in a folder")
                .to_owned(),
            has_build_script: list(&package["targets"])
                .iter()
                .flat_map(|target| list(&target["kind"]))
                .any(|kind| kind == "custom-build"),
            dependencies: list(&package["dependencies"])
                .iter()
                .map(|dependency| Dependency {
                    name: text(&dependency["name"]).to_owned(),
                    is_for_tests: dependency["kind"] == "dev",
                    features: texts(&dependency["features"]),
                })
                .collect(),
            turns_on: package["features"]
                .as_object()
                .expect("cargo metadata gives a map here")
                .values()
                .flat_map(texts)
                .collect(),
        })
        .collect()
}

fn wrong_dependencies(package: &Package, workspace: &[String]) -> Vec<String> {
    let is_ours = |name: &str| workspace.iter().any(|ours| ours == name);
    let is_allowed = |dependency: &Dependency| {
        let name = dependency.name.as_str();
        match package.name.as_str() {
            CROSS_CRATE_TESTS => true,
            COMPOSITION_ROOT => name != CROSS_CRATE_TESTS,
            DOMAIN if dependency.is_for_tests => !is_ours(name),
            DOMAIN => DOMAIN_MAY_USE.contains(&name),
            APPLICATION if dependency.is_for_tests => {
                !is_ours(name) || matches!(name, DOMAIN | APPLICATION)
            }
            APPLICATION => APPLICATION_MAY_USE.contains(&name),
            base if DESIGN_BASE.contains(&base) => !is_ours(name) || name == DOMAIN,
            COMPONENTS => !is_ours(name) || name == DOMAIN || DESIGN_BASE.contains(&name),
            SCREENS => {
                !is_ours(name)
                    || matches!(name, DOMAIN | APPLICATION | COMPONENTS)
                    || DESIGN_BASE.contains(&name)
            }
            _adapter => !is_ours(name) || matches!(name, DOMAIN | APPLICATION),
        }
    };
    package
        .dependencies
        .iter()
        .filter(|dependency| !is_allowed(dependency))
        .map(|dependency| format!("{} must not depend on {}", package.name, dependency.name))
        .collect()
}

fn rust_files(folder: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in fs::read_dir(folder).expect("a source folder is readable") {
        let path = entry.expect("a folder entry is readable").path();
        if path.is_dir() {
            files.extend(rust_files(&path));
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            files.push(path);
        }
    }
    files.sort();
    files
}

fn check_files(files: &[PathBuf], check: impl Fn(&str) -> Vec<Violation>) -> Vec<String> {
    files
        .iter()
        .flat_map(|file| {
            let source = fs::read_to_string(file).expect("a source file is readable");
            check(&source)
                .into_iter()
                .map(|v| format!("{}:{}: {}", file.display(), v.line, v.what))
                .collect::<Vec<_>>()
        })
        .collect()
}

fn package<'a>(packages: &'a [Package], name: &str) -> &'a Package {
    packages
        .iter()
        .find(|package| package.name == name)
        .expect("the workspace has this crate")
}

#[test]
fn every_crate_depends_only_on_the_layers_below_it() {
    let packages = packages();
    let names: Vec<String> = packages.iter().map(|p| p.name.clone()).collect();
    let wrong: Vec<String> = packages
        .iter()
        .flat_map(|package| wrong_dependencies(package, &names))
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn the_dependency_rule_sees_each_kind_of_mistake() {
    let workspace: Vec<String> = [
        DOMAIN,
        APPLICATION,
        COMPOSITION_ROOT,
        CROSS_CRATE_TESTS,
        SCREENS,
        COMPONENTS,
        DESIGN_BASE[0],
        DESIGN_BASE[1],
        DESIGN_BASE[2],
        "pirap-store",
    ]
    .map(str::to_owned)
    .into();
    let is_wrong = |from: &str, to: &str, is_for_tests: bool| {
        let package = Package {
            name: from.to_owned(),
            folder: PathBuf::new(),
            has_build_script: false,
            dependencies: vec![Dependency {
                name: to.to_owned(),
                is_for_tests,
                features: Vec::new(),
            }],
            turns_on: Vec::new(),
        };
        !wrong_dependencies(&package, &workspace).is_empty()
    };
    for (from, to, is_for_tests) in [
        (DOMAIN, "tokio", false),
        (DOMAIN, APPLICATION, false),
        (DOMAIN, "pirap-store", true),
        (APPLICATION, "pirap-store", false),
        (APPLICATION, "pirap-ui", true),
        (APPLICATION, "gix", false),
        ("pirap-store", "pirap-ui", false),
        ("pirap-ui", "pirap-store", true),
        ("pirap-net", "pirap-store", false),
        ("pirap-store", COMPONENTS, false),
        ("pirap-store", "pirap-text", false),
        (APPLICATION, "pirap-text", false),
        (COMPONENTS, APPLICATION, false),
        (COMPONENTS, APPLICATION, true),
        (COMPONENTS, SCREENS, false),
        ("pirap-icons", APPLICATION, false),
        ("pirap-themes", "pirap-icons", false),
        ("pirap-text", COMPONENTS, false),
        (COMPOSITION_ROOT, CROSS_CRATE_TESTS, false),
    ] {
        assert!(is_wrong(from, to, is_for_tests), "{from} -> {to}");
    }
    for (from, to, is_for_tests) in [
        (DOMAIN, "serde", false),
        (DOMAIN, "proptest", true),
        (APPLICATION, DOMAIN, false),
        ("pirap-store", APPLICATION, false),
        ("pirap-store", "gix", false),
        ("pirap-text", DOMAIN, false),
        ("pirap-text", "jiff", false),
        (COMPONENTS, DOMAIN, false),
        (COMPONENTS, "pirap-icons", false),
        (SCREENS, COMPONENTS, false),
        (SCREENS, "pirap-text", false),
        (SCREENS, APPLICATION, false),
        (COMPOSITION_ROOT, "pirap-store", false),
        (CROSS_CRATE_TESTS, "pirap-store", true),
    ] {
        assert!(!is_wrong(from, to, is_for_tests), "{from} -> {to}");
    }
}

#[test]
fn domain_and_application_never_reach_the_outside_world() {
    let packages = packages();
    for name in [DOMAIN, APPLICATION] {
        let package = package(&packages, name);
        assert!(!package.has_build_script, "{name} has a build script");
        let files = rust_files(&package.folder.join("src"));
        assert!(!files.is_empty());
        let root = fs::read_to_string(package.folder.join("src/lib.rs"))
            .expect("the crate has a root file");
        assert!(
            root.contains("#![forbid(unsafe_code)]"),
            "{name} forbids unsafe code"
        );
        let wrong = check_files(&files, reaches_outside);
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }
}

#[test]
fn only_the_save_guard_makes_a_cleared_document() {
    let mut guards = 0;
    let mut files = Vec::new();
    for package in packages() {
        for file in rust_files(&package.folder.join("src")) {
            if file.ends_with(SAVE_GUARD) {
                guards += 1;
                let source = fs::read_to_string(&file).expect("a source file is readable");
                assert_eq!(public_ways_to_make_cleared(&source), ["clear"]);
                assert_eq!(
                    makers_of_cleared(&source),
                    [("clear".to_owned(), true), ("pass".to_owned(), false)]
                );
            } else {
                files.push(file);
            }
        }
    }
    assert_eq!(guards, 1, "the save guard is in {SAVE_GUARD}");
    let wrong = check_files(&files, makes_cleared);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn the_door_for_tests_is_shut_in_the_app() {
    let packages = packages();
    let open: Vec<&str> = packages
        .iter()
        .filter(|package| opens_the_save_guard(package))
        .map(|package| package.name.as_str())
        .collect();
    assert_eq!(open, [""; 0]);

    let package = |is_for_tests: bool, turns_on: &[&str]| Package {
        name: "pirap-store".to_owned(),
        folder: PathBuf::new(),
        has_build_script: false,
        dependencies: vec![Dependency {
            name: APPLICATION.to_owned(),
            is_for_tests,
            features: vec![TESTING.to_owned()],
        }],
        turns_on: turns_on.iter().map(|text| (*text).to_owned()).collect(),
    };
    assert!(opens_the_save_guard(&package(false, &[])));
    assert!(opens_the_save_guard(&package(
        true,
        &[TESTING_OF_APPLICATION]
    )));
    assert!(!opens_the_save_guard(&package(true, &[])));
}

#[test]
fn no_adapter_writes_the_yaml_of_a_document_around_the_guard() {
    let files: Vec<PathBuf> = packages()
        .iter()
        .filter(|package| package.name != DOMAIN)
        .flat_map(|package| rust_files(&package.folder.join("src")))
        .collect();
    let wrong = check_files(&files, unguarded_yaml);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn yaml_around_the_guard_is_seen() {
    let wrapper = "struct Body<'a>(&'a Document); \
        impl Serialize for Body<'_> { fn serialize<S: Serializer>(&self, s: S) { self.0.write_file(s) } }";
    let guarded_wrapper = wrapper.replace("&'a Document", "&'a Cleared<Document>");
    for source in [
        "fn f(d: &Document) { d.write_file(s); }",
        "impl Store { fn f(&self, d: &Document) { d.write_file(s); } }",
        "mod a { fn f(d: &Document) { run(|| Document::write_file(d, s)); } }",
        "fn f(d: &Document) -> String { serde_saphyr::to_string(d) }",
        "fn f(d: &Document) { m!(serde_saphyr::to_io_writer(w, d)); }",
        "trait T { fn f(d: &Document) { d.write_file(s); } }",
        &format!("{wrapper} fn f(d: &Draft) {{ put(&Body(&d.document)); }}"),
    ] {
        assert!(!unguarded_yaml(source).is_empty(), "missed: {source}");
    }
    for source in [
        "fn f(d: &Cleared<Document>) { d.get().write_file(s); }",
        "fn f(d: &Draft) { serde_saphyr::to_string(d); }",
        "fn f(t: &str) -> Document { serde_saphyr::from_str(t) }",
        "#[cfg(test)] mod tests { fn f(d: &Document) { d.write_file(s); } }",
        &format!("{wrapper} fn f(d: &Cleared<Document>) {{ put(&Body(d.get())); }}"),
        &format!("{guarded_wrapper} fn f(r: Request) {{ put(&Body(&r.document)); }}"),
    ] {
        assert_eq!(unguarded_yaml(source), [], "wrongly refused: {source}");
    }
}

#[test]
fn a_second_maker_of_cleared_is_seen() {
    let source = "#[cfg(feature = \"testing\")] pub fn clear(d: D) -> Cleared<D> { Cleared::new(d) } \
        impl Guard { pub fn pass(d: D) -> Passed { Passed { d: Cleared::new(d) } } \
        pub fn skip(d: D) -> Passed { Passed { d: Cleared(d) } } }";
    let names: Vec<(String, bool)> = makers_of_cleared(source);
    let expected = [("clear", true), ("pass", false), ("skip", false)];
    assert_eq!(names, expected.map(|(name, only)| (name.to_owned(), only)));
}

#[test]
fn the_scanner_sees_every_way_to_the_outside() {
    for source in [
        "use std::fs;",
        "use std::{fs, net::TcpStream};",
        "use std::{path::Path, process::Command};",
        "use std::{io, {collections::BTreeMap, env}};",
        "use std::fs as disk;",
        "use std::fs::*;",
        "use ::std::fs;",
        "use {std::fs};",
        "use r#std::r#fs;",
        "use std as s;",
        "use std::{self as s};",
        "use std::*;",
        "use std::{*};",
        "use core::net::IpAddr;",
        "use std::os::unix::net::UnixStream;",
        "pub use std::process;",
        "extern crate std as s;",
        "extern crate std;",
        "fn f() { std::fs::read(\"a\"); }",
        "fn f() { ::std::fs::read(\"a\"); }",
        "fn f() -> u8 { return ::std::process::exit(1); }",
        "fn f() { let x: std::net::TcpStream; }",
        "fn f() { std::env::var(\"HOME\"); }",
        "fn f() { vec![std::fs::read(\"a\")]; }",
        "fn f() { println!(\"{:?}\", std::env::args()); }",
        "macro_rules! m { () => { std::fs::read(\"a\") }; }",
        "macro_rules! m { () => { use std::{io, fs}; }; }",
        "fn f() { m!(std); }",
        "fn f() { File::open(\"a\"); }",
        "fn f() { OpenOptions::new(); }",
        "fn f() { m!(File); }",
        "fn f(p: &Path) { p.exists(); }",
        "fn f(p: &Path) { p.is_file(); p.is_dir(); }",
        "fn f(p: &Path) { m!(p.exists()); }",
        "fn f(p: &Path) { p.canonicalize(); }",
        "fn f(p: Option<&Path>) { p.map(Path::exists); }",
        "fn f(p: &Path) { <Path>::metadata(p); }",
        "fn f(p: &Path) { std::path::Path::read_dir(p); }",
        "const X: &str = include_str!(\"/etc/passwd\");",
        "include!(\"../../store/src/lib.rs\");",
        "#[path = \"../../store/src/lib.rs\"] mod store;",
        "#[cfg_attr(unix, path = \"x.rs\")] mod store;",
        "#[cfg(test)] mod tests { use std::fs; }",
        "mod a { mod b { fn f() { std::net::TcpListener::bind(\"\"); } } }",
    ] {
        assert!(!reaches_outside(source).is_empty(), "missed: {source}");
    }
}

#[test]
fn the_scanner_leaves_pure_code_alone() {
    for source in [
        "use std::{fmt, collections::{BTreeMap, BTreeSet}};",
        "use std::path::{Path, PathBuf};",
        "use std::io::ErrorKind;",
        "fn f(p: &Path) { p.join(\"fs\").file_name(); }",
        "fn f() { let fs = 1; let env = fs; let process = env; }",
        "struct Row { metadata: String } fn f(r: Row) { r.metadata.len(); }",
        "mod net { pub fn f() {} } fn g() { net::f(); }",
        "fn f() { let text = \"std::fs::read\"; }",
        "/// Reads like std::fs\nfn f() {}",
        "const V: &str = env!(\"CARGO_PKG_VERSION\");",
        "fn f(path: &str) { let path = \"a\"; }",
    ] {
        assert_eq!(reaches_outside(source), [], "wrongly refused: {source}");
    }
}

#[test]
fn the_scanner_names_the_line() {
    let found = reaches_outside("use std::fmt;\nuse std::{\n    io,\n    fs,\n};\n");
    assert_eq!(
        found,
        [Violation {
            line: 4,
            what: "std::fs".to_owned()
        }]
    );
}

#[test]
fn a_shortcut_around_the_save_guard_is_seen() {
    for source in [
        "fn f(d: Document) { Cleared(d); }",
        "fn f(d: Document) { Cleared::new(d); }",
        "fn f(d: Document) { Cleared::<Document>::new(d); }",
        "fn f(d: Document) { save_guard::Cleared::new(d); }",
        "fn f(d: Document) { m!(Cleared::new(d)); }",
        "use save_guard::Cleared as Free;",
        "impl From<Document> for Cleared<Document> { }",
        "impl<T> Default for Cleared<T> { }",
    ] {
        assert!(!makes_cleared(source).is_empty(), "missed: {source}");
    }
    for source in [
        "use crate::save_guard::Cleared;",
        "struct Save { document: Cleared<Document>, base: u8 }",
        "fn f(d: Cleared<Document>) -> u8 { d.get().len() }",
        "fn f(d: &Cleared<Vec<Document>>) {}",
    ] {
        assert_eq!(makes_cleared(source), [], "wrongly refused: {source}");
    }
}

#[test]
fn a_door_in_the_save_guard_itself_is_seen() {
    let guarded = "pub struct Cleared<T>(T); \
        impl<T> Cleared<T> { fn new(v: T) -> Self { Self(v) } pub fn get(&self) -> &T { &self.0 } }";
    assert!(public_ways_to_make_cleared(guarded).is_empty());
    for (door, name) in [
        ("pub struct Cleared<T>(pub T);", "a public field"),
        (
            "#[derive(Debug, Default)] pub struct Cleared<T>(T);",
            "derive Default",
        ),
        (
            "impl<T> Cleared<T> { pub fn new(v: T) -> Self { Self(v) } }",
            "Cleared::new",
        ),
        (
            "impl<T> Cleared<T> { pub(crate) fn new(v: T) -> Cleared<T> { Self(v) } }",
            "Cleared::new",
        ),
        (
            "impl<T> From<T> for Cleared<T> { fn from(v: T) -> Self { Self(v) } }",
            "Cleared::from",
        ),
        (
            "pub fn skip(d: Document) -> Option<Cleared<Document>> { None }",
            "skip",
        ),
    ] {
        assert_eq!(public_ways_to_make_cleared(door), [name], "{door}");
    }
}
