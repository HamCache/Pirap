use std::ffi::OsStr;
use std::hash::{BuildHasher as _, RandomState};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use objc2::runtime::ProtocolObject;
use objc2_app_kit::{NSPasteboard, NSPasteboardContentsOptions, NSPasteboardItem, NSWorkspace};
use objc2_foundation::{NSArray, NSString};
use pirap_application::ports::{
    BrowserError, BrowserOpener, Clock, EditorError, EditorOpener, IdSource, Randomness,
    SecretClipboard,
};
use pirap_domain::{EntryId, SecretValue, Timestamp, WorkspaceRoot};

pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Timestamp {
        let since = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        Timestamp::from_millis(i64::try_from(since.as_millis()).unwrap_or(i64::MAX))
    }
}

const RANDOM_BITS: u32 = 80;

pub struct RandomIds(Mutex<u128>);

impl Default for RandomIds {
    fn default() -> Self {
        Self(Mutex::new(0))
    }
}

fn random_bits() -> u128 {
    let part = |salt: u8| u128::from(RandomState::new().hash_one(salt));
    (part(0) << 64 | part(1)) & ((1 << (RANDOM_BITS - 1)) - 1)
}

impl IdSource for RandomIds {
    fn next_id(&self, now: Timestamp) -> EntryId {
        let millis = u128::from(now.as_millis().max(0).unsigned_abs());
        let mut last = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let next = (millis << RANDOM_BITS | random_bits()).max(*last + 1);
        *last = next;
        EntryId::new(next)
    }
}

pub struct SystemRandomness;

impl Randomness for SystemRandomness {
    fn bytes(&self) -> [u8; 32] {
        let mut bytes = [0; 32];
        getrandom::fill(&mut bytes).expect("macOS always has random bytes");
        bytes
    }
}

pub fn licences_beside(program: &Path) -> Option<PathBuf> {
    let program = program.canonicalize().ok()?;
    let contents = program.parent()?.parent()?;
    let file = contents.join("Resources/THIRD-PARTY-LICENSES.txt");
    file.is_file().then_some(file)
}

const TEXT: &str = "public.utf8-plain-text";
const CONCEALED: &str = "org.nspasteboard.ConcealedType";

pub fn wants_less_motion() -> bool {
    NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}

pub struct MacClipboard;

impl SecretClipboard for MacClipboard {
    fn put(&self, secret: &SecretValue) -> bool {
        put_on(&NSPasteboard::generalPasteboard(), secret)
    }
}

fn put_on(board: &NSPasteboard, secret: &SecretValue) -> bool {
    let item = NSPasteboardItem::new();
    let is_ready = [(secret.expose(), TEXT), ("", CONCEALED)]
        .into_iter()
        .all(|(text, kind)| {
            item.setString_forType(&NSString::from_str(text), &NSString::from_str(kind))
        });
    board.prepareForNewContentsWithOptions(NSPasteboardContentsOptions::CurrentHostOnly);
    is_ready
        && board.writeObjects(&NSArray::from_retained_slice(&[
            ProtocolObject::from_retained(item),
        ]))
}

const OPEN: &str = "/usr/bin/open";

fn run(open: &Path, arguments: impl IntoIterator<Item = impl AsRef<OsStr>>) -> io::Result<bool> {
    let status = Command::new(open)
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    Ok(status.success())
}

pub struct DefaultBrowser {
    open: PathBuf,
}

impl DefaultBrowser {
    const OPENED: [&str; 3] = ["https://", "http://", "mailto:"];

    pub fn opened_by(open: impl Into<PathBuf>) -> Self {
        Self { open: open.into() }
    }
}

fn has_start(address: &str, start: &str) -> bool {
    let found = address.get(..start.len());
    found.is_some_and(|found| found.eq_ignore_ascii_case(start))
}

impl Default for DefaultBrowser {
    fn default() -> Self {
        Self::opened_by(OPEN)
    }
}

impl BrowserOpener for DefaultBrowser {
    fn open_page(&self, address: &str) -> Result<(), BrowserError> {
        if !Self::OPENED.iter().any(|start| has_start(address, start)) {
            return Err(BrowserError(ErrorKind::InvalidInput));
        }
        match run(&self.open, [address]) {
            Ok(true) => Ok(()),
            Ok(false) => Err(BrowserError(ErrorKind::Other)),
            Err(error) => Err(BrowserError(error.kind())),
        }
    }
}

pub struct VsCode {
    open: PathBuf,
}

impl VsCode {
    const BUNDLE: &str = "com.microsoft.VSCode";

    pub fn opened_by(open: impl Into<PathBuf>) -> Self {
        Self { open: open.into() }
    }
}

impl Default for VsCode {
    fn default() -> Self {
        Self::opened_by(OPEN)
    }
}

