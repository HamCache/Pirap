#![expect(clippy::unwrap_used, reason = "a failed step of a test should stop it")]

mod git_fixture;

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs;
use std::io::ErrorKind;
use std::num::NonZeroUsize;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::channel;
use std::thread;
use std::time::{Duration, Instant};

use git_fixture::{Sandbox, contents, root, write};
use pirap_application::ports::{CommitPage, GitError, GitReader, StoreError, Workspaces};
use pirap_domain::env_file::MAX_IMPORT_BYTES;
use pirap_domain::{BranchKey, BranchName, CommitId, CommitInfo, DocPath, RefLabel, WorkspaceRoot};
use pirap_store::FolderWorkspaces;
use pirap_store::git::RepositoryReader;

const IGNORE_LINES: [&str; 2] = ["pirap/**/*.secret", "pirap/history/"];

fn ignore_lines() -> BTreeSet<String> {
    IGNORE_LINES.map(str::to_owned).into()
}

fn reader(folder: &Path) -> RepositoryReader {
    RepositoryReader::new(&root(folder), ignore_lines)
}

fn count(limit: usize) -> NonZeroUsize {
    NonZeroUsize::new(limit).unwrap()
}

fn named(name: &str) -> BranchKey {
    BranchKey::Named(BranchName::parse(name).unwrap())
}

fn commit(id: &str) -> CommitId {
    CommitId::parse(id).unwrap()
}

fn pages(reader: &RepositoryReader, limit: usize) -> Vec<CommitPage> {
    let mut pages = Vec::new();
    let mut skip = 0;
    loop {
        let page = reader.commits(skip, count(limit)).unwrap();
        skip += page.commits.len();
        let has_more = page.has_more;
        pages.push(page);
        if !has_more {
            return pages;
        }
    }
}

fn all_commits(reader: &RepositoryReader, limit: usize) -> Vec<CommitInfo> {
    pages(reader, limit)
        .into_iter()
        .flat_map(|page| page.commits)
        .collect()
}

fn as_git_prints(commits: &[CommitInfo]) -> Vec<String> {
    commits
        .iter()
        .map(|commit| {
            let parents: Vec<&str> = commit.parents.iter().map(CommitId::as_str).collect();
            format!(
                "{}|{}|{}|{}|{}",
                commit.id,
                parents.join(" "),
                commit.author,
                commit.committed_at.as_millis() / 1000,
                commit.summary
            )
        })
        .collect()
}

fn git_log(sandbox: &Sandbox, folder: &Path) -> Vec<String> {
    let format = "--format=%H|%P|%an|%ct|%s";
    sandbox
        .git(folder, &["log", "--topo-order", "--all", format])
        .lines()
        .map(str::to_owned)
        .collect()
}

fn assert_same_as_git(sandbox: &Sandbox, folder: &Path) -> Vec<CommitInfo> {
    let before = contents(&sandbox.path());
    let reader = reader(folder);
    reader.head().unwrap();
    reader.branches().unwrap();
    reader.has_uncommitted_ignore_line().unwrap();
    let commits = all_commits(&reader, 3);
    assert_eq!(contents(&sandbox.path()), before);
    assert_eq!(as_git_prints(&commits), git_log(sandbox, folder));
    commits
}

fn sandbox_with_merges_and_roots() -> (Sandbox, PathBuf) {
    let (sandbox, repo) = Sandbox::with_repository();
    sandbox.commit(&repo, "first");
    sandbox.git(&repo, &["switch", "--quiet", "--create", "feat/a"]);
    write(&repo.join("a.txt"), "a");
    sandbox.commit(&repo, "on a");
    sandbox.git(&repo, &["switch", "--quiet", "--create", "feat/b", "main"]);
    write(&repo.join("b.txt"), "b");
    sandbox.commit(&repo, "on b\n\nwith a body");
    sandbox.git(&repo, &["switch", "--quiet", "main"]);
    write(&repo.join("m.txt"), "m");
    sandbox.commit(&repo, "on main");
    sandbox.merge(&repo, &["feat/a", "feat/b"]);
    sandbox.git(&repo, &["switch", "--quiet", "--orphan", "pages"]);
    write(&repo.join("index.html"), "x");
    sandbox.commit(&repo, "second root");
    sandbox.git(&repo, &["switch", "--quiet", "--orphan", "third"]);
    sandbox.commit(&repo, "third root");
    sandbox.git(&repo, &["switch", "--quiet", "main"]);
    sandbox.merge(&repo, &["third"]);
    (sandbox, repo)
}

