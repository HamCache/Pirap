use std::fmt::Write;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use pirap_application::ports::{Appended, OpenWorkspace, Workspaces};
use pirap_application::session::{NoticeSink, WorkspaceSession};
use pirap_application::testing::{CountingIds, ManualClock, RecordingEditor};
use pirap_application::{App, AppPorts};
use pirap_codec::EnvironmentCodec;
use pirap_domain::history::Change;
use pirap_domain::{
    Actor, DocPath, EntryId, Event, EventStamp, HistoryEntry, Redactor, Timestamp, WorkspaceRoot,
};
use pirap_store::{AppFolder, FolderWorkspaces, UserFiles};

use crate::support::{commit_all, environment, git, write};

const DOCUMENTS: usize = 500;
const VARIABLES: usize = 20;
const ENTRIES: u32 = 10_000;
const COMMITS: usize = 10_000;
const FILES_OUTSIDE: usize = 20_000;
pub const CHANGED_FILES: usize = 10_000;
pub const REQUESTS: usize = 2_000;
const DAYS_OF_HISTORY: i64 = 60;
const DAY: i64 = 24 * 60 * 60 * 1000;

pub const RARE_TEXT: &str = "needle";

pub struct Fixture {
    folder: PathBuf,
}

pub fn document(number: usize) -> DocPath {
    environment(&format!("env-{number:03}"))
}

pub fn request(number: usize) -> DocPath {
    let (collection, folder) = (number / 500, number / 50 % 10);
    let path = format!("collections/team-{collection}/folder-{folder}/request-{number:04}.yaml");
    path.parse().unwrap()
}

pub const LAST_DOCUMENT: usize = DOCUMENTS - 1;

impl Fixture {
    pub fn at(folder: &Path) -> Self {
        Self {
            folder: folder.to_owned(),
        }
    }

    pub fn make(folder: &Path) {
        let fixture = Self::at(folder);
        let root = fixture.root();
        let root = root.as_path();
        fs::create_dir_all(root).unwrap();
        git(root, &["init", "-q", "-b", "main"]);
        for (setting, value) in [("maintenance.auto", "false"), ("gc.auto", "0")] {
            git(root, &["config", setting, value]);
        }
        import_commits(folder, root);
        git(root, &["reset", "-q", "--hard", "main"]);
        write_documents(root, "main");
        for number in 0..DOCUMENTS {
            let file = format!("pirap/{}", document(number).secret_file());
            let text = format!("pirap: 1\nsecrets:\n  variables/api_key: hidden-{number}-9f3c71\n");
            write(root, &file, &text);
        }
        drop(fixture.open_store());
        commit_all(root, "main");
        git(root, &["switch", "-q", "-c", "feature"]);
        write_documents(root, "feature");
        commit_all(root, "feature");
        git(root, &["switch", "-q", "main"]);
        let commit_graphs = root.join(".git/objects/info/commit-graphs");
        assert!(!commit_graphs.exists(), "the graph is read without help");
        fixture.write_history();
        drop(fixture.open(Arc::new(|_| {})));
        fixture.make_a_large_repository();
        fixture.make_many_changes();
        fixture.make_many_requests();
    }

    fn make_many_requests(&self) {
        let folder = self.folder.join("requests");
        for number in 0..REQUESTS {
            let file = format!("pirap/{}", request(number));
            let text = format!(
                "pirap: 1\nname: Request {number}\nmethod: POST\nurl: '{{{{host}}}}/v1/items/{number}'\nheaders:\n- name: X-Trace\n  value: trace {number}\n"
            );
            write(&folder, &file, &text);
        }
        let collection = "pirap: 1\nname: Team\nvariables:\n- {name: host, value: 'http://a.test'}\n- {name: login, secret: true}\n";
        write(
            &folder,
            "pirap/collections/team-0/collection.yaml",
            collection,
        );
        let secret = "pirap: 1\nsecrets:\n  variables/login: hidden-9f3c71-of-the-team\n";
        write(
            &folder,
            "pirap/collections/team-0/collection.secret",
            secret,
        );
        Self::commit_a_first_time(&folder);
    }

    fn make_a_large_repository(&self) {
        let folder = self.folder.join("large");
        let write_file = |number: usize| {
            let file = format!("src/{}/{}/{number}.txt", number / 5_000, number / 100);
            write(&folder, &file, &format!("file {number}\n"));
        };
        (0..FILES_OUTSIDE).for_each(write_file);
        write(&folder, "pirap/environments/dev.yaml", "pirap: 1\n");
        Self::commit_a_first_time(&folder);
        write(
            &folder,
            "pirap/environments/dev.yaml",
            "pirap: 1\nname: x\n",
        );
    }

    fn make_many_changes(&self) {
        let folder = self.folder.join("changed");
        for text in ["before", "after"] {
            for number in 0..CHANGED_FILES {
                let is_new = number % 3 == 0;
                if is_new && text == "before" {
                    continue;
                }
                let file = format!("pirap/files/{}/{number}.txt", number / 100);
                write(&folder, &file, &format!("{text} {number}\n"));
            }
            if text == "before" {
                Self::commit_a_first_time(&folder);
            }
        }
    }

