#![expect(clippy::unwrap_used, reason = "a failed step of a test should stop it")]

mod common;

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use common::{Host, TIME_ON_A_SLOW_COMPUTER, order, run};
use pirap_application::ports::{
    LoadedPackage, LoadedPackages, PackageCall, PackageFiles, PackageRefusal, ScriptFault,
    ScriptOutcome, ScriptRunner, StopSwitch,
};
use pirap_domain::{MOST_PACKAGE_BYTES, PackageChecksum, PackageId, WrongPackage};
use pirap_script::QuickJs;

type Files<'a> = &'a [(&'a str, &'a str)];

fn id(text: &str) -> PackageId {
    text.parse().unwrap()
}

fn package(name: &str, files: Files<'_>, needs: Files<'_>) -> (PackageId, LoadedPackage) {
    let files = files.iter();
    let files = files.map(|(path, text)| ((*path).to_owned(), text.as_bytes().to_vec()));
    let needs = needs.iter();
    let loaded = LoadedPackage {
        files: PackageFiles(files.collect()),
        dependencies: needs
            .map(|(name, wanted)| ((*name).to_owned(), id(wanted)))
            .collect(),
    };
    (id(name), loaded)
}

fn host_with(packages: impl IntoIterator<Item = (PackageId, LoadedPackage)>) -> Host {
    let packages: BTreeMap<_, _> = packages.into_iter().collect();
    let mut host = Host::silent();
    host.packages = Box::new(move |call, _| {
        Ok(LoadedPackages {
            wanted: call.typed.parse()?,
            packages: packages.clone(),
        })
    });
    host
}

fn host_of(files: Files<'_>) -> Host {
    host_with([package("npm:a@1.0.0", files, &[])])
}

fn refusing(refusal: PackageRefusal) -> Host {
    let mut host = Host::silent();
    host.packages = Box::new(move |_, _| Err(refusal.clone()));
    host
}

fn fault(outcome: ScriptOutcome) -> Option<(ScriptFault, Option<u32>)> {
    outcome.error.map(|error| (error.fault, error.line))
}

fn printed(source: &str, host: &Host) -> Vec<String> {
    assert_eq!(run(&order(source), host).error, None);
    host.lines()
}

fn caught(host: &Host) -> String {
    let source = "try { pm.require('npm:a@1.0.0'); } catch (error) { console.log(error.message); }";
    printed(source, host).join("\n")
}

