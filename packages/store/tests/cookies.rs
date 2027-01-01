#![expect(clippy::unwrap_used, reason = "a failed step of a test should stop it")]

mod files;

use std::fs;
use std::num::NonZeroU32;
use std::thread;

use files::{git, mode, new_repository, open, snapshot, temporary, write};
use pirap_application::ports::{DocumentStore, NotPrivate, StoreError};
use pirap_domain::{Address, Cookies, DocPath, FormatVersion, Timestamp};

const FILE: &str = "pirap/cookies.secret";

fn take(documents: &dyn DocumentStore, text: &str) -> Result<Cookies, StoreError> {
    let from = Address::of("https://api.shop.test/a/b").unwrap();
    let now = Timestamp::from_millis(1_000);
    documents.change_cookies(&|cookies| cookies.take(text, &from, now).unwrap())
}

#[test]
fn cookies_come_back_in_another_window_with_everything_the_server_said() {
    let folder = temporary();
    let (one, two) = (open(folder.path()), open(folder.path()));
    assert_eq!(one.documents.load_cookies(), Ok(Cookies::default()));
    assert!(!folder.path().join(FILE).exists());
    take(
        &one.documents,
        "a=: 'x' # y; Secure; HttpOnly; SameSite=Lax; Path=/",
    )
    .unwrap();
    take(&one.documents, "b=007; Domain=shop.test; Max-Age=60").unwrap();
    let all = take(&two.documents, "alone").unwrap();
    assert_eq!(all.iter().count(), 3);
    assert_eq!(one.documents.load_cookies(), Ok(all));
    assert_eq!(mode(&folder.path().join(FILE)), 0o600);
    two.documents
        .change_cookies(&|cookies| *cookies = Cookies::default())
        .unwrap();
    assert!(!folder.path().join(FILE).exists());
}

#[test]
fn windows_that_get_cookies_at_once_lose_none() {
    const COOKIES: usize = 20;
    let folder = temporary();
    thread::scope(|scope| {
        for window in 0..4 {
            let documents = open(folder.path()).documents;
            scope.spawn(move || {
                for number in 0..COOKIES {
                    take(&documents, &format!("c{window}-{number}=1")).unwrap();
                }
            });
        }
    });
    let cookies = open(folder.path()).documents.load_cookies().unwrap();
    assert_eq!(cookies.iter().count(), 4 * COOKIES);
}

#[test]
fn broken_cookies_are_kept_aside_when_a_new_one_comes() {
    let folder = temporary();
    let documents = open(folder.path()).documents;
    write(&folder.path().join(FILE), "cookies: [hunter2");
    let error = documents.load_cookies().unwrap_err();
    assert!(matches!(error, StoreError::Parse { .. }));
    assert!(!format!("{error:?} {error}").contains("hunter2"));
    let written = take(&documents, "a=1").unwrap();
    assert_eq!(documents.load_cookies(), Ok(written));
    let aside = folder.path().join("pirap/cookies.unreadable-1.secret");
    assert_eq!(fs::read_to_string(aside).unwrap(), "cookies: [hunter2");
}

#[test]
fn cookies_that_break_twice_keep_both_old_texts() {
    let folder = temporary();
    let documents = open(folder.path()).documents;
    let broken = ["cookies: [first", "cookies: [second"];
    for text in broken {
        write(&folder.path().join(FILE), text);
        take(&documents, "a=1").unwrap();
    }
    let files = fs::read_dir(folder.path().join("pirap")).unwrap();
    let texts: Vec<String> = files
        .filter_map(|file| fs::read_to_string(file.unwrap().path()).ok())
        .collect();
    for text in broken {
        assert!(texts.iter().any(|kept| kept == text), "{text} is lost");
    }
}

#[test]
fn cookies_in_a_newer_format_keep_every_byte() {
    let folder = temporary();
    let documents = open(folder.path()).documents;
    take(&documents, "a=1").unwrap();
    write(
        &folder.path().join(FILE),
        "pirap: 9\ncookies: {a: 1}\n# end",
    );
    let before = snapshot(folder.path());
    let newer = StoreError::NewerFormat {
        file: "cookies.secret".to_owned(),
        needed: FormatVersion::new(NonZeroU32::new(9).unwrap()),
    };
    assert_eq!(documents.load_cookies(), Err(newer.clone()));
    assert_eq!(take(&documents, "a=1"), Err(newer));
    assert_eq!(snapshot(folder.path()), before);
}

#[test]
fn cookies_never_go_to_a_file_that_git_takes() {
    let folder = temporary();
    new_repository(folder.path());
    let documents = open(folder.path()).documents;
    take(&documents, "a=hunter2").unwrap();
    git(folder.path(), &["add", "--all"]);
    assert!(!git(folder.path(), &["ls-files"]).contains("cookies"));
    fs::remove_file(folder.path().join(FILE)).unwrap();
    write(&folder.path().join(FILE), "");
    git(folder.path(), &["add", "--force", FILE]);
    let refused = StoreError::NotPrivate {
        file: FILE.to_owned(),
        reason: NotPrivate::TrackedByGit,
    };
    assert_eq!(take(&documents, "a=hunter2"), Err(refused));
}

#[test]
fn a_private_cookie_of_a_script_is_still_private_in_another_window() {
    let folder = temporary();
    let (one, two) = (open(folder.path()), open(folder.path()));
    let from = Address::of("https://api.shop.test/").unwrap();
    let now = Timestamp::from_millis(1_000);
    let orders: DocPath = "collections/orders/collection.yaml".parse().unwrap();
    take(&one.documents, "server=1").unwrap();
    let put = |cookies: &mut Cookies| {
        let taken = cookies.take_private("copy=2", &from, now, &orders);
        taken.unwrap();
    };
    one.documents.change_cookies(&put).unwrap();
    let read = two.documents.load_cookies().unwrap();
    let marks = read.iter().map(|one| one.private_to_scripts_of.clone());
    assert_eq!(marks.collect::<Vec<_>>(), [None, Some(orders.clone())]);
}