    fn commit_a_first_time(folder: &Path) {
        git(folder, &["init", "-q", "-b", "main"]);
        let root = WorkspaceRoot::new(folder).unwrap();
        drop(FolderWorkspaces::default().open(&root).unwrap());
        commit_all(folder, "test: first");
    }

    fn open_folder(&self, name: &str) -> Arc<WorkspaceSession> {
        let root = WorkspaceRoot::new(self.folder.join(name)).unwrap();
        self.app().open(&root, Arc::new(|_| {})).unwrap()
    }

    pub fn open_beside_many_files(&self) -> Arc<WorkspaceSession> {
        self.open_folder("large")
    }

    pub fn open_with_many_requests(&self) -> Arc<WorkspaceSession> {
        self.open_folder("requests")
    }

    pub fn open_with_many_changes(&self) -> Arc<WorkspaceSession> {
        self.open_folder("changed")
    }

    pub fn root(&self) -> WorkspaceRoot {
        WorkspaceRoot::new(self.folder.join("workspace")).unwrap()
    }

    pub fn open_store(&self) -> OpenWorkspace {
        FolderWorkspaces::default().open(&self.root()).unwrap()
    }

    pub fn app(&self) -> App {
        App::start(AppPorts {
            workspaces: Arc::new(FolderWorkspaces::default()),
            store: Arc::new(AppFolder::at(self.folder.join("app"))),
            codec: Arc::new(EnvironmentCodec),
            files: Arc::new(UserFiles::default()),
            clock: Arc::new(ManualClock::at(Timestamp::from_millis(now()))),
            ids: Arc::new(CountingIds::default()),
            editor: Arc::new(RecordingEditor::default()),
        })
    }

    pub fn open(&self, notify: NoticeSink) -> Arc<WorkspaceSession> {
        self.app().open(&self.root(), notify).unwrap()
    }

    fn write_history(&self) {
        let history = self.open_store().history;
        let oldest = now() - DAYS_OF_HISTORY * DAY;
        for number in 0..ENTRIES {
            let at = oldest + i64::from(number) * DAYS_OF_HISTORY * DAY / i64::from(ENTRIES);
            let written = history.append(HistoryEntry {
                stamp: EventStamp {
                    id: EntryId::new(number.into()),
                    at: Timestamp::from_millis(at),
                    actor: Actor::User,
                    branch: "branch:main".parse().unwrap(),
                    commit: None,
                },
                event: switched(number),
                bodies: None,
            });
            assert_eq!(written, Ok(Appended::Written));
        }
    }
}

fn now() -> i64 {
    let elapsed = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    i64::try_from(elapsed.as_millis()).unwrap()
}

fn switched(number: u32) -> Event {
    let text = |text: String| Redactor::default().redact(&text);
    let word = if number == 0 { RARE_TEXT } else { "stage" };
    Event::EnvironmentSwitched {
        from: Some(document(0)),
        to: Some(document(1)),
        differences: (0..5)
            .map(|field| Change {
                field: text(format!("variable_{field}")),
                from: Some(text(format!("http://localhost:{number}/{field}"))),
                to: Some(text(format!("https://{word}.example.test/{field}"))),
            })
            .collect(),
    }
}

fn write_documents(root: &Path, value: &str) {
    for number in 0..DOCUMENTS {
        let mut text = "pirap: 1\nvariables:\n- name: api_key\n  secret: true\n".to_owned();
        for variable in 1..VARIABLES {
            writeln!(
                text,
                "- name: variable_{variable}\n  value: {value}-{number}-{variable}"
            )
            .unwrap();
        }
        write(root, &format!("pirap/{}", document(number)), &text);
    }
}

fn import_commits(folder: &Path, root: &Path) {
    let mut stream = String::new();
    for mark in 1..=COMMITS {
        let time = 1_600_000_000 + mark * 60;
        let branch = if mark % 500 == 0 {
            format!("topic-{mark}")
        } else {
            "main".to_owned()
        };
        let message = format!("commit {mark}");
        writeln!(stream, "commit refs/heads/{branch}\nmark :{mark}").unwrap();
        writeln!(stream, "committer Bot <bot@example.test> {time} +0000").unwrap();
        writeln!(stream, "data {}\n{message}", message.len()).unwrap();
        if mark > 1 {
            writeln!(stream, "from :{}", mark - 1).unwrap();
        }
        if mark > 10 && mark % 5 == 0 {
            writeln!(stream, "merge :{}", mark - 7).unwrap();
        }
        writeln!(stream).unwrap();
    }
    let file = folder.join("commits");
    fs::write(&file, stream).unwrap();
    let imported = Command::new("git")
        .args(["fast-import", "--quiet", "--force"])
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .current_dir(root)
        .stdin(File::open(&file).unwrap())
        .status()
        .unwrap();
    assert!(imported.success());
}