#[test]
fn merges_and_several_roots_are_in_the_order_of_git() {
    let (sandbox, repo) = sandbox_with_merges_and_roots();
    let commits = assert_same_as_git(&sandbox, &repo);
    assert_eq!(commits.len(), 8);
    assert!(commits.iter().any(|commit| commit.parents.len() == 3));
    let roots = commits.iter().filter(|commit| commit.parents.is_empty());
    assert_eq!(roots.count(), 3);

    sandbox.git(&repo, &["gc", "--quiet"]);
    sandbox.git(&repo, &["commit-graph", "write", "--reachable"]);
    assert_same_as_git(&sandbox, &repo);
}

#[test]
fn every_ref_is_a_start_and_known_refs_have_labels() {
    let (sandbox, repo) = Sandbox::with_repository();
    let first = sandbox.commit(&repo, "first");
    let tip = sandbox.commit(&repo, "tip");
    sandbox.git(&repo, &["tag", "v1", &first]);
    sandbox.git(&repo, &["tag", "--annotate", "--message=x", "v2", &first]);
    let blob = sandbox.git(&repo, &["hash-object", "-w", "/dev/null"]);
    sandbox.git(&repo, &["tag", "a-blob", blob.trim()]);
    sandbox.git(
        &repo,
        &["update-ref", "refs/remotes/origin/main", first.trim()],
    );
    sandbox.git(
        &repo,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
        ],
    );
    write(&repo.join("note.txt"), "stashed");
    sandbox.git(&repo, &["stash", "--include-untracked", "--quiet"]);
    sandbox.git(&repo, &["notes", "add", "--message=note", &first]);

    let commits = assert_same_as_git(&sandbox, &repo);
    let labels = |id: &str| {
        let wanted = commit(id);
        let found = commits.iter().find(|commit| commit.id == wanted);
        found.unwrap().refs.clone()
    };
    assert_eq!(
        labels(&first),
        [
            RefLabel::Remote(BranchName::parse("origin/main").unwrap()),
            RefLabel::Tag("v1".to_owned()),
            RefLabel::Tag("v2".to_owned()),
        ]
    );
    assert_eq!(
        labels(&tip),
        [
            RefLabel::Head,
            RefLabel::Branch(BranchName::parse("main").unwrap())
        ]
    );
    let branches = reader(&repo).branches().unwrap();
    assert_eq!(branches.len(), 1);
    assert_eq!(branches[0].name.as_str(), "main");
    assert_eq!(branches[0].tip, commit(&tip));
}

#[test]
fn commits_of_the_same_second_keep_the_order_of_git() {
    let (sandbox, repo) = Sandbox::with_repository();
    sandbox.commit(&repo, "base");
    for name in ["z", "a", "m/x", "m.y"] {
        sandbox.git(&repo, &["switch", "--quiet", "--create", name, "main"]);
        write(&repo.join("file.txt"), name);
        sandbox.commit_in_the_same_second(&repo, name);
    }
    assert_same_as_git(&sandbox, &repo);
}

#[test]
fn a_detached_head_is_named_by_its_commit_and_is_in_the_graph() {
    let (sandbox, repo) = Sandbox::with_repository();
    sandbox.commit(&repo, "first");
    sandbox.git(&repo, &["switch", "--quiet", "--detach"]);
    let loose = sandbox.commit(&repo, "on no branch");
    let head = reader(&repo).head().unwrap();
    assert_eq!(head.branch, BranchKey::Detached(commit(&loose)));
    assert_eq!(head.commit, Some(commit(&loose)));
    let commits = assert_same_as_git(&sandbox, &repo);
    assert_eq!(commits[0].id, commit(&loose));
    assert_eq!(commits[0].refs, [RefLabel::Head]);
}

