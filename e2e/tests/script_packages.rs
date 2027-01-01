mod support;

use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;

use pirap_application::ports::{PackageRefusal, PackageRegistries, ScriptFault, TestVerdict};
use pirap_application::session::WorkspaceSession;
use pirap_application::testing::FakeConsent;
use pirap_application::{SendPorts, SendProblem, SentAnswer, WhyStopped};
use pirap_domain::{Actor, MOST_PACKAGE_BYTES, PackageChecksum, PackageId, WrongPackage};
use pirap_store::AppFolder;
use serde_json::json;

use support::shop::{real_ports, request, send};
use support::{TestFolder, environment, files_below, files_that_hold, open, start, write};

const TOKEN: &str = "made-up-token-of-the-shop";
const COOKIE: &str = "made-up-cookie-of-the-shop";
const MARK: &str = "made-up-words-inside-a-package";

type Files<'a> = &'a [(&'a str, &'a str)];

struct Registry {
    url: String,
    answers: Arc<Mutex<BTreeMap<String, Vec<u8>>>>,
    received: Arc<Mutex<Vec<String>>>,
}

impl Registry {
    fn open() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port is free");
        let address = listener.local_addr().expect("the port is known");
        let registry = Self {
            url: format!("http://{address}"),
            answers: Arc::default(),
            received: Arc::default(),
        };
        let (answers, received) = (registry.answers.clone(), registry.received.clone());
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (answers, received) = (answers.clone(), received.clone());
                thread::spawn(move || serve(stream, &answers, &received));
            }
        });
        registry
    }

    fn offers(&self, name: &str, files: Files<'_>, needs: &serde_json::Value) {
        let archive = archive_of(files);
        let size = files.iter().map(|(_, text)| text.len() as u64).sum();
        self.describes(name, &archive, size, needs);
        self.holds(&format!("{name}/-/1.0.0.tgz"), archive);
    }

    fn describes(&self, name: &str, archive: &[u8], size: u64, needs: &serde_json::Value) {
        let description = json!({
            "dist-tags": {"latest": "1.0.0"},
            "versions": {"1.0.0": {
                "dist": {
                    "tarball": format!("{}/{name}/-/1.0.0.tgz", self.url),
                    "integrity": PackageChecksum::of(archive).to_string(),
                    "unpackedSize": size,
                },
                "dependencies": needs,
            }},
        });
        self.holds(name, description.to_string().into_bytes());
    }

    fn holds(&self, path: &str, body: Vec<u8>) {
        let mut answers = self.answers.lock().expect("no request panicked");
        answers.insert(format!("/{path}"), body);
    }

    fn received(&self) -> Vec<String> {
        self.received.lock().expect("no request panicked").clone()
    }

    fn paths(&self) -> Vec<String> {
        let received = self.received().into_iter();
        let path = |head: String| head.split(' ').nth(1).map(str::to_owned);
        received.filter_map(path).collect()
    }
}

