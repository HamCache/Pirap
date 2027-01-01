#![expect(clippy::unwrap_used, reason = "a failed step of a test should stop it")]

mod git_fixture;

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use git_fixture::{Sandbox, contents, root, write};
use pirap_application::ports::{GitChanges, GitError};
use pirap_domain::changes::belongs_to_the_workspace;
use pirap_domain::{
    BranchKey, CannotConvert, ChangeKind, ChangeList, ChangeSide, Changes, DiffLine, FileDiff,
    LineDiff, Operation, WorkspacePath,
};
use pirap_store::Formats;
use pirap_store::git::{GitProgram, GitSurroundings, OwnIndex, RepositoryChanges, UserConfig};

const DEV: &str = "pirap/environments/dev.yaml";

fn reader(workspace: &Path) -> RepositoryChanges {
    reader_with(workspace, UserConfig::default())
}

fn reader_with(workspace: &Path, user: UserConfig) -> RepositoryChanges {
    let program = GitProgram::new(GitSurroundings {
        user,
        ..GitSurroundings::default()
    });
    RepositoryChanges::new(
        &root(workspace),
        Arc::new(program),
        Formats::default(),
        Arc::new(OwnIndex::default()),
    )
}

fn read(workspace: &Path) -> Changes {
    reader(workspace).read().unwrap().unwrap()
}

fn path(text: &str) -> WorkspacePath {
    text.parse().unwrap()
}

type Listed = (Vec<String>, Vec<String>, usize);

fn as_listed(changes: &Changes) -> Listed {
    let list = |list: &ChangeList| {
        let mut files: Vec<String> = list
            .files
            .iter()
            .map(|file| {
                let letter = match &file.kind {
                    ChangeKind::Modified => "M",
                    ChangeKind::Added => "A",
                    ChangeKind::Deleted => "D",
                    ChangeKind::Renamed { from } => return format!("R {from} > {}", file.path),
                    ChangeKind::TypeChanged => "T",
                    ChangeKind::Conflicted => "U",
                    ChangeKind::MaybeModified { .. } => "?",
                };
                format!("{letter} {}", file.path)
            })
            .collect();
        files.sort();
        files
    };
    (
        list(&changes.staged),
        list(&changes.unstaged),
        changes.staged_outside,
    )
}

fn as_git_lists(sandbox: &Sandbox, repo: &Path, prefix: &str) -> Listed {
    let args = ["status", "--porcelain=v2", "-z", "--untracked-files=all"];
    let status = sandbox.git(repo, &args);
    let no_renames = [&args[..], &["--no-renames"]].concat();
    let split = sandbox.git(repo, &no_renames);
    let inside = |path: &str| {
        let path = path.strip_prefix(prefix)?;
        belongs_to_the_workspace(path.as_bytes()).then(|| path.to_owned())
    };
    let (mut staged, mut unstaged) = (Vec::new(), Vec::new());
    let mut records = status.split_terminator('\0');
    while let Some(record) = records.next() {
        let (kind, rest) = record.split_once(' ').unwrap();
        let fields = match kind {
            "1" => 8,
            "2" => 9,
            "u" => 10,
            "?" => {
                if let Some(path) = inside(rest) {
                    unstaged.push(format!("A {path}"));
                }
                continue;
            }
            _ => panic!("{record}"),
        };
        let path = record.splitn(fields + 1, ' ').last().unwrap();
        let from = (kind == "2").then(|| records.next().unwrap());
        if kind == "u" {
            unstaged.extend(inside(path).map(|path| format!("U {path}")));
            continue;
        }
        let (x, y) = (&rest[..1], &rest[1..2]);
        if let (Some(from), Some(to)) = (from.and_then(inside), inside(path)) {
            staged.push(format!("R {from} > {to}"));
        } else if x != "." {
            staged.extend(inside(path).map(|path| format!("{} {path}", x.replace('R', "A"))));
            staged.extend(from.and_then(inside).map(|path| format!("D {path}")));
        }
        if y != "." {
            unstaged.extend(inside(path).map(|path| format!("{y} {path}")));
        }
    }
    unstaged.retain(|line| !path(&line[2..]).is_private());
    staged.sort();
    unstaged.sort();
    let outside = split
        .split_terminator('\0')
        .filter(|record| record.starts_with("1 ") && &record[2..3] != ".")
        .filter(|record| inside(record.splitn(9, ' ').last().unwrap()).is_none())
        .count();
    (staged, unstaged, outside)
}

#[track_caller]
fn assert_same_as_git(sandbox: &Sandbox, repo: &Path, prefix: &str) -> Changes {
    let before = contents(&sandbox.path());
    let changes = read(&repo.join(prefix));
    assert_eq!(contents(&sandbox.path()), before);
    assert_eq!(as_listed(&changes), as_git_lists(sandbox, repo, prefix));
    changes
}