#[test]
fn a_worktree_has_its_own_head_and_sees_the_others() {
    let (sandbox, repo) = Sandbox::with_repository();
    sandbox.commit(&repo, "first");
    let linked = sandbox.path().join("linked");
    let other = sandbox.path().join("other");
    let place = |folder: &Path| folder.to_str().unwrap().to_owned();
    sandbox.git(
        &repo,
        &["worktree", "add", "--quiet", "-b", "side", &place(&linked)],
    );
    sandbox.git(
        &repo,
        &["worktree", "add", "--quiet", "--detach", &place(&other)],
    );
    sandbox.commit(&linked, "in the linked worktree");
    let loose = sandbox.commit(&other, "detached in the other worktree");
    for (folder, branch) in [
        (&repo, named("main")),
        (&linked, named("side")),
        (&other, BranchKey::Detached(commit(&loose))),
    ] {
        assert_eq!(reader(folder).head().unwrap().branch, branch);
        let commits = assert_same_as_git(&sandbox, folder);
        assert_eq!(commits.len(), 3);
    }
}

#[test]
fn a_workspace_inside_a_larger_repository_uses_it() {
    let (sandbox, repo) = Sandbox::with_repository();
    let service = repo.join("services/ร้าน ค้า");
    write(&service.join("main.rs"), "");
    sandbox.commit(&repo, "first");
    assert_eq!(reader(&service).head().unwrap().branch, named("main"));
    assert_eq!(assert_same_as_git(&sandbox, &service).len(), 1);
}

#[test]
fn a_folder_without_git_is_empty_until_git_arrives() {
    let sandbox = Sandbox::new();
    let folder = sandbox.path();
    let reader = reader(&folder);
    assert_eq!(reader.head().unwrap().branch, BranchKey::NoGit);
    assert_eq!(reader.head().unwrap().commit, None);
    assert_eq!(reader.branches().unwrap(), []);
    assert_eq!(
        reader.commits(0, count(200)).unwrap(),
        CommitPage::default()
    );
    assert!(!reader.has_uncommitted_ignore_line().unwrap());

    sandbox.git(&folder, &["init", "--quiet", "--initial-branch=trunk"]);
    assert_eq!(reader.head().unwrap().branch, named("trunk"));
}

#[test]
fn an_empty_repository_has_a_branch_and_no_commit() {
    let (sandbox, repo) = Sandbox::with_repository();
    let before = contents(&sandbox.path());
    let reader = reader(&repo);
    let head = reader.head().unwrap();
    assert_eq!(head.branch, named("main"));
    assert_eq!(head.commit, None);
    assert_eq!(reader.branches().unwrap(), []);
    assert_eq!(
        reader.commits(0, count(200)).unwrap(),
        CommitPage::default()
    );
    assert_eq!(contents(&sandbox.path()), before);
}

#[test]
fn a_broken_repository_is_an_error_and_not_a_missing_one() {
    let sandbox = Sandbox::new();
    write(&sandbox.path().join(".git"), "gitdir: /nowhere/at/all\n");
    let answer = reader(&sandbox.path()).head();
    assert!(matches!(answer, Err(GitError::Unreadable(_))), "{answer:?}");
}

#[test]
fn a_shallow_clone_and_a_replaced_commit_read_like_git() {
    let (sandbox, repo) = Sandbox::with_repository();
    for message in ["one", "two", "three", "four"] {
        sandbox.commit(&repo, message);
    }
    let source = format!("file://{}", repo.display());
    let clone = sandbox.path().join("clone");
    sandbox.git(
        &sandbox.path(),
        &["clone", "--quiet", "--depth=2", &source, "clone"],
    );
    let reader = reader(&clone);
    assert_eq!(all_commits(&reader, 200).len(), 2);
    assert_same_as_git(&sandbox, &clone);
    sandbox.git(&clone, &["fetch", "--quiet", "--unshallow"]);
    assert_eq!(
        as_git_prints(&all_commits(&reader, 200)),
        git_log(&sandbox, &clone)
    );

    sandbox.git(&repo, &["replace", "--graft", "HEAD", "HEAD~2"]);
    assert_same_as_git(&sandbox, &repo);
}

#[test]
fn a_repository_with_sha_256_ids_reads_like_git() {
    let sandbox = Sandbox::new();
    let folder = sandbox.path();
    sandbox.git(&folder, &["init", "--quiet", "--object-format=sha256"]);
    sandbox.commit(&folder, "first");
    sandbox.commit(&folder, "second");
    let commits = assert_same_as_git(&sandbox, &folder);
    assert_eq!(commits[0].id.as_str().len(), 64);
}