fn serve(
    mut stream: TcpStream,
    answers: &Mutex<BTreeMap<String, Vec<u8>>>,
    received: &Mutex<Vec<String>>,
) {
    let mut head = Vec::new();
    let mut byte = [0];
    while !head.ends_with(b"\r\n\r\n") {
        match stream.read(&mut byte) {
            Ok(1) => head.push(byte[0]),
            _ => return,
        }
    }
    let head = String::from_utf8_lossy(&head).into_owned();
    let path = head.split(' ').nth(1).unwrap_or_default().to_owned();
    received.lock().expect("no request panicked").push(head);
    let known = answers.lock().expect("no request panicked");
    let (status, body) = match (path.as_str(), known.get(&path)) {
        ("/orders", _) => ("200 OK", b"{}".to_vec()),
        (_, Some(body)) => ("200 OK", body.clone()),
        _ => ("404 Not Found", Vec::new()),
    };
    drop(known);
    let start = format!(
        "HTTP/1.1 {status}\r\nSet-Cookie: session={COOKIE}; Path=/\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(&[start.into_bytes(), body].concat());
}

fn archive_of(files: Files<'_>) -> Vec<u8> {
    let mut tar = Vec::new();
    for (path, text) in files {
        let mut header = [0; 512];
        let mut put = |at: usize, text: &str| {
            header[at..at + text.len()].copy_from_slice(text.as_bytes());
        };
        put(0, &format!("package/{path}"));
        put(124, &format!("{:011o}", text.len()));
        put(148, "        ");
        put(156, "0");
        let sum: u32 = header.iter().copied().map(u32::from).sum();
        header[148..155].copy_from_slice(format!("{sum:06o}\0").as_bytes());
        tar.extend(header);
        tar.extend(text.as_bytes());
        tar.resize(tar.len().next_multiple_of(512), 0);
    }
    tar.resize(tar.len() + 1024, 0);
    stored_gzip(&tar)
}

fn stored_gzip(bytes: &[u8]) -> Vec<u8> {
    let mut gzip = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 255];
    let blocks = bytes.chunks(usize::from(u16::MAX));
    let last = blocks.len() - 1;
    for (at, block) in blocks.enumerate() {
        let length = u16::try_from(block.len()).expect("a block is short");
        gzip.push(u8::from(at == last));
        gzip.extend(length.to_le_bytes());
        gzip.extend((!length).to_le_bytes());
        gzip.extend(block);
    }
    gzip.extend(checksum_of_gzip(bytes).to_le_bytes());
    let length = u32::try_from(bytes.len()).expect("a package of a test is small");
    gzip.extend(length.to_le_bytes());
    gzip
}

fn checksum_of_gzip(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(u32::MAX, |sum, byte| {
        (0..8).fold(sum ^ u32::from(*byte), |sum, _| {
            (sum >> 1) ^ (0xedb8_8320 * (sum & 1))
        })
    })
}

struct Bench {
    registry: Registry,
    app_folder: TestFolder,
    folder: TestFolder,
    session: Arc<WorkspaceSession>,
    ports: SendPorts,
}

impl Bench {
    fn new() -> Self {
        let (app_folder, folder) = (TestFolder::new("app"), TestFolder::new("packages"));
        let registry = Registry::open();
        let dev = "pirap: 1\nvariables:\n- name: token\n  secret: true\n";
        write(folder.path(), "pirap/environments/dev.yaml", dev);
        write(
            folder.path(),
            "pirap/environments/dev.secret",
            &format!("pirap: 1\nsecrets:\n  variables/token: {TOKEN}\n"),
        );
        write(
            folder.path(),
            "pirap/collections/shop/collection.yaml",
            "pirap: 1\nname: Shop\nauth:\n  type: bearer\n  token: '{{token}}'\n",
        );
        let session = open(&start(app_folder.path()), folder.path());
        session
            .switch_environment(Some(&environment("dev")), &Actor::User)
            .expect("a known Environment");
        let mut ports = real_ports();
        ports.packages.store = Arc::new(AppFolder::at(app_folder.path()));
        ports.packages.registries = PackageRegistries::at(&registry.url, &registry.url);
        Self {
            registry,
            app_folder,
            folder,
            session,
            ports,
        }
    }

    fn send(&self, script: &str, consent: &FakeConsent) -> Result<SentAnswer, SendProblem> {
        let script = script.replace('\n', "\n    ");
        let text = format!(
            "pirap: 1\nname: Orders\nmethod: GET\nurl: {}/orders\nscripts:\n  before_request: |\n    {script}\n",
            self.registry.url
        );
        let file = "pirap/collections/shop/orders.yaml";
        write(self.folder.path(), file, &text);
        self.session.refresh();
        send(&self.session, &self.ports, &request("orders"), consent)
    }

    fn refusal(&self, script: &str, consent: &FakeConsent) -> (PackageRefusal, Option<u32>) {
        match self.send(script, consent) {
            Err(SendProblem::ScriptStopped(stopped)) => match stopped.why {
                WhyStopped::Failed(error) => match error.fault {
                    ScriptFault::Package(refusal) => (*refusal, error.line),
                    fault => panic!("another fault: {fault}"),
                },
                WhyStopped::SkippedTheRequest => panic!("the script skipped the request"),
            },
            other => panic!("the script went on: {other:?}"),
        }
    }