fn chmod(file: &Path, mode: u32) {
    fs::set_permissions(file, fs::Permissions::from_mode(mode)).unwrap();
}

fn text(lines: usize, seed: &str) -> String {
    (0..lines).map(|line| format!("{seed} {line}\n")).collect()
}

fn with_every_change(sandbox: &Sandbox, repo: &Path, prefix: &str) -> PathBuf {
    let at = repo.join(prefix);
    let folder = at.join("pirap");
    for name in [
        "edited",
        "staged",
        "both",
        "gone",
        "gone-staged",
        "to-link",
        "to-link-staged",
        "to-folder",
        "mode",
        "mode-staged",
        "hidden-by-flag",
        "kept",
    ] {
        write(&folder.join(name), &text(20, name));
    }
    write(&folder.join("moved"), &text(20, "moved"));
    write(&folder.join("moved-and-edited"), &text(20, "edited later"));
    write(&at.join(".gitignore"), "*.ignored\n/pirap/history/\n");
    write(&at.join("src/main.rs"), "fn main() {}\n");
    write(&at.join("src/lib.rs"), &text(20, "lib"));
    write(&repo.join("other/pirap/workspace.yaml"), "pirap: 1\n");
    write(&repo.join("README.md"), "read me\n");
    symlink("kept", folder.join("link")).unwrap();
    sandbox.commit(repo, "first");

    write(&folder.join("edited"), &text(21, "edited"));
    write(&folder.join("staged"), &text(21, "staged"));
    write(&folder.join("both"), &text(21, "both"));
    chmod(&folder.join("mode-staged"), 0o755);
    write(&folder.join("new-staged"), "new");
    fs::remove_file(folder.join("to-link-staged")).unwrap();
    symlink("kept", folder.join("to-link-staged")).unwrap();
    fs::remove_file(folder.join("gone-staged")).unwrap();
    fs::rename(folder.join("moved"), folder.join("moved-here")).unwrap();
    fs::rename(
        folder.join("moved-and-edited"),
        folder.join("moved-and-edited-here"),
    )
    .unwrap();
    write(
        &folder.join("moved-and-edited-here"),
        &format!("{}end\n", text(20, "edited later")),
    );
    fs::rename(at.join("src/lib.rs"), folder.join("came-in")).unwrap();
    write(&at.join("src/main.rs"), "fn main() { staged() }\n");
    write(&repo.join("other/pirap/workspace.yaml"), "pirap: 1\nx: 1\n");
    sandbox.git(repo, &["add", "--all"]);
    sandbox.git(
        repo,
        &["reset", "--quiet", "--", &format!("{prefix}pirap/edited")],
    );

    write(&folder.join("both"), &text(22, "both"));
    write(&at.join("src/main.rs"), "fn main() { again() }\n");
    fs::remove_file(folder.join("gone")).unwrap();
    fs::remove_file(folder.join("to-link")).unwrap();
    symlink("kept", folder.join("to-link")).unwrap();
    fs::remove_file(folder.join("to-folder")).unwrap();
    write(&folder.join("to-folder/inside"), "x");
    chmod(&folder.join("mode"), 0o755);
    write(&folder.join("hidden-by-flag"), "changed");
    let flagged = format!("{prefix}pirap/hidden-by-flag");
    sandbox.git(repo, &["update-index", "--assume-unchanged", &flagged]);
    for name in [
        "new",
        "a/b/c/deep",
        "-dash",
        "glob*[a]?",
        "with space",
        "line\nbreak",
        "ก\u{e33}",
        "caf\u{e9}",
        "cafe\u{301}-2",
        "x.ignored",
        "history/2026.jsonl",
        "environments/dev.secret",
        "environments/dev.local",
    ] {
        write(&folder.join(name), "new");
    }
    write(&at.join("src/new.rs"), "new");
    write(&repo.join("other/pirap/new.yaml"), "new");
    write(&folder.join("later"), "later");
    let later = format!("{prefix}pirap/later");
    sandbox.git(repo, &["add", "--intent-to-add", &later]);
    fs::create_dir(folder.join("empty")).unwrap();
    write(
        &at.join(".gitignore"),
        "*.ignored\n/pirap/history/\n# more\n",
    );
    folder
}

#[test]
fn every_kind_of_change_is_listed_as_git_lists_it() {
    for prefix in ["", "services/shop/"] {
        let (sandbox, repo) = Sandbox::with_repository();
        with_every_change(&sandbox, &repo, prefix);
        let changes = assert_same_as_git(&sandbox, &repo, prefix);
        assert_eq!(changes.staged_outside, 3, "{prefix}");
        assert_eq!(changes.staged.total, 9, "{prefix}");
        assert_eq!(changes.unstaged.total, 18, "{prefix}");
        let moved = changes.staged.files.iter().filter(|file| {
            matches!(&file.kind, ChangeKind::Renamed { from } if from.to_string().starts_with("pirap/moved"))
        });
        assert_eq!(moved.count(), 2);
    }
}

struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % 1_000_003).unwrap() % sides
    }
}

#[test]
fn random_work_is_listed_as_git_lists_it() {
    const FILES: [&str; 14] = [
        "ws/pirap/a",
        "ws/pirap/a.b",
        "ws/pirap/a-b/c",
        "ws/pirap/environments/dev.yaml",
        "ws/pirap/environments/x/y",
        "ws/pirap/z",
        "ws/.gitignore",
        "ws/pirap.yaml",
        "ws/src/a",
        "ws/src/b/c",
        "pirap/a",
        "a",
        "ws/pirap/b",
        "zz/ws/pirap/a",
    ];
    for seed in 1..=25_u64 {
        let (sandbox, repo) = Sandbox::with_repository();
        fs::create_dir_all(repo.join("ws/pirap")).unwrap();
        let mut dice = Dice(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        for step in 0..30 {
            let name = FILES[dice.roll(FILES.len())];
            let file = repo.join(name);
            match dice.roll(8) {
                0..=2 => write(
                    &file,
                    &text(12 + dice.roll(3), &format!("{}", dice.roll(4))),
                ),
                3 => {
                    let _ = fs::remove_file(&file);
                }
                4 if file.is_file() => chmod(&file, [0o644, 0o755][dice.roll(2)]),
                5 => {
                    let _ = sandbox
                        .command(&repo, &["add", "--all", "--", name])
                        .output();
                }
                6 => {
                    let _ = sandbox
                        .command(&repo, &["rm", "-q", "--cached", name])
                        .output();
                }
                7 if step % 5 == 0 => {
                    let _ = sandbox
                        .command(&repo, &["commit", "--quiet", "--message", "step"])
                        .output();
                }
                _ => {}
            }
            assert_same_as_git(&sandbox, &repo, "ws/");
        }
    }
}

#[test]
fn a_folder_without_git_has_no_changes() {
    let sandbox = Sandbox::new();
    write(&sandbox.path().join(DEV), "x");
    assert_eq!(reader(&sandbox.path()).read(), Ok(None));
}

#[test]
fn a_first_commit_a_detached_head_and_the_last_commit_are_told() {
    let (sandbox, repo) = Sandbox::with_repository();
    assert_eq!(as_listed(&read(&repo)), (vec![], vec![], 0));
    write(&repo.join(DEV), "a: 1\n");
    write(&repo.join("src/a"), "x");
    sandbox.git(&repo, &["add", "--all"]);
    write(&repo.join("pirap/workspace.yaml"), "b: 1\n");
    let unborn = assert_same_as_git(&sandbox, &repo, "");
    assert_eq!(unborn.head.branch.to_string(), "branch:main");
    assert_eq!((unborn.head.commit, unborn.last_commit), (None, None));
    assert_eq!(unborn.staged_outside, 1);

    let id = sandbox.commit(&repo, "First\n\nbody");
    let clean = read(&repo);
    assert!(clean.staged.is_empty() && clean.unstaged.is_empty());
    let last = clean.last_commit.unwrap();
    assert_eq!(
        (last.id.as_str(), last.summary.as_str()),
        (id.as_str(), "First")
    );

    sandbox.git(&repo, &["switch", "--quiet", "--detach"]);
    assert!(matches!(read(&repo).head.branch, BranchKey::Detached(_)));
}

#[test]
fn commits_that_the_upstream_does_not_have_are_counted() {
    let (sandbox, repo) = Sandbox::with_repository();
    sandbox.commit(&repo, "first");
    assert_eq!(read(&repo).ahead, None);
    let remote = sandbox.path().join("remote.git");
    let remote = remote.to_str().unwrap();
    sandbox.git(&repo, &["init", "--quiet", "--bare", remote]);
    sandbox.git(&repo, &["remote", "add", "origin", remote]);
    sandbox.git(
        &repo,
        &["push", "--quiet", "--set-upstream", "origin", "main"],
    );
    assert_eq!(read(&repo).ahead, Some(0));
    sandbox.git(&repo, &["switch", "--quiet", "--create", "side"]);
    sandbox.commit(&repo, "on the side");
    assert_eq!(read(&repo).ahead, None);
    sandbox.git(&repo, &["branch", "--quiet", "--set-upstream-to=main"]);
    assert_eq!(read(&repo).ahead, Some(1));
    sandbox.git(&repo, &["switch", "--quiet", "main"]);
    sandbox.commit(&repo, "second");
    sandbox.merge(&repo, &["side"]);
    let counted = sandbox.git(&repo, &["rev-list", "--count", "@{upstream}..HEAD"]);
    assert_eq!(counted.trim(), "3");
    assert_eq!(read(&repo).ahead, Some(3));
    sandbox.git(&repo, &["update-ref", "-d", "refs/remotes/origin/main"]);
    assert_eq!(read(&repo).ahead, None);
}

fn in_conflict(command: &[&str]) -> (Sandbox, PathBuf) {
    let (sandbox, repo) = Sandbox::with_repository();
    write(&repo.join(DEV), "a: 1\n");
    write(&repo.join("pirap/deleted-by-us"), "1\n");
    write(&repo.join("src/a"), "1\n");
    sandbox.commit(&repo, "first");
    sandbox.git(&repo, &["switch", "--quiet", "--create", "other"]);
    write(&repo.join(DEV), "a: 2\n");
    write(&repo.join("pirap/deleted-by-us"), "2\n");
    write(&repo.join("pirap/new"), "2\n");
    write(&repo.join("src/a"), "2\n");
    sandbox.commit(&repo, "other");
    sandbox.git(&repo, &["switch", "--quiet", "main"]);
    write(&repo.join(DEV), "a: 3\n");
    fs::remove_file(repo.join("pirap/deleted-by-us")).unwrap();
    write(&repo.join("src/a"), "3\n");
    sandbox.commit(&repo, "main");
    let ran = sandbox.command(&repo, command).output().unwrap();
    assert!(!ran.status.success());
    (sandbox, repo)
}

#[test]
fn an_unfinished_operation_and_its_conflicts_are_told() {
    for (command, operation) in [
        (&["merge", "other"][..], Operation::Merge),
        (&["rebase", "other"], Operation::Rebase),
        (&["cherry-pick", "other"], Operation::CherryPick),
        (&["revert", "HEAD~1"], Operation::Revert),
    ] {
        let (sandbox, repo) = in_conflict(command);
        let changes = assert_same_as_git(&sandbox, &repo, "");
        assert_eq!(changes.operation, Some(operation));
        let conflicts = changes.unstaged.files.iter();
        let conflicts = conflicts.filter(|file| file.kind == ChangeKind::Conflicted);
        assert!(conflicts.count() > 0, "{command:?}");
    }
    let (sandbox, repo) = Sandbox::with_repository();
    sandbox.commit(&repo, "first");
    sandbox.git(&repo, &["bisect", "start"]);
    assert_eq!(read(&repo).operation, Some(Operation::Bisect));
}

#[test]
fn a_linked_worktree_and_a_submodule_have_their_own_changes() {
    let (sandbox, repo) = Sandbox::with_repository();
    write(&repo.join(DEV), "a: 1\n");
    sandbox.commit(&repo, "first");
    let linked = sandbox.path().join("linked");
    let linked_name = linked.to_str().unwrap();
    sandbox.git(&repo, &["worktree", "add", "--quiet", linked_name]);
    write(&linked.join(DEV), "a: 2\n");
    sandbox.git(&linked, &["add", "--all"]);
    let changes = assert_same_as_git(&sandbox, &linked, "");
    assert_eq!(changes.staged.total, 1);
    assert!(read(&repo).staged.is_empty());

    let outer = sandbox.path().join("outer");
    fs::create_dir(&outer).unwrap();
    sandbox.git(&outer, &["init", "--quiet"]);
    let from = repo.to_str().unwrap();
    let allow = "protocol.file.allow=always";
    sandbox.git(
        &outer,
        &["-c", allow, "submodule", "--quiet", "add", from, "shop"],
    );
    write(&outer.join("shop").join(DEV), "a: 3\n");
    let changes = assert_same_as_git(&sandbox, &outer.join("shop"), "");
    assert_eq!(changes.unstaged.total, 1);
}

#[test]
fn a_repository_inside_the_workspace_is_one_row() {
    let (sandbox, repo) = Sandbox::with_repository();
    write(&repo.join(DEV), "a: 1\n");
    sandbox.commit(&repo, "first");
    let inner = repo.join("pirap/inner");
    write(&inner.join("file"), "x");
    sandbox.git(&inner, &["init", "--quiet"]);
    sandbox.commit(&inner, "inner");
    let listed = as_listed(&read(&repo));
    assert_eq!(listed, (vec![], vec!["A pirap/inner".to_owned()], 0));
    let diff = reader(&repo).diff(&path("pirap/inner"), ChangeSide::Unstaged);
    assert_eq!(diff, Ok(FileDiff::Repository));
}

#[test]
fn the_ignore_file_and_the_line_ends_of_the_user_count() {
    let (sandbox, repo) = Sandbox::with_repository();
    write(&repo.join(DEV), "a: 1\nb: 2\n");
    sandbox.commit(&repo, "first");
    let home = sandbox.path().join("home");
    write(
        &home.join("included"),
        "[core]\n\texcludesFile = ~/ignored\n",
    );
    write(&home.join("ignored"), "*.swp\n");
    write(&home.join(".config/git/ignore"), "*.default\n");
    write(
        &home.join(".gitconfig"),
        "[include]\n\tpath = included\n[core]\n\tautocrlf = input\n",
    );
    write(&repo.join("pirap/x.swp"), "x");
    write(&repo.join("pirap/x.default"), "x");
    write(&repo.join(DEV), "a: 1\r\nb: 2\r\n");
    let config = home.join(".gitconfig");
    let as_git = |args: &[&str]| {
        let mut command = sandbox.command(&repo, args);
        command.env("HOME", &home).env("GIT_CONFIG_GLOBAL", &config);
        String::from_utf8(command.output().unwrap().stdout).unwrap()
    };
    let read = || {
        let reader = reader_with(&repo, UserConfig::at_home(&home));
        as_listed(&reader.read().unwrap().unwrap()).1
    };
    assert_eq!(as_git(&["diff", "--name-only"]), "");
    let untracked = as_git(&["ls-files", "--others", "--exclude-standard"]);
    assert_eq!(untracked, "pirap/x.default\n");
    assert_eq!(read(), ["A pirap/x.default"]);

    fs::remove_file(home.join("included")).unwrap();
    assert_eq!(read(), ["A pirap/x.swp"]);
}

fn diff(workspace: &Path, file: &str, side: ChangeSide) -> FileDiff {
    reader(workspace).diff(&path(file), side).unwrap()
}

fn as_printed(diff: &FileDiff) -> (Vec<String>, usize, usize) {
    let FileDiff::Lines(LineDiff {
        hunks,
        added,
        removed,
        ..
    }) = diff
    else {
        panic!("{diff:?}");
    };
    let mut printed = Vec::new();
    for hunk in hunks {
        let mut numbers = (None, None);
        for line in &hunk.lines {
            let (old, new, text) = match line {
                DiffLine::Context { old, new, text } => {
                    (Some(*old), Some(*new), format!(" {text}"))
                }
                DiffLine::Removed { old, text } => (Some(*old), None, format!("-{text}")),
                DiffLine::Added { new, text } => (None, Some(*new), format!("+{text}")),
                DiffLine::NoNewlineAtEnd => {
                    printed.push("\\ No newline at end of file".to_owned());
                    continue;
                }
            };
            for (last, now) in [(&mut numbers.0, old), (&mut numbers.1, new)] {
                assert!(last.is_none() || now.is_none() || *last == now.map(|now| now - 1));
                *last = now.or(*last);
            }
            printed.push(text);
        }
    }
    (printed, *added, *removed)
}

fn as_git_prints(sandbox: &Sandbox, repo: &Path, file: &str, side: ChangeSide) -> Vec<String> {
    let mut args = vec![
        "diff",
        "--no-color",
        "--no-ext-diff",
        "--diff-algorithm=myers",
    ];
    if side == ChangeSide::Staged {
        args.push("--cached");
    }
    args.extend(["--", file]);
    let printed = sandbox.git(repo, &args);
    let mut lines = printed
        .split_terminator('\n')
        .skip_while(|line| !line.starts_with("@@"));
    let mut kept = Vec::new();
    for line in lines.by_ref() {
        if !line.starts_with("@@") {
            kept.push(line.strip_suffix('\r').unwrap_or(line).to_owned());
        }
    }
    kept
}

#[test]
fn the_lines_of_a_diff_are_the_lines_of_git() {
    let (sandbox, repo) = Sandbox::with_repository();
    let mut dice = Dice(77);
    for round in 0..40 {
        let make = |dice: &mut Dice| {
            let lines = dice.roll(40);
            let mut text: String = (0..lines)
                .map(|_| format!("{}line {}\n", "  ".repeat(dice.roll(3)), dice.roll(12)))
                .collect();
            if dice.roll(4) == 0 {
                text.push_str("the end");
            }
            if dice.roll(6) == 0 {
                text = text.replace('\n', "\r\n");
            }
            text
        };
        write(&repo.join(DEV), &make(&mut dice));
        sandbox.commit(&repo, &format!("round {round}"));
        write(&repo.join(DEV), &make(&mut dice));
        sandbox.git(&repo, &["add", "--all"]);
        write(&repo.join(DEV), &make(&mut dice));
        for side in [ChangeSide::Staged, ChangeSide::Unstaged] {
            let expected = as_git_prints(&sandbox, &repo, DEV, side);
            let diff = diff(&repo, DEV, side);
            if expected.is_empty() {
                assert_eq!(diff, FileDiff::Same);
                continue;
            }
            let (printed, added, removed) = as_printed(&diff);
            assert_eq!(printed, expected, "round {round}, {side:?}");
            let count = |sign| {
                expected
                    .iter()
                    .filter(|line| line.starts_with(sign))
                    .count()
            };
            assert_eq!((added, removed), (count('+'), count('-')));
        }
    }
}

#[test]
fn a_diff_says_when_there_are_no_lines_to_show() {
    let (sandbox, repo) = Sandbox::with_repository();
    for name in ["binary", "large", "long", "mode", "link", "same", "moved"] {
        write(&repo.join("pirap").join(name), &text(20, name));
    }
    sandbox.commit(&repo, "first");
    write(&repo.join("pirap/binary"), "a\0b");
    write(&repo.join("pirap/large"), &"x\n".repeat(600_000));
    write(&repo.join("pirap/long"), &"x\n".repeat(30_000));
    chmod(&repo.join("pirap/mode"), 0o755);
    fs::remove_file(repo.join("pirap/link")).unwrap();
    symlink("same", repo.join("pirap/link")).unwrap();
    fs::rename(repo.join("pirap/moved"), repo.join("pirap/here")).unwrap();
    write(
        &repo.join("pirap/here"),
        &format!("{}more\n", text(20, "moved")),
    );
    write(
        &repo.join("pirap/environments/dev.secret"),
        "token: hunter2",
    );

    let unstaged = |file| diff(&repo, file, ChangeSide::Unstaged);
    assert_eq!(unstaged("pirap/binary"), FileDiff::Binary);
    assert_eq!(
        unstaged("pirap/large"),
        FileDiff::TooLarge { bytes: 1_200_000 }
    );
    assert_eq!(unstaged("pirap/long"), FileDiff::TooLarge { bytes: 60_000 });
    assert_eq!(unstaged("pirap/same"), FileDiff::Same);
    assert_eq!(unstaged("pirap/not-there"), FileDiff::Same);
    assert_eq!(unstaged("pirap/environments/dev.secret"), FileDiff::Private);
    let FileDiff::Lines(mode) = unstaged("pirap/mode") else {
        panic!();
    };
    assert_eq!((mode.executable, mode.hunks.len()), (Some(true), 0));
    let (link, ..) = as_printed(&unstaged("pirap/link"));
    assert_eq!(link[20..], ["+same", "\\ No newline at end of file"]);

    sandbox.git(&repo, &["add", "--all", "pirap/here", "pirap/moved"]);
    let (moved, added, removed) = as_printed(&diff(&repo, "pirap/here", ChangeSide::Staged));
    assert_eq!((added, removed), (1, 0));
    assert_eq!(moved.last().unwrap(), "+more");
}

#[test]
fn reading_runs_no_program_and_a_filter_is_named_instead() {
    let (sandbox, repo) = Sandbox::with_repository();
    let marker = sandbox.path().join("was-run");
    let touch = format!("touch '{}'; cat", marker.display());
    write(
        &repo.join(".gitattributes"),
        "* diff=evil\n*.bin filter=evil\n*.none filter=unknown\n",
    );
    for name in ["a.bin", "touched.bin", "x.none", "plain"] {
        write(&repo.join("pirap").join(name), "one\n");
    }
    sandbox.commit(&repo, "first");
    let evil = sandbox.path().join("home/.gitconfig");
    write(&evil, &format!("[filter \"evil\"]\n\tclean = {touch}\n"));
    for key in [
        "core.fsmonitor",
        "core.pager",
        "core.sshCommand",
        "diff.evil.textconv",
        "diff.evil.command",
        "diff.external",
        "filter.evil.process",
        "filter.evil.smudge",
        "filter.evil.clean",
        "gpg.program",
    ] {
        sandbox.git(&repo, &["config", key, &touch]);
    }
    for hook in ["post-index-change", "reference-transaction", "pre-commit"] {
        let script = repo.join(".git/hooks").join(hook);
        write(&script, &format!("#!/bin/sh\n{touch}\n"));
        chmod(&script, 0o755);
    }
    write(&repo.join("pirap/a.bin"), "two\n");
    write(&repo.join("pirap/touched.bin"), "one\n");
    let past = fs::File::open(repo.join("pirap/touched.bin")).unwrap();
    past.set_modified(std::time::SystemTime::UNIX_EPOCH)
        .unwrap();
    write(&repo.join("pirap/x.none"), "two\n");
    write(&repo.join("pirap/plain"), "two\n");

    for process_is_set in [true, false] {
        let user = if process_is_set {
            UserConfig::default()
        } else {
            for key in ["filter.evil.process", "filter.evil.clean"] {
                sandbox.git(&repo, &["config", "--unset", key]);
            }
            UserConfig::at_home(evil.parent().unwrap())
        };
        let before = contents(&sandbox.path());
        let reader = reader_with(&repo, user);
        let changes = reader.read().unwrap().unwrap();
        let listed = as_listed(&changes).1;
        assert_eq!(
            listed,
            [
                "? pirap/a.bin",
                "? pirap/touched.bin",
                "M pirap/plain",
                "M pirap/x.none"
            ]
        );
        let filter = "evil".to_owned();
        let kinds: Vec<_> = changes
            .unstaged
            .files
            .iter()
            .map(|file| &file.kind)
            .collect();
        assert_eq!(
            *kinds[0],
            ChangeKind::MaybeModified {
                filter: filter.clone()
            }
        );
        for file in ["pirap/a.bin", "pirap/plain", "pirap/x.none"] {
            let diff = reader.diff(&path(file), ChangeSide::Unstaged).unwrap();
            if file == "pirap/a.bin" {
                let needed = FileDiff::NeedsFilter {
                    filter: filter.clone(),
                };
                assert_eq!(diff, needed);
            } else {
                assert_eq!(as_printed(&diff).0, ["-one", "+two"]);
            }
        }
        assert_eq!(contents(&sandbox.path()), before);
        assert!(!marker.exists());
    }
}

#[test]
fn a_name_that_is_not_text_is_kept_byte_for_byte() {
    let (sandbox, repo) = Sandbox::with_repository();
    write(&repo.join(DEV), "a: 1\n");
    let blob = sandbox.git(&repo, &["hash-object", "-w", DEV]);
    let line = format!("100644 {} 0\tpirap/caf", blob.trim());
    let line = [line.as_bytes(), b"\xe9\0"].concat();
    sandbox.git_with_input(&repo, &["update-index", "-z", "--index-info"], &line);
    let changes = read(&repo);
    assert_eq!(changes.staged.files[0].path.as_bytes(), b"pirap/caf\xe9");
    let odd = &changes.staged.files[0].path;
    let diff = reader(&repo).diff(odd, ChangeSide::Staged).unwrap();
    assert_eq!(as_printed(&diff).0, ["+a: 1"]);
}

#[test]
fn a_folder_that_became_a_link_is_not_followed() {
    let (sandbox, repo) = Sandbox::with_repository();
    write(&repo.join("pirap/environments/dev.yaml"), "a: 1\n");
    write(&repo.join("src/environments/dev.yaml"), "a: 2\n");
    sandbox.commit(&repo, "first");
    fs::remove_dir_all(repo.join("pirap/environments")).unwrap();
    symlink("../src/environments", repo.join("pirap/environments")).unwrap();
    assert_same_as_git(&sandbox, &repo, "");
}

#[test]
fn a_damaged_index_is_an_error_without_its_content() {
    let (sandbox, repo) = Sandbox::with_repository();
    write(&repo.join(DEV), "a: 1\n");
    sandbox.commit(&repo, "first");
    fs::write(repo.join(".git/index"), "hunter2").unwrap();
    let Err(GitError::Unreadable(reason)) = reader(&repo).read() else {
        panic!("a damaged index is refused");
    };
    assert_eq!(reason, "its index or ignore rules cannot be read");
}

#[test]
fn a_split_index_and_a_sparse_checkout_are_read() {
    let (sandbox, repo) = Sandbox::with_repository();
    write(&repo.join(DEV), "a: 1\n");
    write(&repo.join("src/deep/a"), "1");
    write(&repo.join("docs/deep/a"), "1");
    sandbox.commit(&repo, "first");
    sandbox.git(&repo, &["update-index", "--split-index"]);
    write(&repo.join(DEV), "a: 2\n");
    sandbox.git(&repo, &["add", "--all"]);
    assert_same_as_git(&sandbox, &repo, "");
    sandbox.git(&repo, &["update-index", "--no-split-index"]);
    sandbox.git(
        &repo,
        &[
            "sparse-checkout",
            "set",
            "--cone",
            "--sparse-index",
            "pirap",
        ],
    );
    write(&repo.join(DEV), "a: 3\n");
    let changes = assert_same_as_git(&sandbox, &repo, "");
    assert_eq!(changes.staged_outside, 0);
}

#[test]
fn of_two_equal_files_the_one_with_the_same_name_was_moved() {
    let (sandbox, repo) = Sandbox::with_repository();
    for file in ["pirap/old/a.txt", "pirap/old/b.txt"] {
        write(&repo.join(file), "the same in both\n");
    }
    sandbox.commit(&repo, "first");
    fs::remove_dir_all(repo.join("pirap/old")).unwrap();
    write(&repo.join("pirap/new/b.txt"), "the same in both\n");
    sandbox.git(&repo, &["add", "-A"]);
    let changes = assert_same_as_git(&sandbox, &repo, "");
    let from = path("pirap/old/b.txt");
    let kinds: Vec<_> = changes.staged.files.into_iter().map(|f| f.kind).collect();
    assert_eq!(kinds, [ChangeKind::Renamed { from }, ChangeKind::Deleted]);
}

#[test]
fn a_diff_does_not_read_through_a_linked_folder() {
    let (sandbox, repo) = Sandbox::with_repository();
    write(&repo.join("pirap/part/a.txt"), "one\n");
    sandbox.commit(&repo, "first");
    let away = sandbox.path().join("away");
    write(&away.join("a.txt"), "a file of the user\n");
    fs::remove_dir_all(repo.join("pirap/part")).unwrap();
    symlink(&away, repo.join("pirap/part")).unwrap();
    let shown = diff(&repo, "pirap/part/a.txt", ChangeSide::Unstaged);
    assert_eq!(as_printed(&shown).0, ["-one"]);
}

#[test]
fn a_pipe_in_the_place_of_a_file_does_not_block() {
    let (sandbox, repo) = Sandbox::with_repository();
    for file in ["pirap/a.txt", "pirap/b.txt"] {
        write(&repo.join(file), "one\n");
    }
    sandbox.commit(&repo, "first");
    fs::remove_file(repo.join("pirap/a.txt")).unwrap();
    let made = std::process::Command::new("mkfifo")
        .arg(repo.join("pirap/a.txt"))
        .status();
    assert!(made.unwrap().success());
    write(&repo.join("pirap/b.txt"), "two\n");
    let (sender, answers) = std::sync::mpsc::channel();
    let folder = repo.clone();
    std::thread::spawn(move || {
        let changes = read(&folder);
        let shown = diff(&folder, "pirap/a.txt", ChangeSide::Unstaged);
        sender.send((as_listed(&changes).1, shown)).unwrap();
    });
    let answer = answers.recv_timeout(std::time::Duration::from_secs(20));
    let (listed, shown) = answer.expect("the pipe is not opened");
    assert_eq!(listed, ["M pirap/b.txt", "T pirap/a.txt"]);
    assert_eq!(as_printed(&shown).0, ["-one"]);
}

#[test]
fn a_folder_that_cannot_be_read_leaves_the_rest_listed() {
    let (sandbox, repo) = Sandbox::with_repository();
    write(&repo.join("pirap/closed/a.txt"), "one\n");
    write(&repo.join("pirap/b.txt"), "one\n");
    sandbox.commit(&repo, "first");
    write(&repo.join("pirap/b.txt"), "two\n");
    write(&repo.join("pirap/new.txt"), "new\n");
    chmod(&repo.join("pirap/closed"), 0);
    let listed = as_listed(&read(&repo)).1;
    let of_git = as_git_lists(&sandbox, &repo, "").1;
    chmod(&repo.join("pirap/closed"), 0o755);
    assert_eq!(listed, ["A pirap/new.txt", "M pirap/b.txt"]);
    assert_eq!(listed, of_git);
}

#[test]
fn a_file_that_cannot_be_converted_is_listed_and_says_why() {
    for (settings, attributes, text, reason) in [
        (
            vec![("core.autocrlf", "input"), ("core.safecrlf", "true")],
            "",
            &b"one\r\ntwo\r\n"[..],
            CannotConvert::LineEnds,
        ),
        (
            vec![],
            "*.txt working-tree-encoding=UTF-16\n",
            b"abc",
            CannotConvert::Encoding("UTF-16".to_owned()),
        ),
        (
            vec![],
            "*.txt working-tree-encoding=NOPE\n",
            b"two\n",
            CannotConvert::Encoding("NOPE".to_owned()),
        ),
    ] {
        let (sandbox, repo) = Sandbox::with_repository();
        write(&repo.join("pirap/a.txt"), "one\n");
        write(&repo.join("pirap/b.yaml"), "one\n");
        sandbox.commit(&repo, "first");
        for (name, value) in settings {
            sandbox.git(&repo, &["config", name, value]);
        }
        write(&repo.join(".gitattributes"), attributes);
        fs::write(repo.join("pirap/a.txt"), text).unwrap();
        write(&repo.join("pirap/b.yaml"), "two\n");
        assert_eq!(
            as_listed(&read(&repo)).1,
            ["M pirap/a.txt", "M pirap/b.yaml"]
        );
        let shown = diff(&repo, "pirap/a.txt", ChangeSide::Unstaged);
        assert_eq!(shown, FileDiff::CannotConvert { reason });
        let other = diff(&repo, "pirap/b.yaml", ChangeSide::Unstaged);
        assert_eq!(as_printed(&other).0, ["-one", "+two"]);
    }
}

#[test]
fn a_tree_as_deep_as_git_allows_is_compared() {
    let (sandbox, repo) = Sandbox::with_repository();
    write(&repo.join(DEV), "a: 1\n");
    sandbox.commit(&repo, "first");
    let mut tree = sandbox.git(&repo, &["rev-parse", "HEAD^{tree}"]);
    for _ in 0..4_000 {
        let line = format!("040000 tree {}\td\n", tree.trim());
        let made = sandbox.git_with_input(&repo, &["mktree"], line.as_bytes());
        tree = String::from_utf8(made).unwrap();
    }
    let commit = sandbox.git(&repo, &["commit-tree", "-m", "deep", tree.trim()]);
    sandbox.git(&repo, &["update-ref", "HEAD", commit.trim()]);
    let folder = repo.clone();
    let small = std::thread::Builder::new().stack_size(256 * 1024);
    let changes = small.spawn(move || read(&folder)).unwrap().join().unwrap();
    assert_eq!(as_listed(&changes).0, [format!("A {DEV}")]);
    assert_eq!(changes.staged_outside, 1);
}