#[test]
fn pages_stay_on_one_picture_until_the_first_page_is_asked_again() {
    let (sandbox, repo) = Sandbox::with_repository();
    for number in 0..6 {
        sandbox.commit(&repo, &format!("commit {number}"));
    }
    let reader = reader(&repo);
    let expected = git_log(&sandbox, &repo);
    let mut shown = reader.commits(0, count(4)).unwrap().commits;
    sandbox.commit(&repo, "landed between two pages");
    let rest = reader.commits(4, count(4)).unwrap();
    assert!(!rest.has_more);
    shown.extend(rest.commits);
    assert_eq!(as_git_prints(&shown), expected);
    assert_eq!(
        as_git_prints(&all_commits(&reader, 4)),
        git_log(&sandbox, &repo)
    );
}

#[test]
fn the_line_of_pirap_in_gitignore_counts_until_it_is_committed() {
    let (sandbox, repo) = Sandbox::with_repository();
    let ignore = repo.join(".gitignore");
    write(&ignore, "target/\r\n");
    let reader = reader(&repo);
    let is_uncommitted = || reader.has_uncommitted_ignore_line().unwrap();
    assert!(!is_uncommitted());
    write(&ignore, "target/\r\npirap/history/\r\n");
    assert!(is_uncommitted());
    sandbox.git(&repo, &["add", ".gitignore"]);
    assert!(is_uncommitted());
    sandbox.commit(&repo, "ignore");
    assert!(!is_uncommitted());
    write(&ignore, "target/\r\npirap/history/\r\nmine/\r\n");
    assert!(!is_uncommitted());

    let service = repo.join("services/shop");
    write(&service.join(".gitignore"), "pirap/**/*.secret\n");
    assert!(!is_uncommitted());
    let inner = RepositoryReader::new(&root(&service), ignore_lines);
    assert!(inner.has_uncommitted_ignore_line().unwrap());
}

fn uncommitted_ignore_line(folder: &Path) -> Result<bool, GitError> {
    let reader = reader(folder);
    let (answered, answer) = channel();
    thread::spawn(move || answered.send(reader.has_uncommitted_ignore_line()));
    answer
        .recv_timeout(Duration::from_secs(10))
        .expect("the look at .gitignore ends")
}

#[test]
fn a_gitignore_that_is_a_link_is_never_followed() {
    let (sandbox, repo) = Sandbox::with_repository();
    let outside = sandbox.path().join("outside");
    write(&outside, "pirap/history/\n");
    let ignore = repo.join(".gitignore");
    symlink(&outside, &ignore).unwrap();
    assert_eq!(uncommitted_ignore_line(&repo), Ok(false));
    fs::remove_file(&outside).unwrap();
    let pipe = Command::new("mkfifo").arg(&outside).status().unwrap();
    assert!(pipe.success());
    assert_eq!(uncommitted_ignore_line(&repo), Ok(false));

    let shop = repo.join("shop");
    write(&shop.join(".gitignore"), "pirap/history/\n");
    assert_eq!(uncommitted_ignore_line(&shop), Ok(true));
}

#[test]
fn a_gitignore_over_the_limit_is_refused() {
    let (_sandbox, repo) = Sandbox::with_repository();
    let ignore = repo.join(".gitignore");
    write(&ignore, "pirap/history/\n");
    let file = fs::OpenOptions::new().append(true).open(&ignore).unwrap();
    let limit = u64::try_from(MAX_IMPORT_BYTES).unwrap();
    file.set_len(limit).unwrap();
    assert_eq!(uncommitted_ignore_line(&repo), Ok(true));
    file.set_len(limit + 1).unwrap();
    let text = "a .gitignore cannot be read".to_owned();
    let refused = Err(GitError::Unreadable(text));
    assert_eq!(uncommitted_ignore_line(&repo), refused);
}

