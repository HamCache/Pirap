use std::path::Path;
use std::process::Command;

const ROOT_FOLDERS: [&str; 10] = [
    ".claude",
    ".github",
    ".hamcache",
    "docs",
    "e2e",
    "packages",
    "packaging",
    "pirap",
    "prototype",
    "tasks",
];
const ROOT_FILES: [&str; 13] = [
    ".gitignore",
    "AGENTS.md",
    "CHANGELOG.md",
    "CLAUDE.md",
    "Cargo.lock",
    "Cargo.toml",
    "LICENSE-APACHE",
    "LICENSE-MIT",
    "README.md",
    "README.th.md",
    "clippy.toml",
    "deny.toml",
    "rust-toolchain.toml",
];
const UI: &str = "packages/ui/src/";
const IN_UI: [&str; 9] = [
    "actions.rs",
    "desk",
    "dev",
    "lib.rs",
    "perf",
    "screens",
    "shared",
    "shell",
    "window.rs",
];
const PICTURES: [&str; 7] = ["gif", "icns", "ico", "jpeg", "jpg", "png", "webp"];
const LAYER_TABLE: &str = "packages/README.md";
const OLD_FOLDERS: [(&str, &str); 2] = [("crates/", "packages/"), ("scripts/", "tasks/")];
const OLD_NAMES_ARE_FINE_IN: [&str; 3] =
    ["CHANGELOG.md", ".hamcache/history/", "e2e/tests/folders.rs"];
const SCRIPTS_ARE_FINE_IN: [&str; 4] = ["tasks/", "prototype/", ".hamcache/", ".claude/"];
const UNTIL_MAIN_HAS_TASKS: (&str, &str) = (
    ".github/workflows/pr.yml",
    "origin/main:scripts/branch-check.sh",
);

struct File {
    path: String,
    text: String,
}

fn file(path: &str, text: &str) -> File {
    File {
        path: path.to_owned(),
        text: text.to_owned(),
    }
}

fn repository() -> Vec<File> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("e2e is in the repository");
    let listed = Command::new("git")
        .args([
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ])
        .current_dir(root)
        .output()
        .expect("git lists the files");
    assert!(listed.status.success(), "git lists the files");
    String::from_utf8(listed.stdout)
        .expect("the names of the repository are UTF-8")
        .split_terminator('\0')
        .filter_map(|path| {
            let bytes = std::fs::read(root.join(path)).ok()?;
            Some(file(path, &String::from_utf8(bytes).unwrap_or_default()))
        })
        .collect()
}

fn misplaced(files: &[File]) -> Vec<String> {
    let mut wrong: Vec<String> = files
        .iter()
        .flat_map(|file| {
            [
                foreign_script(&file.path).or_else(|| unknown_place(&file.path)),
                loose_module(&file.path),
                foreign_asset(&file.path),
            ]
            .into_iter()
            .flatten()
            .chain(old_names(file))
        })
        .collect();
    wrong.extend(incomplete_packages(files));
    wrong
}

fn foreign_script(path: &str) -> Option<String> {
    let name = path.rsplit('/').next()?;
    let is_fine = is_of_a_test(path)
        || SCRIPTS_ARE_FINE_IN
            .iter()
            .any(|folder| path.starts_with(folder));
    (matches!(kind(name).as_str(), "sh" | "py") && !is_fine)
        .then(|| format!("{path}: move it to tasks/{name}"))
}

fn kind(name: &str) -> String {
    name.rsplit_once('.')
        .map_or_else(String::new, |(_, kind)| kind.to_ascii_lowercase())
}

fn is_of_a_test(path: &str) -> bool {
    path.starts_with("e2e/tests/") || (path.starts_with("packages/") && path.contains("/tests/"))
}

fn unknown_place(path: &str) -> Option<String> {
    let Some((folder, _)) = path.split_once('/') else {
        return (!ROOT_FILES.contains(&path)).then(|| {
            format!("{path}: it does not belong at the root, use one of {ROOT_FOLDERS:?}")
        });
    };
    if !ROOT_FOLDERS.contains(&folder) {
        return Some(format!(
            "{path}: {folder}/ is not a folder of the root, use one of {ROOT_FOLDERS:?}"
        ));
    }
    let place = path.strip_prefix(UI)?.split('/').next()?;
    (!IN_UI.contains(&place))
        .then(|| format!("{path}: {place} is not a part of {UI}, use one of {IN_UI:?}"))
}

fn loose_module(path: &str) -> Option<String> {
    [
        ("packages/components/src/", "lib.rs"),
        ("packages/ui/src/screens/", "mod.rs"),
    ]
    .into_iter()
    .find_map(|(folder, root)| {
        let name = path.strip_prefix(folder)?;
        let module = name.strip_suffix(".rs")?;
        (!module.contains('/') && name != root)
            .then(|| format!("{path}: move it to {folder}{module}/mod.rs"))
    })
}