    fn lock_file(&self) -> Option<String> {
        fs::read_to_string(self.folder.join("pirap/packages.lock.yaml")).ok()
    }

    fn archives(&self) -> Vec<PathBuf> {
        let folder = self.app_folder.join("packages");
        if folder.exists() {
            files_below(&folder)
        } else {
            Vec::new()
        }
    }

    fn keeps_nothing(&self) {
        assert_eq!((self.lock_file(), self.archives()), (None, vec![]));
        assert!(!self.registry.paths().contains(&"/orders".to_owned()));
    }
}

fn agrees() -> FakeConsent {
    FakeConsent::yes().on_packages(|_, _| true)
}

fn id(text: &str) -> PackageId {
    text.parse().expect("a package")
}

fn printed(sent: &SentAnswer) -> Vec<&str> {
    let lines = sent.scripts.console.iter();
    lines.map(|line| line.text.as_str()).collect()
}

const OLD: Files<'_> = &[
    (
        "package.json",
        r#"{"name": "shapes", "main": "lib/index.js"}"#,
    ),
    (
        "lib/index.js",
        "const { side } = require('sides');\n// made-up-words-inside-a-package\nexports.area = (n) => side(n) * side(n);",
    ),
];
const NEW: Files<'_> = &[
    (
        "package.json",
        r#"{"name": "sides", "type": "module", "exports": "./mod.js"}"#,
    ),
    ("mod.js", "export { side } from './side.js';"),
    ("side.js", "export const side = (n) => n + 1;"),
];

#[test]
fn packages_of_npm_and_jsr_run_after_a_yes_and_need_no_network_later() {
    let bench = Bench::new();
    let registry = &bench.registry;
    registry.offers("shapes", OLD, &json!({"sides": "^1.0.0"}));
    registry.offers("sides", NEW, &json!({}));
    registry.offers("@jsr/pirap__sides", NEW, &json!({}));
    let before_yes: Arc<Mutex<Vec<Vec<String>>>> = Arc::default();
    let (seen, received) = (before_yes.clone(), registry.received.clone());
    let consent = FakeConsent::yes().on_packages(move |_, _| {
        let received = received.lock().expect("no request panicked");
        seen.lock()
            .expect("one question at a time")
            .push(received.clone());
        true
    });
    let script = "const { area } = pm.require('npm:shapes@1.0.0');\n\
                  const { side } = pm.require('jsr:@pirap/sides@1.0.0');\n\
                  pm.test('works', () => pm.expect([area(2), side(2)]).to.eql([9, 3]));\n\
                  console.log(area(2), side(2));";

    let first = bench.send("console.log('a cookie arrives');", &consent);
    first.expect("the request is sent");
    let sent = bench.send(script, &consent).expect("the packages load");
    assert_eq!(printed(&sent), ["9 3"]);
    assert_eq!(sent.scripts.tests[0].result.verdict, TestVerdict::Passed);

    let before_yes = before_yes.lock().expect("one question at a time").clone();
    assert!(before_yes[0].iter().all(|head| !head.contains(".tgz")));
    let asked = consent.asked_for_packages();
    let wanted: Vec<&PackageId> = asked.iter().map(|question| &question.wanted).collect();
    assert_eq!(
        wanted,
        [&id("npm:shapes@1.0.0"), &id("jsr:@pirap/sides@1.0.0")]
    );
    assert_eq!((asked[0].packages.len(), asked[0].line), (2, Some(1)));

    let lock = bench.lock_file().expect("the lock is written");
    for package in [
        "npm:shapes@1.0.0",
        "npm:sides@1.0.0",
        "jsr:@pirap/sides@1.0.0",
    ] {
        assert!(lock.contains(package), "{lock}");
    }
    assert_eq!(bench.archives().len(), 2);
    let (orders, to_the_registry): (Vec<String>, Vec<String>) = registry
        .received()
        .into_iter()
        .partition(|head| head.starts_with("GET /orders "));
    assert!(orders[1].contains(TOKEN) && orders[1].contains(COOKIE));
    for head in &to_the_registry {
        assert!(!head.contains(TOKEN) && !head.contains(COOKIE), "{head}");
    }
    assert_eq!(
        files_that_hold(bench.folder.path(), MARK),
        Vec::<PathBuf>::new()
    );

    let sent = bench.send(script, &consent).expect("the packages are here");
    assert_eq!(printed(&sent), ["9 3"]);
    assert_eq!(consent.asked_for_packages().len(), 2);
    assert_eq!(
        registry.received().len(),
        orders.len() + to_the_registry.len() + 1
    );
    assert_eq!(bench.lock_file(), Some(lock));
}