#[test]
fn nothing_that_the_repository_configures_is_run() {
    let (sandbox, repo) = Sandbox::with_repository();
    let marker = sandbox.path().join("was-run");
    let touch = format!("touch '{}'", marker.display());
    write(&repo.join(".gitattributes"), "* filter=evil diff=evil\n");
    write(&repo.join(".gitignore"), "pirap/history/\n");
    sandbox.commit(&repo, "first");
    for key in [
        "core.fsmonitor",
        "core.sshCommand",
        "core.pager",
        "credential.helper",
        "filter.evil.clean",
        "filter.evil.smudge",
        "filter.evil.process",
        "diff.evil.textconv",
    ] {
        sandbox.git(&repo, &["config", key, &touch]);
    }
    for hook in [
        "post-checkout",
        "post-index-change",
        "reference-transaction",
    ] {
        let script = repo.join(".git/hooks").join(hook);
        write(&script, &format!("#!/bin/sh\n{touch}\n"));
        let mut permissions = fs::metadata(&script).unwrap().permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o755);
        fs::set_permissions(&script, permissions).unwrap();
    }
    let before = contents(&sandbox.path());
    let reader = reader(&repo);
    reader.head().unwrap();
    reader.branches().unwrap();
    reader.has_uncommitted_ignore_line().unwrap();
    assert_eq!(reader.commits(0, count(200)).unwrap().commits.len(), 1);
    assert_eq!(contents(&sandbox.path()), before);
    assert!(!marker.exists());
}

fn import(sandbox: &Sandbox, repo: &Path, seed: u64, total: usize) {
    let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    let mut roll = |limit: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        usize::try_from(state % 1_000_003).unwrap() % limit
    };
    let mut stream = String::new();
    let mut has_child = vec![false; total + 1];
    for mark in 1..=total {
        let is_root = mark == 1 || roll(200) == 0;
        let time = git_fixture::FIRST_COMMIT_AT as usize + mark * 30 - roll(120);
        let message = format!("commit {mark}");
        writeln!(stream, "commit refs/import/tmp\nmark :{mark}").unwrap();
        writeln!(stream, "committer Bot <bot@example.test> {time} +0000").unwrap();
        writeln!(stream, "data {}\n{message}", message.len()).unwrap();
        if is_root {
            writeln!(stream).unwrap();
            writeln!(stream, "reset refs/import/tmp").unwrap();
            continue;
        }
        let mut parents = vec![mark - 1 - roll((mark - 1).min(6))];
        if roll(5) == 0 {
            parents.push(mark - 1 - roll((mark - 1).min(40)));
        }
        parents.dedup();
        for (index, parent) in parents.iter().enumerate() {
            let word = if index == 0 { "from" } else { "merge" };
            writeln!(stream, "{word} :{parent}").unwrap();
            has_child[*parent] = true;
        }
        writeln!(stream, "\nreset refs/import/tmp").unwrap();
    }
    for mark in (1..=total).filter(|mark| !has_child[*mark]) {
        let branch = roll(1_000_000);
        writeln!(
            stream,
            "reset refs/heads/b{branch:06}-{mark}\nfrom :{mark}\n"
        )
        .unwrap();
    }
    writeln!(stream, "reset refs/heads/main\nfrom :{total}\n").unwrap();
    sandbox.git_with_input(
        repo,
        &["fast-import", "--quiet", "--force"],
        stream.as_bytes(),
    );
}

#[test]
fn generated_histories_are_in_the_order_of_git() {
    for seed in 1..=12 {
        let (sandbox, repo) = Sandbox::with_repository();
        import(&sandbox, &repo, seed, 300);
        let commits = assert_same_as_git(&sandbox, &repo);
        assert_eq!(commits.len(), 300, "seed {seed}");
    }
}

#[test]
fn ten_thousand_commits_open_in_time_and_go_on_from_there() {
    let (sandbox, repo) = Sandbox::with_repository();
    import(&sandbox, &repo, 7, 10_000);
    let before = contents(&sandbox.path());
    let reader = reader(&repo);

    let started = Instant::now();
    let first = reader.commits(0, count(200)).unwrap();
    let first_took = started.elapsed();
    assert_eq!(first.commits.len(), 200);
    assert!(first.has_more);

    let started = Instant::now();
    let second = reader.commits(200, count(200)).unwrap();
    let second_took = started.elapsed();
    println!("first page {first_took:?}, second page {second_took:?}");
    let limit = Duration::from_secs(if cfg!(debug_assertions) { 5 } else { 1 });
    assert!(first_took < limit, "{first_took:?}");
    assert!(second_took * 2 < first_took, "{second_took:?}");

    let mut shown = first.commits;
    shown.extend(second.commits);
    let mut has_more = second.has_more;
    while has_more {
        let page = reader.commits(shown.len(), count(200)).unwrap();
        shown.extend(page.commits);
        has_more = page.has_more;
    }
    assert_eq!(contents(&sandbox.path()), before);
    assert_eq!(as_git_prints(&shown), git_log(&sandbox, &repo));
    assert_eq!(shown.len(), 10_000);
}

