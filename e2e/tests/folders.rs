use std::path::Path;
use std::process::Command;

const ROOT_FOLDERS: [&str; 9] = [
    ".claude",
    ".github",
    ".hamcache",
    "docs",
    "e2e",
    "packages",
    "packaging",
    "prototype",
    "tasks",
];
const LAYER_TABLE: &str = "packages/README.md";
const OLD_FOLDERS: [(&str, &str); 2] = [("crates/", "packages/"), ("scripts/", "tasks/")];
const OLD_NAMES_ARE_FINE_IN: [&str; 3] =
    ["CHANGELOG.md", ".hamcache/history/", "e2e/tests/folders.rs"];
const NOT_AN_OLD_FOLDER: [&str; 2] = ["crates.io/crates/", "typed/field/scripts/"];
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
        .filter(|path| root.join(path).is_file())
        .map(|path| {
            let bytes = std::fs::read(root.join(path)).expect("a listed file is readable");
            file(path, &String::from_utf8(bytes).unwrap_or_default())
        })
        .collect()
}

fn misplaced(files: &[File]) -> Vec<String> {
    let mut wrong: Vec<String> = files
        .iter()
        .flat_map(|file| {
            [
                unknown_folder(&file.path),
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

fn unknown_folder(path: &str) -> Option<String> {
    let (folder, _) = path.split_once('/')?;
    (!ROOT_FOLDERS.contains(&folder)).then(|| {
        format!("{path}: {folder}/ is not a folder of the root, use one of {ROOT_FOLDERS:?}")
    })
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
    let inside = path.strip_prefix("packages/")?;
    let (folder, name) = inside.rsplit_once('/')?;
    if name.ends_with(".svg") && !inside.starts_with("icons/assets/") {
        return Some(format!(
            "{path}: move it to packages/icons/assets/icons/{name}"
        ));
    }
    let is_a_language = name.strip_suffix(".json").is_some_and(|code| {
        folder.ends_with("languages")
            || (code.len() == 2 && code.bytes().all(|letter| letter.is_ascii_lowercase()))
    });
    (is_a_language && folder != "text/languages")
        .then(|| format!("{path}: move it to packages/text/languages/{name}"))
}

fn old_names(file: &File) -> Vec<String> {
    let path = file.path.as_str();
    if OLD_NAMES_ARE_FINE_IN
        .iter()
        .any(|fine| path == *fine || (fine.ends_with('/') && path.starts_with(fine)))
    {
        return Vec::new();
    }
    let mut wrong = Vec::new();
    for (index, line) in file.text.lines().enumerate() {
        let mut line = line.to_owned();
        for fine in NOT_AN_OLD_FOLDER {
            line = line.replace(fine, "");
        }
        if path == UNTIL_MAIN_HAS_TASKS.0 {
            line = line.replace(UNTIL_MAIN_HAS_TASKS.1, "");
        }
        for (old, new) in OLD_FOLDERS {
            if line.contains(old) {
                wrong.push(format!("{path}:{}: {old} is now {new}", index + 1));
            }
        }
    }
    wrong
}

fn incomplete_packages(files: &[File]) -> Vec<String> {
    let has = |path: &str| files.iter().any(|file| file.path == path);
    let table = files
        .iter()
        .find(|file| file.path == LAYER_TABLE)
        .map_or("", |file| file.text.as_str());
    files
        .iter()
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
                .any(|line| line.starts_with(&format!("| `{name}` |")))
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
        (file("docs/a.md", "one\nsee ./crates/ui"), "packages/"),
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