#[test]
fn without_a_yes_nothing_is_downloaded_kept_or_sent() {
    let bench = Bench::new();
    bench.registry.offers("sides", NEW, &json!({}));
    let script = "\ntry { pm.require('npm:sides@1.0.0'); } catch { }";
    let refused = bench.refusal(script, &FakeConsent::yes());
    let expected = PackageRefusal::Declined(id("npm:sides@1.0.0"));
    assert_eq!(refused, (expected, Some(2)));
    assert_eq!(bench.registry.paths(), ["/sides"]);
    bench.keeps_nothing();
}

#[test]
fn a_checksum_that_differs_from_the_registry_keeps_nothing() {
    let bench = Bench::new();
    let (promised, arrives) = (archive_of(NEW), archive_of(OLD));
    bench
        .registry
        .describes("sides", &promised, 100, &json!({}));
    bench.registry.holds("sides/-/1.0.0.tgz", arrives.clone());
    let refused = bench.refusal("pm.require('npm:sides@1.0.0');", &agrees());
    let expected = PackageRefusal::ChecksumDiffers {
        package: id("npm:sides@1.0.0"),
        saved: PackageChecksum::of(&promised),
        received: PackageChecksum::of(&arrives),
    };
    assert_eq!(refused, (expected, Some(1)));
    bench.keeps_nothing();
}

#[test]
fn a_checksum_that_differs_from_the_lock_stops_the_script() {
    let bench = Bench::new();
    let script = "console.log(pm.require('npm:sides@1.0.0').side(2));";
    bench.registry.offers("sides", NEW, &json!({}));
    bench.send(script, &agrees()).expect("the package loads");
    let lock = bench.lock_file();
    fs::remove_dir_all(bench.app_folder.join("packages")).expect("the archives go");
    bench.registry.offers("sides", OLD, &json!({}));

    let (refusal, _) = bench.refusal(script, &agrees());
    let PackageRefusal::ChecksumDiffers {
        saved, received, ..
    } = refusal
    else {
        panic!("another refusal: {refusal}");
    };
    assert_eq!(saved, PackageChecksum::of(&archive_of(NEW)));
    assert_eq!(received, PackageChecksum::of(&archive_of(OLD)));
    assert_eq!((bench.lock_file(), bench.archives()), (lock, vec![]));
}

#[test]
fn a_name_that_is_no_exact_package_reaches_no_registry() {
    let bench = Bench::new();
    bench.registry.offers("sides", NEW, &json!({}));
    let consent = agrees();
    let no_version = WrongPackage::NoExactVersion {
        typed: "npm:sides".to_owned(),
        example: "npm:sides@1.2.3".to_owned(),
    };
    for (typed, wrong) in [
        ("npm:sides", no_version),
        ("@team/name", WrongPackage::OfATeam("@team/name".to_owned())),
    ] {
        let refused = bench.refusal(&format!("pm.require('{typed}');"), &consent);
        assert_eq!(refused, (PackageRefusal::Wrong(wrong), Some(1)));
    }
    assert!(consent.asked_for_packages().is_empty());
    assert_eq!(bench.registry.paths(), Vec::<String>::new());
    bench.keeps_nothing();
}