fn foreign_asset(path: &str) -> Option<String> {
    let is_of_the_app = path.starts_with("packages/") || path.starts_with("e2e/");
    if !is_of_the_app || is_of_a_test(path) {
        return None;
    }
    let (folder, name) = path.rsplit_once('/')?;
    let kind = kind(name);
    let home = if kind == "svg" {
        "packages/icons/assets/icons"
    } else if PICTURES.contains(&kind.as_str()) {
        "packages/icons/assets"
    } else if kind == "json" && (folder.ends_with("languages") || is_a_language(name)) {
        "packages/text/languages"
    } else {
        return None;
    };
    (folder != home).then(|| format!("{path}: move it to {home}/{name}"))
}

fn is_a_language(name: &str) -> bool {
    let code = name.split('.').next().unwrap_or_default();
    let mut parts = code.split('-');
    let is_short =
        |part: &str| part.len() == 2 && part.bytes().all(|letter| letter.is_ascii_alphabetic());
    parts.next().is_some_and(is_short)
        && parts.next().is_none_or(is_short)
        && parts.next().is_none()
}

fn old_names(file: &File) -> Vec<String> {
    let path = file.path.as_str();
    if OLD_NAMES_ARE_FINE_IN
        .iter()
        .any(|fine| path == *fine || (fine.ends_with('/') && path.starts_with(fine)))
    {
        return Vec::new();
    }
    if is_of_a_test(path) && kind(path) != "rs" {
        return Vec::new();
    }
    let mut wrong = Vec::new();
    for (index, line) in file.text.lines().enumerate() {
        let mut line = line.to_owned();
        if path == UNTIL_MAIN_HAS_TASKS.0 {
            line = line.replace(UNTIL_MAIN_HAS_TASKS.1, "");
        }
        for (old, new) in OLD_FOLDERS {
            if names_the_folder(&line, old) {
                wrong.push(format!("{path}:{}: {old} is now {new}", index + 1));
            }
        }
    }
    wrong
}

fn names_the_folder(line: &str, folder: &str) -> bool {
    line.match_indices(folder).any(|(at, _)| {
        let before = &line[..at];
        before.ends_with("./")
            || !before.ends_with(|last: char| last.is_alphanumeric() || "_-/".contains(last))
    })
}

fn incomplete_packages(files: &[File]) -> Vec<String> {
    let has = |path: &str| files.iter().any(|file| file.path == path);
    let table = files
        .iter()
        .find(|file| file.path == LAYER_TABLE)
        .map_or("", |file| file.text.as_str());
    files
        .iter()
        .filter(|file| !is_of_a_test(&file.path))
        .filter_map(|file| {
            let name = file
                .path
                .strip_prefix("packages/")?
                .strip_suffix("/Cargo.toml")?;
            let mut wrong = Vec::new();
            if name.contains('/') {
                wrong.push(format!(
                    "{}: packages/ is flat, move it to packages/<name>/",
                    file.path
                ));
                return Some(wrong);
            }
            let readme = format!("packages/{name}/README.md");
            if !has(&readme) {
                wrong.push(format!("packages/{name}: write {readme}"));
            }
            if !table
                .lines()
                .any(|line| line.starts_with(&format!("| `{name}` ")))
            {
                wrong.push(format!(
                    "packages/{name}: add its row to the table in {LAYER_TABLE}"
                ));
            }
            Some(wrong)
        })
        .flatten()
        .collect()
}