#[test]
fn a_document_is_looked_up_on_the_other_local_branches_only() {
    let (sandbox, repo) = Sandbox::with_repository();
    let shop = repo.join("services/ร้าน");
    let dev: DocPath = "environments/dev.yaml".parse().unwrap();
    let file = shop.join("pirap/environments/dev.yaml");
    std::fs::create_dir_all(&shop).unwrap();
    let is_elsewhere = || reader(&shop).is_on_another_branch(&dev).unwrap();
    assert!(!is_elsewhere(), "there is no commit yet");
    write(&file, "a");
    sandbox.commit(&repo, "with a document");
    assert!(!is_elsewhere(), "only this branch has it");
    sandbox.git(&repo, &["tag", "v1"]);
    sandbox.git(&repo, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    assert!(!is_elsewhere(), "a tag or a remote branch does not count");
    sandbox.git(&repo, &["switch", "--quiet", "--create", "feat/a"]);
    assert!(is_elsewhere());
    std::fs::remove_file(&file).unwrap();
    sandbox.commit(&repo, "gone here");
    assert!(is_elsewhere());
    sandbox.git(&repo, &["switch", "--quiet", "main"]);
    assert!(!is_elsewhere(), "the other branch deleted it");
    sandbox.git(&repo, &["switch", "--quiet", "--detach"]);
    assert!(is_elsewhere(), "main is another branch now");

    let alone = Sandbox::new();
    assert_eq!(reader(&alone.path()).is_on_another_branch(&dev), Ok(false));
}

#[test]
fn a_branch_that_cannot_be_read_is_an_error_and_not_a_no() {
    let dev: DocPath = "environments/dev.yaml".parse().unwrap();
    let nobody = "1".repeat(40);
    for damage in ["", "0000", "ref: refs/heads/gone\n", &nobody] {
        let (sandbox, repo) = Sandbox::with_repository();
        write(&repo.join("pirap/environments/dev.yaml"), "a");
        sandbox.commit(&repo, "with a document");
        sandbox.git(&repo, &["switch", "--quiet", "--create", "other"]);
        let heads = repo.join(".git/refs/heads");
        write(&heads.join(".DS_Store"), "not a branch");
        assert_eq!(reader(&repo).is_on_another_branch(&dev), Ok(true));
        write(&heads.join("main"), damage);
        assert_eq!(
            reader(&repo).is_on_another_branch(&dev),
            Err(GitError::Unreadable(
                "its branches or tags are damaged".to_owned()
            )),
            "{damage:?}"
        );
    }
}

const NAMES_OF_ONE_FOLDER: [(&str, &str); 3] = [
    ("caf\u{e9}", "cafe\u{301}"),
    ("cafe\u{301}", "caf\u{e9}"),
    ("Shop", "shop"),
];

fn shop_that_git_spells_as(committed: &str, on_disk: &str) -> (Sandbox, PathBuf, RepositoryReader) {
    let (sandbox, repo) = Sandbox::with_repository();
    sandbox.git(&repo, &["config", "core.precomposeunicode", "false"]);
    let shop = repo.join(committed);
    write(&shop.join("pirap/environments/dev.yaml"), "a");
    write(&shop.join(".gitignore"), "pirap/history/\n");
    sandbox.commit(&repo, "with a document");
    fs::rename(shop, repo.join("moving")).unwrap();
    fs::rename(repo.join("moving"), repo.join(on_disk)).unwrap();
    let reader = reader(&repo.join(on_disk));
    (sandbox, repo, reader)
}

#[test]
fn a_document_is_found_under_every_spelling_that_macos_takes_for_it() {
    let dev: DocPath = "environments/dev.yaml".parse().unwrap();
    let absent: DocPath = "environments/staging.yaml".parse().unwrap();
    for (committed, on_disk) in NAMES_OF_ONE_FOLDER {
        let (sandbox, repo, shop) = shop_that_git_spells_as(committed, on_disk);
        assert_eq!(shop.is_on_another_branch(&dev), Ok(false), "{on_disk:?}");
        sandbox.git(&repo, &["switch", "--quiet", "--create", "other"]);
        assert_eq!(shop.is_on_another_branch(&dev), Ok(true), "{on_disk:?}");
        assert_eq!(shop.is_on_another_branch(&absent), Ok(false));
    }
}

#[test]
fn a_committed_ignore_line_is_found_under_every_spelling_of_its_folder() {
    for (committed, on_disk) in NAMES_OF_ONE_FOLDER {
        let (_sandbox, _repo, shop) = shop_that_git_spells_as(committed, on_disk);
        assert_eq!(shop.has_uncommitted_ignore_line(), Ok(false), "{on_disk:?}");
    }
}

#[test]
fn an_error_never_quotes_what_the_repository_says() {
    let line = "url = https://me:hunter2@example.com/shop.git";
    for (file, text) in [
        (
            "config",
            format!("[remote \"origin\"]\n\t{line}\n[broken\n"),
        ),
        (
            "config",
            format!("[core]\n\trepositoryformatversion = {line}\n"),
        ),
        ("HEAD", format!("ref: refs/heads/{line}\n")),
        ("packed-refs", format!("{line}\n")),
    ] {
        let (_sandbox, repo) = Sandbox::with_repository();
        fs::write(repo.join(".git").join(file), text).unwrap();
        let reader = reader(&repo);
        for answer in [
            reader.head().map(|_| ()),
            reader.branches().map(|_| ()),
            reader.commits(0, count(1)).map(|_| ()),
        ] {
            let told = format!("{answer:?}");
            assert!(!told.contains("hunter2"), "{file}: {told}");
        }
    }
}

#[test]
fn a_repository_with_reftables_is_named_as_such() {
    let sandbox = Sandbox::new();
    let repo = sandbox.path().join("shop");
    fs::create_dir(&repo).unwrap();
    let init = ["init", "--quiet", "--ref-format=reftable", "-b", "main"];
    sandbox.git(&repo, &init);
    let text = "it keeps its branches in the reftable format";
    let expected = GitError::Unreadable(text.to_owned());
    assert_eq!(reader(&repo).head(), Err(expected.clone()));
    assert_eq!(reader(&repo).commits(0, count(1)), Err(expected));
    let inspected = FolderWorkspaces::default().inspect(&WorkspaceRoot::new(&repo).unwrap());
    assert_eq!(
        inspected,
        Err(StoreError::Io {
            path: repo.join(".git"),
            kind: ErrorKind::Unsupported
        })
    );
}

#[test]
fn a_branch_that_repeats_one_folder_at_every_level_is_looked_at_quickly() {
    let (sandbox, repo) = Sandbox::with_repository();
    sandbox.git(
        &repo,
        &["commit", "--quiet", "--allow-empty", "-m", "first"],
    );
    let object = |args: &[&str], input: &str| {
        let id = sandbox.git_with_input(&repo, args, input.as_bytes());
        String::from_utf8(id).unwrap().trim().to_owned()
    };
    let text = object(&["hash-object", "-w", "--stdin"], "pirap: 1\n");
    let mut tree = object(&["mktree"], &format!("100644 blob {text}\tcreate.yaml\n"));
    let spellings = ["aaa", "aaA", "aAa", "aAA", "Aaa", "AaA", "AAa", "AAA"];
    for _ in 0..40 {
        let same = spellings.map(|name| format!("040000 tree {tree}\t{name}\n"));
        tree = object(&["mktree"], &same.concat());
    }
    for name in ["orders", "collections", "pirap"] {
        tree = object(&["mktree"], &format!("040000 tree {tree}\t{name}\n"));
    }
    let commit = object(&["commit-tree", &tree, "-m", "deep"], "");
    sandbox.git(&repo, &["branch", "hostile", &commit]);

    let document = |file: &str| -> DocPath {
        let folders = "aaa/".repeat(40);
        format!("collections/orders/{folders}{file}")
            .parse()
            .unwrap()
    };
    let asked = [document("create.yaml"), document("gone.yaml")];
    let found = reader(&repo).on_other_branches(&asked).unwrap();
    assert_eq!(found, BTreeSet::from([asked[0].clone()]));
    assert_eq!(reader(&repo).is_on_another_branch(&asked[1]), Ok(false));
}