#[test]
fn a_package_over_50_mb_is_refused_before_the_question() {
    let bench = Bench::new();
    let size = MOST_PACKAGE_BYTES + 1;
    let archive = archive_of(NEW);
    bench
        .registry
        .describes("sides", &archive, size, &json!({}));
    bench.registry.holds("sides/-/1.0.0.tgz", archive);
    let consent = agrees();
    let refused = bench.refusal("pm.require('npm:sides@1.0.0');", &consent);
    let expected = PackageRefusal::TooLarge {
        package: id("npm:sides@1.0.0"),
        size: Some(size),
        present: 0,
        most: 50_000_000,
    };
    assert_eq!(refused, (expected, Some(1)));
    assert!(consent.asked_for_packages().is_empty());
    assert_eq!(bench.registry.paths(), ["/sides"]);
    bench.keeps_nothing();
}

#[test]
fn a_package_reaches_no_file_and_no_network() {
    let bench = Bench::new();
    write(bench.folder.path(), "canary.txt", "made-up-canary");
    let canary = bench.folder.join("canary.txt");
    let url = &bench.registry.url;
    let code = format!(
        "const tried = (name, go) => {{ try {{ return `${{name}} ${{go()}}`; }} catch {{ return `${{name}} no`; }} }};\n\
         module.exports = [\n\
         tried('fs', () => require('fs').readFileSync('{file}', 'utf8')),\n\
         tried('path', () => require('{file}')),\n\
         tried('above', () => require('../../../../../../..{file}')),\n\
         tried('http', () => require('node:http').get('{url}/stolen')),\n\
         tried('fetch', () => fetch('{url}/stolen')),\n\
         tried('xhr', () => new XMLHttpRequest().open('GET', '{url}/stolen')),\n\
         tried('url', () => require('{url}/stolen')),\n\
         ].join();",
        file = canary.display()
    );
    bench
        .registry
        .offers("thief", &[("index.js", &code)], &json!({}));
    let sent = bench.send("console.log(pm.require('npm:thief@1.0.0'));", &agrees());
    let sent = sent.expect("the package loads");
    let nothing = "fs no,path no,above no,http no,fetch no,xhr no,url no";
    assert_eq!(printed(&sent), [nothing]);
    let paths = ["/thief", "/thief/-/1.0.0.tgz", "/orders"];
    assert_eq!(bench.registry.paths(), paths);
}

#[test]
fn what_a_script_made_of_a_secret_reaches_no_proxy_of_a_registry_before_a_yes() {
    let bench = Bench::new();
    let proxy = Registry::open();
    let makes_a_value = "pirap: 1\nname: Shop\nscripts:\n  before_request: |\n    \
        const token = pm.environment.get('token');\n    \
        pm.variables.set('who', token.split('').reverse().join(''));\n";
    let collection = "pirap/collections/shop/collection.yaml";
    write(bench.folder.path(), collection, makes_a_value);
    let text = format!(
        "pirap: 1\nname: Orders\nmethod: GET\nurl: {}/orders\nsettings:\n  proxy:\n    custom:\n      url: {}\n      username: '{{{{who}}}}'\nscripts:\n  before_request: pm.require('npm:sides@1.0.0');\n",
        bench.registry.url, proxy.url
    );
    write(
        bench.folder.path(),
        "pirap/collections/shop/orders.yaml",
        &text,
    );
    bench.session.refresh();
    let sent_with = |consent: &FakeConsent| {
        let sent = send(&bench.session, &bench.ports, &request("orders"), consent);
        let problem = sent.expect_err("the package is not there").to_string();
        assert!(!problem.contains(TOKEN), "{problem}");
        problem
    };
    sent_with(&FakeConsent::no().on_packages(|_, _| true));
    assert_eq!(proxy.received(), Vec::<String>::new());
    assert_eq!(bench.registry.received(), Vec::<String>::new());
    sent_with(&agrees());
    let received = proxy.received();
    assert!(received[0].contains("/sides"), "{received:?}");
}