#[test]
fn every_file_is_in_its_place() {
    let files = repository();
    assert!(files.len() > 100, "git listed {} files", files.len());
    let wrong = misplaced(&files);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_file_in_the_wrong_place_is_named_with_the_right_one() {
    let table = file(LAYER_TABLE, "| `net` | Requests | `domain` |");
    for (wrong, right) in [
        (file("adapters/net/src/lib.rs", ""), "use one of"),
        (
            file("packages/components/src/slider.rs", ""),
            "packages/components/src/slider/mod.rs",
        ),
        (
            file("packages/ui/src/screens/cookies.rs", ""),
            "packages/ui/src/screens/cookies/mod.rs",
        ),
        (
            file("packages/ui/assets/cookie.svg", ""),
            "packages/icons/assets/icons/cookie.svg",
        ),
        (
            file("packages/icons/cookie.svg", ""),
            "packages/icons/assets/icons/cookie.svg",
        ),
        (
            file("packages/ui/src/screens/git/fr.json", ""),
            "packages/text/languages/fr.json",
        ),
        (
            file("packages/ui/languages/pt-br.json", ""),
            "packages/text/languages/pt-br.json",
        ),
        (
            file("packages/adapters/net/Cargo.toml", ""),
            "packages/<name>/",
        ),
        (file("new-script.sh", ""), "tasks/new-script.sh"),
        (file("notes.md", ""), "use one of"),
        (file("packages/ui/release.sh", ""), "tasks/release.sh"),
        (file("e2e/run.sh", ""), "tasks/run.sh"),
        (file("packages/net/gen.py", ""), "tasks/gen.py"),
        (file("new.py", ""), "tasks/new.py"),
        (file("docs/deploy.sh", ""), "tasks/deploy.sh"),
        (
            file("packages/icons/assets/send.svg", ""),
            "packages/icons/assets/icons/send.svg",
        ),
        (
            file("packages/ui/logo.PNG", ""),
            "packages/icons/assets/logo.PNG",
        ),
        (file("e2e/logo.png", ""), "packages/icons/assets/logo.png"),
        (
            file("packages/ui/src/screens/git/pt-br.json", ""),
            "packages/text/languages/pt-br.json",
        ),
        (file("packages/ui/src/newthing/mod.rs", ""), "use one of"),
        (file("packages/ui/src/newthing.rs", ""), "use one of"),
        (
            file("packages/ui/assets/logo.png", ""),
            "packages/icons/assets/logo.png",
        ),
        (file("docs/a.md", "one\nsee ./crates/ui"), "packages/"),
        (file("docs/a.md", "run `scripts/check.sh`"), "tasks/"),
        (file("tasks/a.sh", "bash scripts/check.sh"), "tasks/"),
        (
            file("CLAUDE.md", "https://crates.io/crates/serde and crates/ui"),
            "packages/",
        ),
        (
            file(
                ".github/workflows/pr.yml",
                "git show origin/main:scripts/check.sh",
            ),
            "tasks/",
        ),
    ] {
        let path = wrong.path.clone();
        let found = misplaced(&[wrong]);
        let [found] = found.as_slice() else {
            panic!("{path}: {found:?}");
        };
        assert!(found.starts_with(&path), "{found}");
        assert!(found.contains(right), "{found}");
    }
    assert_eq!(
        misplaced(&[file("packages/net/Cargo.toml", ""), table]),
        ["packages/net: write packages/net/README.md"]
    );
    assert_eq!(
        misplaced(&[
            file("packages/net/Cargo.toml", ""),
            file("packages/net/README.md", "| `net` | Requests | `domain` |"),
        ]),
        ["packages/net: add its row to the table in packages/README.md"]
    );
}

#[test]
fn a_file_in_its_place_is_left_alone() {
    let files = [
        file("Cargo.toml", ""),
        file("CHANGELOG.md", "crates/ui moved"),
        file(".hamcache/history/work/plan.html", "scripts/check.sh"),
        file("docs/public/logo.svg", ""),
        file("docs/guide/scripts.md", "[vault](./scripts#vault)"),
        file(
            "docs/guide/export.md",
            "Save it in `transcripts/` or my-scripts/.",
        ),
        file("pirap/environments/dev.yaml", ""),
        file("packages/net/tests/files/photo.png", ""),
        file("packages/net/tests/files/logo.svg", ""),
        file("packages/script/tests/files/ok.json", ""),
        file("packages/codec/tests/files/Cargo.toml", ""),
        file(
            "packages/codec/tests/files/compose.yaml",
            "- ./scripts/init.sql:/init.sql",
        ),
        file(
            "packages/domain/src/document.rs",
            "requests/{id}/scripts/before_request",
        ),
        file(
            "packages/net/src/lib.rs",
            "https://crates.io/api/v1/crates/serde",
        ),
        file("packages/codec/tests/files/run.sh", ""),
        file("tasks/licences_test.py", ""),
        file("prototype/glass-lab/bundle.sh", ""),
        file("packages/icons/assets/pirap.png", ""),
        file("packages/ui/src/window.rs", ""),
        file("packages/ui/src/shared/graph.rs", ""),
        file("packages/README.md", "| `text` | Words | `domain` |"),
        file("packages/components/src/lib.rs", ""),
        file("packages/components/src/button/mod.rs", ""),
        file("packages/components/src/utilities/focus.rs", ""),
        file("packages/icons/assets/icons/send.svg", ""),
        file("packages/text/Cargo.toml", ""),
        file("packages/text/README.md", ""),
        file("packages/text/languages/th.json", ""),
        file("packages/ui/src/screens/mod.rs", ""),
        file("packages/ui/src/screens/git/files.rs", ""),
        file("tasks/licences.py", "https://crates.io/crates/serde"),
        file(
            ".github/workflows/pr.yml",
            "git show origin/main:scripts/branch-check.sh",
        ),
    ];
    assert_eq!(misplaced(&files), [""; 0]);
}