const IS_A_MODULE: (&str, &str) = ("package.json", r#"{"type": "module"}"#);

#[test]
fn a_commonjs_package_gives_what_it_exports() {
    let host = host_of(&[
        ("package.json", r#"{"main": "lib/main"}"#),
        (
            "lib/main.js",
            "const { twice } = require('./twice'); leaked = typeof this; exports.four = twice(2);\n\
             exports.data = require('../data.json').name; exports.at = [__filename, __dirname].join(' ');",
        ),
        (
            "lib/twice/index.js",
            "module.exports = { twice: (n) => n * 2 };",
        ),
        ("data.json", r#"{"name": "from json"}"#),
    ]);
    let source = "const a = pm.require('npm:a@1.0.0');\nconsole.log(a.four, a.data, a.at);";
    assert_eq!(
        printed(source, &host),
        ["4 from json npm:a@1.0.0/lib/main.js npm:a@1.0.0/lib"]
    );
}

#[test]
fn an_es_module_gives_its_exports_from_npm_and_from_jsr() {
    let files: Files<'_> = &[
        (
            "package.json",
            r#"{"type": "module", "exports": {".": {"types": "./x.d.ts", "import": "./mod.js"}}}"#,
        ),
        (
            "mod.js",
            "import { twice } from './twice.js';\nimport data from './data.json' with { type: 'json' };\n\
             export const four = twice(2);\nexport default data.name;",
        ),
        ("twice.js", "export const twice = (n) => n * 2;"),
        ("data.json", r#"{"name": "from json"}"#),
    ];
    for name in ["npm:a@1.0.0", "jsr:@scope/a@1.0.0"] {
        let host = host_with([package(name, files, &[])]);
        let source = format!("const a = pm.require('{name}');\nconsole.log(a.four, a.default);");
        assert_eq!(printed(&source, &host), ["4 from json"]);
    }
}

#[test]
fn both_kinds_of_package_use_each_other() {
    let host = host_with([
        package(
            "npm:a@1.0.0",
            &[
                IS_A_MODULE,
                (
                    "index.js",
                    "import old, { one, two, three, four } from 'old';\nimport * as all from '@s/new/part';\n\
                     export default [old.one, one, two, three, four, all.part].join(' ');",
                ),
            ],
            &[("old", "npm:old@1.0.0"), ("@s/new", "npm:@s/new@2.0.0")],
        ),
        package(
            "npm:old@1.0.0",
            &[
                (
                    "index.js",
                    "exports.one = exports.two = 1; Object.defineProperty(exports, 'three', { value: 3 });\n\
                 __exportStar(require('./more'), exports); function __exportStar(from, to) { Object.assign(to, from); }",
                ),
                (
                    "more.js",
                    "const four = 4; module.exports = { four, five: [1, { six: 6 }] };",
                ),
            ],
            &[],
        ),
        package(
            "npm:@s/new@2.0.0",
            &[
                (
                    "package.json",
                    r#"{"exports": {"./*": {"default": "./src/*.mjs"}}}"#,
                ),
                ("src/part.mjs", "export const part = 'part';"),
            ],
            &[],
        ),
        package(
            "npm:b@1.0.0",
            &[("index.js", "module.exports = require('@s/new/part').part;")],
            &[("@s/new", "npm:@s/new@2.0.0")],
        ),
    ]);
    let source = "console.log(pm.require('npm:a@1.0.0').default, pm.require('npm:b@1.0.0'));";
    assert_eq!(printed(source, &host), ["1 1 1 3 4 part part"]);
}

#[test]
fn modules_that_need_each_other_load() {
    let host = host_with([
        package(
            "npm:a@1.0.0",
            &[
                (
                    "index.js",
                    "exports.early = 1; exports.seen = require('./b').seen;",
                ),
                ("b.js", "exports.seen = require('./index').early;"),
            ],
            &[],
        ),
        package(
            "npm:m@1.0.0",
            &[
                IS_A_MODULE,
                (
                    "index.js",
                    "import { b } from './b.js'; export const a = () => 'a'; export const both = b();",
                ),
                (
                    "b.js",
                    "import { a } from './index.js'; export const b = () => `${typeof a} b`;",
                ),
            ],
            &[],
        ),
    ]);
    let source = "console.log(pm.require('npm:a@1.0.0').seen, pm.require('npm:m@1.0.0').both);";
    assert_eq!(printed(source, &host), ["1 function b"]);
}

#[test]
fn a_file_is_found_the_way_node_finds_it() {
    let about = r##"{"name": "a", "type": "module",
        "exports": {
            ".": {"node": "./node.js", "browser": {"require": "./start.cjs"}, "default": "./node.js"},
            "./part/*": "./parts/*.js", "./part/secret": null, "./gone": "./gone.js"},
        "imports": {"#own": "./own.cjs", "#other": "b"}}"##;
    let start = "const tried = (name) => { try { return require(name); } catch (error) { return error.code; } };\n\
                 exports.all = ['#own', '#other', 'a/part/one', 'a/part/secret', 'a/gone', 'a/own.cjs', './parts/one.js', './nothing']\n\
                   .map((name) => tried(name)).map((one) => one.one ?? one).join(' ');";
    let host = host_with([
        package(
            "npm:a@1.0.0",
            &[
                ("package.json", about),
                ("start.cjs", start),
                ("node.js", "throw new Error('for Node.js');"),
                ("own.cjs", "#!/usr/bin/env node\nmodule.exports = 'own';"),
                ("parts/one.js", "module.exports = 'old one';"),
                ("parts/package.json", r#"{"type": "commonjs"}"#),
                ("parts/secret.js", ""),
            ],
            &[("b", "npm:b@1.0.0")],
        ),
        package("npm:b@1.0.0", &[("index.js", "module.exports = 'b';")], &[]),
    ]);
    let missing = "MODULE_NOT_FOUND";
    let expected = format!("own b old one {missing} {missing} {missing} old one {missing}");
    let source = "console.log(pm.require('npm:a@1.0.0').all);";
    assert_eq!(printed(source, &host), [expected]);
}

#[test]
fn a_module_that_is_still_loading_cannot_be_required_by_a_package_it_needs() {
    let host = host_with([
        package(
            "npm:a@1.0.0",
            &[
                IS_A_MODULE,
                ("index.js", "import 'old'; export const a = 1;"),
            ],
            &[("old", "npm:old@1.0.0")],
        ),
        package(
            "npm:old@1.0.0",
            &[("index.js", "require('a');")],
            &[("a", "npm:a@1.0.0")],
        ),
    ]);
    let wanted = "npm:a@1.0.0/index.js is an ES module, and another ES module that is still loading requires it";
    assert_eq!(caught(&host), wanted);
}

#[test]
fn a_package_is_asked_for_once_in_a_script_and_the_host_is_told_the_line() {
    let told: Arc<Mutex<Vec<PackageCall>>> = Arc::default();
    let seen = told.clone();
    let mut host = host_of(&[("index.js", "console.log('runs'); module.exports = {};")]);
    let answer = host.packages;
    host.packages = Box::new(move |call, stop| {
        seen.lock().unwrap().push(call.clone());
        answer(call, stop)
    });
    let source =
        "\nconst a = pm.require('npm:a@1.0.0');\nconsole.log(a === pm.require('npm:a@1.0.0'));";
    assert_eq!(printed(source, &host), ["runs", "true"]);
    let expected = PackageCall {
        typed: "npm:a@1.0.0".to_owned(),
        line: Some(2),
    };
    assert_eq!(*told.lock().unwrap(), [expected]);
}

#[test]
fn every_refusal_stops_the_script_at_that_line_even_when_it_is_caught() {
    let a = || id("npm:a@1.0.0");
    let checksum = PackageChecksum::of;
    for refusal in [
        PackageRefusal::Declined(a()),
        PackageRefusal::OnlyTheUser(a()),
        PackageRefusal::ChecksumDiffers {
            package: a(),
            saved: checksum(b"one"),
            received: checksum(b"two"),
        },
        PackageRefusal::TooLarge {
            package: a(),
            size: Some(MOST_PACKAGE_BYTES + 1),
            present: 0,
            most: MOST_PACKAGE_BYTES,
        },
        PackageRefusal::Failed("broken".to_owned()),
    ] {
        let host = refusing(refusal.clone());
        let source = "console.log('before');\ntry { pm.require('npm:a@1.0.0'); } catch { }\nconsole.log('after');";
        let expected = ScriptFault::Package(Box::new(refusal));
        assert_eq!(fault(run(&order(source), &host)), Some((expected, Some(2))));
        assert_eq!(host.lines(), ["before"]);
    }
}

#[test]
fn a_name_without_an_exact_version_or_of_a_team_is_refused_with_the_reason() {
    let host = host_of(&[("index.js", "")]);
    let no_version = |typed: &str| WrongPackage::NoExactVersion {
        typed: typed.to_owned(),
        example: "npm:a@1.2.3".to_owned(),
    };
    for (typed, wrong) in [
        ("npm:a", no_version("npm:a")),
        ("npm:a@latest", no_version("npm:a@latest")),
        ("@team/name", WrongPackage::OfATeam("@team/name".to_owned())),
        ("lodash", WrongPackage::NotAPackage("lodash".to_owned())),
    ] {
        let outcome = run(&order(&format!("\npm.require('{typed}');")), &host);
        let expected = ScriptFault::Package(Box::new(PackageRefusal::Wrong(wrong)));
        assert_eq!(fault(outcome), Some((expected, Some(2))), "{typed}");
    }
}

#[test]
fn a_package_has_no_way_to_files_the_system_or_the_network() {
    for wanted in [
        "fs",
        "node:fs",
        "fs/promises",
        "http",
        "node:net",
        "child_process",
    ] {
        let expected =
            format!("npm:a@1.0.0 needs {wanted}, a part of Node.js that a script does not have");
        let old = format!("require('{wanted}');");
        assert_eq!(caught(&host_of(&[("index.js", &old)])), expected);
        let new = format!("import '{wanted}';");
        assert_eq!(
            caught(&host_of(&[IS_A_MODULE, ("index.js", &new)])),
            expected
        );
    }
    for (wanted, expected) in [
        (
            "../../etc/hosts",
            "npm:a@1.0.0 asked for ../../etc/hosts, which is outside its folder",
        ),
        (
            "/etc/hosts",
            "npm:a@1.0.0 needs /etc/hosts, which is not one of its dependencies",
        ),
        (
            "https://a.test/x.js",
            "npm:a@1.0.0 needs https://a.test/x.js, which is not one of its dependencies",
        ),
        (
            "b",
            "npm:a@1.0.0 needs b, which is not one of its dependencies",
        ),
    ] {
        let old = format!("require('{wanted}');");
        assert_eq!(caught(&host_of(&[("index.js", &old)])), expected);
        let new = format!("import '{wanted}';");
        assert_eq!(
            caught(&host_of(&[IS_A_MODULE, ("index.js", &new)])),
            expected
        );
    }
    let names = "const found = ['std', 'os', 'fetch', 'XMLHttpRequest', 'WebSocket', 'Deno', 'Bun', 'native', 'facts', 'Buffer']\n\
                 .filter((name) => name in globalThis || eval(`typeof ${name}`) !== 'undefined');\n\
                 console.log(found.length, typeof process, Object.keys(typeof process === 'object' ? process : {}).join());";
    let old = host_of(&[("index.js", names)]);
    assert_eq!(
        printed("pm.require('npm:a@1.0.0');", &old),
        ["0 object env"]
    );
    let new = host_of(&[IS_A_MODULE, ("index.js", names)]);
    assert_eq!(
        printed("pm.require('npm:a@1.0.0');", &new),
        ["0 undefined "]
    );
}

#[test]
fn import_as_a_function_stays_closed_to_a_script_and_to_its_packages() {
    let host = host_of(&[
        IS_A_MODULE,
        ("index.js", "export const load = (name) => import(name);"),
        ("other.js", "export default 1;"),
    ]);
    let source = "const { load } = pm.require('npm:a@1.0.0');\n\
                  for (const open of [() => load('./other.js'), () => import('npm:a@1.0.0/index.js'), () => import('pirap:package:0')]) {\n\
                    await open().then(() => console.log('open'), (error) => console.log(error.message));\n\
                  }";
    assert_eq!(
        printed(source, &host),
        ["import() is not there in a script"; 3]
    );
}

#[test]
fn a_package_that_cannot_be_read_is_named_without_its_code() {
    let broken = "const fine = 1;\nconst secret_words = = 2;";
    let expected = "npm:a@1.0.0/index.js cannot be read as JavaScript from line 2";
    assert_eq!(caught(&host_of(&[("index.js", broken)])), expected);
    assert_eq!(
        caught(&host_of(&[IS_A_MODULE, ("index.js", broken)])),
        expected
    );
    for (files, expected) in [
        (
            &[("readme.md", "")][..],
            "npm:a@1.0.0 has no JavaScript to start with",
        ),
        (
            &[("package.json", r#"{"main": "a.wasm"}"#), ("a.wasm", "")],
            "npm:a@1.0.0/a.wasm is not JavaScript",
        ),
        (
            &[IS_A_MODULE, ("index.js", "await new Promise(() => {});")],
            "npm:a@1.0.0/index.js waits for a promise while it loads, which a package cannot do",
        ),
    ] {
        assert_eq!(caught(&host_of(files)), expected);
    }
}

#[test]
fn an_error_of_a_package_has_the_line_of_the_script_and_can_be_caught() {
    for files in [
        &[("index.js", "\n\nthrow new TypeError('from inside');")][..],
        &[
            IS_A_MODULE,
            ("index.js", "\n\nthrow new TypeError('from inside');"),
        ],
    ] {
        let host = host_of(files);
        assert_eq!(caught(&host), "from inside");
        let outcome = run(&order("\npm.require('npm:a@1.0.0');"), &host_of(files));
        let expected = ScriptFault::Thrown("TypeError: from inside".to_owned());
        assert_eq!(fault(outcome), Some((expected, Some(2))));
    }
}

#[test]
fn a_package_runs_within_the_limits_of_the_script() {
    let endless = host_of(&[("index.js", "for (;;) {}")]);
    let mut limited = order("pm.require('npm:a@1.0.0');");
    limited.limits.running = Duration::from_millis(200);
    let outcome = run(&limited, &endless);
    let expected = ScriptFault::RanTooLong(limited.limits.running);
    assert_eq!(fault(outcome).map(|(fault, _)| fault), Some(expected));

    let large = "x".repeat(50_000_000);
    let mut limited = order("pm.require('npm:a@1.0.0');");
    limited.limits.memory = 40_000_000;
    let small = run(&limited, &host_of(&[("index.js", "")]));
    assert_eq!(small.error, None);
    let outcome = run(
        &limited,
        &host_of(&[("index.js", ""), ("notes.txt", &large)]),
    );
    let expected = ScriptFault::TooMuchMemory(limited.limits.memory);
    assert_eq!(fault(outcome).map(|(fault, _)| fault), Some(expected));
}

#[test]
fn the_time_of_the_download_does_not_count() {
    let mut host = host_of(&[("index.js", "module.exports = 'here';")]);
    let answer = host.packages;
    host.packages = Box::new(move |call, stop| {
        thread::sleep(Duration::from_millis(900));
        answer(call, stop)
    });
    let mut order = order("console.log(pm.require('npm:a@1.0.0'));");
    order.limits.running = Duration::from_millis(500);
    assert_eq!(run(&order, &host).error, None);
    assert_eq!(host.lines(), ["here"]);
}

#[test]
fn stop_ends_a_download() {
    let stop = StopSwitch::default();
    let (pressed, heard) = (stop.clone(), Arc::new(AtomicBool::new(false)));
    let has_heard = heard.clone();
    let mut host = host_of(&[("index.js", "")]);
    let answer = host.packages;
    host.packages = Box::new(move |call, asked| {
        pressed.stop();
        let began = Instant::now();
        while !asked.is_stopped() && began.elapsed() < TIME_ON_A_SLOW_COMPUTER {
            thread::yield_now();
        }
        has_heard.store(asked.is_stopped(), Ordering::SeqCst);
        answer(call, asked)
    });
    let order = order("pm.require('npm:a@1.0.0');\nconsole.log('after');");
    let outcome = QuickJs.run(&order, &host, &stop);
    assert_eq!(
        fault(outcome).map(|(fault, _)| fault),
        Some(ScriptFault::Stopped)
    );
    assert!(heard.load(Ordering::SeqCst), "the download went on");
    assert!(host.lines().is_empty());
}

#[test]
fn a_host_that_breaks_down_ends_the_script_with_the_reason() {
    let mut host = Host::silent();
    host.packages = Box::new(|_, _| panic!("made-up-panic"));
    let outcome = run(&order("\npm.require('npm:a@1.0.0');"), &host);
    let why = PackageRefusal::Failed("the download of the package broke down".to_owned());
    let expected = ScriptFault::Package(Box::new(why));
    assert_eq!(fault(outcome), Some((expected, Some(2))));
}

#[test]
fn a_path_of_more_than_four_kilobytes_is_refused() {
    let name = "x".repeat(1_500);
    let long_file = format!("{name}/{name}/{name}.js");
    let short_file = "x/x/x.js";
    let about = r##"{"name": "a", "exports": {".": "./index.js", "./*": "./*/*/*.js"},
        "imports": {"#*": "./*/*/*.js"}}"##;
    for (wanted, is_found) in [
        ("'a/x'", true),
        ("'#x'", true),
        ("'./' + './'.repeat(1_000) + 'x/x/x'", true),
        ("'a/' + 'x'.repeat(1_500)", false),
        ("'#' + 'x'.repeat(1_500)", false),
        ("'./' + './'.repeat(3_000) + 'x/x/x'", false),
    ] {
        let start = format!("module.exports = require({wanted});");
        let host = host_of(&[
            ("package.json", about),
            ("index.js", &start),
            (short_file, "module.exports = 'found';"),
            (&long_file, "module.exports = 'found';"),
        ]);
        let source =
            "try { console.log(pm.require('npm:a@1.0.0')); } catch { console.log('refused'); }";
        let expected = if is_found { "found" } else { "refused" };
        assert_eq!(printed(source, &host), [expected], "{wanted}");
    }
}