impl EditorOpener for VsCode {
    fn open_folder(&self, root: &WorkspaceRoot) -> Result<(), EditorError> {
        if !root.as_path().is_dir() {
            return Err(EditorError::DidNotStart(ErrorKind::NotFound));
        }
        let arguments = ["-b".as_ref(), Self::BUNDLE.as_ref(), root.as_path()];
        match run(&self.open, arguments) {
            Ok(true) => Ok(()),
            Ok(false) => Err(EditorError::NotInstalled),
            Err(error) => Err(EditorError::DidNotStart(error.kind())),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("pirap-{}-{name}", std::process::id()));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn program(&self, body: &str) -> PathBuf {
            let path = self.0.join("fake-open");
            fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
            path
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn ids_are_new_and_in_the_order_they_were_made() {
        let ids = RandomIds::default();
        let at = Timestamp::from_millis;
        let made: Vec<EntryId> = [1000, 1000, 1000, 1001, 900]
            .into_iter()
            .map(|millis| ids.next_id(at(millis)))
            .collect();
        assert!(
            made.is_sorted_by(|before, after| before < after),
            "{made:?}"
        );
        assert_ne!(RandomIds::default().next_id(at(1000)), made[0]);
    }

    #[test]
    fn random_bytes_never_repeat() {
        let made: std::collections::BTreeSet<_> =
            (0..100).map(|_| SystemRandomness.bytes()).collect();
        assert_eq!(made.len(), 100);
        assert!(!made.contains(&[0; 32]));
    }

    #[test]
    fn a_secret_is_marked_so_that_clipboard_managers_leave_it_alone() {
        let board = NSPasteboard::pasteboardWithUniqueName();
        let text = |kind: &str| {
            let text = board.stringForType(&NSString::from_str(kind));
            text.map(|text| text.to_string())
        };
        board.setString_forType(&NSString::from_str("before"), &NSString::from_str(TEXT));
        for secret in ["demo-token-not-real", "ความลับ 🕊"] {
            assert!(put_on(&board, &SecretValue::new(secret)));
            assert_eq!(text(TEXT).as_deref(), Some(secret));
            assert_eq!(text(CONCEALED).as_deref(), Some(""));
            let items = board.pasteboardItems().expect("the board has contents");
            assert_eq!(items.len(), 1);
        }
        board.clearContents();
    }

    #[test]
    fn the_licences_are_found_only_beside_a_packaged_app() {
        let folder = Folder::new("bundle");
        let contents = folder.0.join("Pirap.app/Contents");
        let program = contents.join("MacOS/pirap");
        for directory in ["MacOS", "Resources"] {
            fs::create_dir_all(contents.join(directory)).unwrap();
        }
        fs::write(&program, "").unwrap();
        assert_eq!(licences_beside(&program), None);
        let texts = contents.join("Resources/THIRD-PARTY-LICENSES.txt");
        fs::write(&texts, "texts").unwrap();
        assert_eq!(licences_beside(&program), texts.canonicalize().ok());
    }

    #[test]
    fn the_folder_is_one_argument_whatever_its_name() {
        let folder = Folder::new("arguments");
        let program = folder.program(r#"printf '%s\n' "$#" "$@" > "$(dirname "$0")/seen""#);
        for name in ["axum shop", "ร้านค้า", "-dash", "a;b $(c) 'd'"] {
            let shop = folder.0.join(name);
            fs::create_dir_all(&shop).unwrap();
            let root = WorkspaceRoot::new(&shop).unwrap();
            assert_eq!(VsCode::opened_by(&program).open_folder(&root), Ok(()));
            let seen = fs::read_to_string(folder.0.join("seen")).unwrap();
            let lines: Vec<&str> = seen.lines().collect();
            assert_eq!(lines, ["3", "-b", VsCode::BUNDLE, shop.to_str().unwrap()]);
        }
    }

    #[test]
    fn a_page_or_a_mail_link_is_opened_once_and_nothing_else_is() {
        let folder = Folder::new("browser");
        let seen = folder.0.join("seen");
        let program = folder.program(r#"printf '%s\n' "$#" "$@" >> "$(dirname "$0")/seen""#);
        let browser = DefaultBrowser::opened_by(&program);
        for refused in [
            "-a Calculator",
            "/etc/hosts",
            "file:///etc/hosts",
            "FILE:///etc/hosts",
            "mailto",
            "https:/pirap.test",
            "ลิงก์",
            "",
        ] {
            let invalid = Err(BrowserError(ErrorKind::InvalidInput));
            assert_eq!(browser.open_page(refused), invalid);
        }
        assert!(!seen.exists());
        for page in [
            "https://pirap.test/a?b=c&d=$(e)",
            "http://127.0.0.1:7473/authorize?state=a%20b",
            "HTTPS://login.pirap.test/Authorize",
            "mailto:team@pirap.test",
            "MailTo:team@pirap.test?subject=hi",
        ] {
            assert_eq!(browser.open_page(page), Ok(()));
            assert_eq!(fs::read_to_string(&seen).unwrap(), format!("1\n{page}\n"));
            fs::remove_file(&seen).unwrap();
        }
    }

    #[test]
    fn a_browser_that_does_not_open_is_an_error() {
        let folder = Folder::new("no-browser");
        let page = "https://pirap.test";
        let refused = DefaultBrowser::opened_by(folder.program("exit 1"));
        assert_eq!(refused.open_page(page), Err(BrowserError(ErrorKind::Other)));
        let gone = DefaultBrowser::opened_by(folder.0.join("nothing-here"));
        assert_eq!(gone.open_page(page), Err(BrowserError(ErrorKind::NotFound)));
    }

    #[test]
    fn a_missing_editor_is_told_apart_from_a_failed_start() {
        let folder = Folder::new("missing");
        let root = WorkspaceRoot::new(&folder.0).unwrap();
        let absent = VsCode::opened_by(folder.program("exit 1"));
        assert_eq!(absent.open_folder(&root), Err(EditorError::NotInstalled));
        let broken = VsCode::opened_by(folder.0.join("nothing-here"));
        let not_found = Err(EditorError::DidNotStart(ErrorKind::NotFound));
        assert_eq!(broken.open_folder(&root), not_found);
        let gone = WorkspaceRoot::new(folder.0.join("gone")).unwrap();
        assert_eq!(absent.open_folder(&gone), not_found);
    }
}
