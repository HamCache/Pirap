mod common;

use std::backtrace::Backtrace;
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::requests::{document, in_orders, open_requests, path, request, shop_with};
use common::shop::{SHOP, Shop, dev, head};
use common::{Opened, WorkInBackground, root};
use gpui_kit::TestAppContext;
use gpui_kit::test::TestWindowExt as _;
use pirap_application::ports::{
    CertificateFiles, DocumentStore as _, GitReader as _, PackageRefusal, ScriptError, ScriptFault,
    StoreError, WatchEvent,
};
use pirap_application::session::UnreadyFile;
use pirap_application::testing::{
    FakeScripts, MemoryDocuments, MemoryGit, MemoryWorkspace, outcome_of,
};
use pirap_domain::request::{Body, Request};
use pirap_domain::{BranchName, DocPath, PackageChecksum, PackageId};
use pirap_text::{Language, Msg};
use pirap_ui::screens::git::model::GitPlace;
use pirap_ui::screens::request::model::{
    CertificateChange, RequestChange, RequestCommand, TreeCommand,
};
use pirap_ui::shared::{Command, Menu};

const SLOW: Duration = Duration::from_secs(5);
const AT_ONCE: Duration = Duration::from_secs(2);
const BASE_URL: usize = 0;
const PORT: usize = 1;
const TYPED: &str = "typed-first";
const LATER: &str = "typed-later";
const LOST: &str = "Pirap could not write your drafts, because the disk is full. If you leave now, your latest changes are lost.";

struct SlowWrite {
    has_started: Receiver<String>,
    ends: Sender<()>,
}

impl SlowWrite {
    fn next(shop: &Shop) -> Self {
        let (start, has_started) = channel();
        let (ends, end) = channel::<()>();
        shop.workspace.documents.before_next_write(move || {
            let _ = start.send(Backtrace::force_capture().to_string());
            let _ = end.recv_timeout(SLOW);
        });
        Self { has_started, ends }
    }

    fn wait_for_its_start(&self, app: &mut Opened<'_>) {
        let trace = RefCell::new(None);
        app.run_the_window_until("the draft is written", |_| {
            let started = self.has_started.try_recv().ok();
            started.is_some_and(|started| trace.replace(Some(started)).is_none())
        });
        assert_is_not_the_window(&trace.take().unwrap_or_default());
    }

    fn end(self) {
        let _ = self.ends.send(());
    }
}

fn assert_is_not_the_window(trace: &str) {
    let has = |name: &str| trace.contains(name);
    assert!(has("interrupt"), "the names of the calls are known");
    assert!(!has("update_window"), "the window writes the draft itself");
}

struct Lab<'a> {
    shop: Shop,
    others: [MemoryWorkspace; 2],
    app: Opened<'a>,
}

const OTHERS: [&str; 2] = ["/work/one", "/work/two"];

impl<'a> Lab<'a> {
    fn new(cx: &'a mut TestAppContext) -> Self {
        let shop = Shop::usual();
        let others = OTHERS.map(|folder| {
            let workspace =
                MemoryWorkspace::new(MemoryDocuments::default(), MemoryGit::without_repository());
            shop.fakes.workspaces.add(root(folder), workspace.clone());
            workspace
        });
        let mut app = shop.open(Menu::Environment, cx);
        app.click(("variable-value", BASE_URL));
        app.replace(TYPED);
        Self { shop, others, app }
    }

    fn at_once(&mut self, step: impl FnOnce(&mut Opened<'_>)) {
        let before = Instant::now();
        step(&mut self.app);
        assert!(before.elapsed() < AT_ONCE, "{:?}", before.elapsed());
    }

    fn press(&mut self, key: &str) {
        self.at_once(|app| {
            app.cx.update(|window, cx| {
                window.press(key, cx);
                window.render_frame(cx);
            });
        });
    }

    fn type_later(&mut self) {
        self.at_once(|app| {
            app.cx.update(|window, cx| {
                window.click(("variable-value", PORT), cx);
                window.press("cmd-a", cx);
                window.input(LATER, cx);
                window.render_frame(cx);
            });
        });
    }

    fn quit(&mut self) {
        self.at_once(|app| send_at_once(app, Command::LeaveApp));
    }

    fn draft(&self) -> String {
        let documents = &self.shop.workspace.documents;
        let draft = documents.load_draft(&head("main").branch, &dev());
        let draft = draft.expect("the drafts can be read");
        draft.map_or_else(String::new, |loaded| format!("{:?}", loaded.draft.document))
    }

    fn has_a_window(&self) -> bool {
        !self.app.cx.windows().is_empty()
    }

    fn wait_until_the_window_is_gone(&mut self) {
        self.app
            .run_the_window_until("the window closes", |app| app.cx.windows().is_empty());
    }

    fn wait_until_open(&mut self, expected: [usize; 2]) {
        let others = self.others.clone();
        self.app
            .run_the_window_until("the workspaces are open", |_| {
                listening(&others) == expected
            });
    }

    fn open_other(&mut self, index: usize) {
        let open = Command::OpenWorkspace(root(OTHERS[index]));
        self.at_once(|app| send_at_once(app, open));
    }

    fn fill_the_disk(&self, is_full: bool) {
        let documents = &self.shop.workspace.documents;
        documents.refuse_drafts(is_full.then_some(StoreError::DiskFull));
    }

    fn wait_until_in(&mut self, folder: &str) {
        self.app
            .run_the_window_until("the workspace is entered", |app| is_in(app, folder));
    }

    fn wait_for_the_question(&mut self) {
        self.app
            .run_the_window_until("the question is asked", |app| {
                app.has("modal-panel") && app.says(LOST)
            });
    }

    fn writes(&self) -> usize {
        self.shop.workspace.documents.draft_writes()
    }
}

fn listening(others: &[MemoryWorkspace; 2]) -> [usize; 2] {
    let others = others.each_ref();
    others.map(|other| other.watcher.send(&WatchEvent::RefsChanged))
}

fn is_in(app: &mut Opened<'_>, folder: &str) -> bool {
    let shell = app.shell.clone();
    let shown = shell.read_with(app.cx, |shell, _| shell.workspace.root.clone());
    shown == Some(root(folder))
}

fn workers(app: &Opened<'_>) -> [WorkInBackground; 3] {
    [(); 3].map(|()| WorkInBackground::start(app.cx))
}

fn send_at_once(app: &mut Opened<'_>, command: Command) {
    let shell = app.shell.clone();
    let outbox = shell.read_with(app.cx, |shell, _| shell.outbox.clone());
    app.cx.update(|_, cx| outbox.send(command, cx));
}

fn ways_to_quit() -> [fn(&mut Lab<'_>); 3] {
    [
        |lab| lab.quit(),
        |lab| lab.press("cmd-w"),
        |lab| {
            lab.at_once(|app| {
                assert!(!app.cx.simulate_close());
            });
        },
    ]
}

#[gpui_kit::test]
fn a_quit_does_not_write_on_the_thread_of_the_window(cx: &mut TestAppContext) {
    for quit in ways_to_quit() {
        let mut lab = Lab::new(cx);
        let work = workers(&lab.app);
        let write = SlowWrite::next(&lab.shop);
        quit(&mut lab);
        write.wait_for_its_start(&mut lab.app);
        quit(&mut lab);
        assert!(lab.has_a_window());
        lab.type_later();
        write.end();
        lab.wait_until_the_window_is_gone();
        drop(work);
        let draft = lab.draft();
        assert!(draft.contains(TYPED) && draft.contains(LATER), "{draft}");
        assert_eq!(lab.writes(), 2);
    }
}

#[gpui_kit::test]
fn a_quit_does_not_wait_for_another_write_on_the_thread_of_the_window(cx: &mut TestAppContext) {
    for quit in ways_to_quit() {
        let mut lab = Lab::new(cx);
        let work = workers(&lab.app);
        let write = SlowWrite::next(&lab.shop);
        lab.press("enter");
        write.wait_for_its_start(&mut lab.app);
        quit(&mut lab);
        assert!(lab.has_a_window());
        write.end();
        lab.wait_until_the_window_is_gone();
        drop(work);
        assert!(lab.draft().contains(TYPED));
    }
}

#[gpui_kit::test]
fn a_second_quit_does_not_write_a_second_time(cx: &mut TestAppContext) {
    let mut lab = Lab::new(cx);
    let work = workers(&lab.app);
    lab.fill_the_disk(true);
    let write = SlowWrite::next(&lab.shop);
    lab.quit();
    write.wait_for_its_start(&mut lab.app);
    lab.quit();
    lab.quit();
    write.end();
    lab.wait_for_the_question();
    drop(work);
    lab.app.settle();
    assert_eq!(lab.writes(), 1);
}

#[gpui_kit::test]
fn a_quit_gives_up_a_switch_that_waits_for_the_disk(cx: &mut TestAppContext) {
    let mut lab = Lab::new(cx);
    let work = workers(&lab.app);
    let write = SlowWrite::next(&lab.shop);
    lab.press("enter");
    write.wait_for_its_start(&mut lab.app);
    let switch = Command::SwitchBranch {
        root: root(SHOP),
        branch: BranchName::parse("work").expect("a branch name"),
    };
    send_at_once(&mut lab.app, switch);
    lab.quit();
    write.end();
    lab.wait_until_the_window_is_gone();
    drop(work);
    assert_eq!(lab.shop.workspace.git.head(), Ok(head("main")));
}

#[gpui_kit::test]
fn a_quit_without_the_commit_asks_only_once(cx: &mut TestAppContext) {
    let mut lab = Lab::new(cx);
    lab.app.press("enter");
    let changes = lab.shop.workspace.changes.clone();
    changes.put_staged("pirap/environments/dev.yaml", Some("name: dev"));
    changes.start_a_long_hook();
    let work = workers(&lab.app);
    let place = GitPlace {
        root: root(SHOP),
        branch: head("main").branch,
    };
    let commit = Command::Commit {
        place,
        message: "use the new port".to_owned(),
        is_confirmed: false,
    };
    send_at_once(&mut lab.app, commit);
    lab.app
        .run_the_window_until("the hook runs", |_| changes.waits_for_the_hook());
    lab.quit();
    let is_asked = |app: &mut Opened<'_>| app.says("A commit is still running");
    lab.app
        .run_the_window_until("the question is asked", is_asked);
    let write = SlowWrite::next(&lab.shop);
    send_at_once(&mut lab.app, Command::SaveEnvironment(dev()));
    write.wait_for_its_start(&mut lab.app);
    lab.quit();
    write.end();
    lab.app
        .wait_until("the disk is done", |app| app.tasks_of_the_window() > 1);
    send_at_once(&mut lab.app, Command::LeaveAnyway);
    lab.wait_until_the_window_is_gone();
    drop(work);
    assert!(changes.commit_messages().is_empty());
}

#[gpui_kit::test]
fn another_workspace_is_entered_when_the_drafts_are_written(cx: &mut TestAppContext) {
    let mut lab = Lab::new(cx);
    let work = workers(&lab.app);
    let write = SlowWrite::next(&lab.shop);
    lab.open_other(0);
    write.wait_for_its_start(&mut lab.app);
    lab.type_later();
    assert!(is_in(&mut lab.app, SHOP));
    write.end();
    lab.wait_until_in(OTHERS[0]);
    drop(work);
    lab.app.settle();
    assert!(!lab.app.has("modal-panel"));
    let draft = lab.draft();
    assert!(draft.contains(TYPED) && draft.contains(LATER), "{draft}");
    assert_eq!(lab.writes(), 2);
}

#[gpui_kit::test]
fn a_second_workspace_takes_the_place_of_one_that_waits(cx: &mut TestAppContext) {
    let mut lab = Lab::new(cx);
    let work = workers(&lab.app);
    let write = SlowWrite::next(&lab.shop);
    lab.open_other(0);
    write.wait_for_its_start(&mut lab.app);
    lab.open_other(1);
    lab.wait_until_open([0, 1]);
    assert!(is_in(&mut lab.app, SHOP));
    write.end();
    lab.wait_until_in(OTHERS[1]);
    drop(work);
    lab.app.settle();
    assert_eq!(listening(&lab.others), [0, 1]);
    assert_eq!(lab.writes(), 1);
}

#[gpui_kit::test]
fn a_quit_comes_before_a_workspace_that_waits(cx: &mut TestAppContext) {
    for is_quit_first in [false, true] {
        let mut lab = Lab::new(cx);
        let work = workers(&lab.app);
        let write = SlowWrite::next(&lab.shop);
        if is_quit_first {
            lab.quit();
            write.wait_for_its_start(&mut lab.app);
            lab.open_other(0);
            lab.wait_until_open([1, 0]);
        } else {
            lab.open_other(0);
            write.wait_for_its_start(&mut lab.app);
            lab.quit();
        }
        lab.wait_until_open([0, 0]);
        assert!(lab.has_a_window());
        write.end();
        lab.wait_until_the_window_is_gone();
        drop(work);
        assert!(lab.draft().contains(TYPED));
        assert_eq!(lab.writes(), 1);
    }
}

#[gpui_kit::test]
fn text_that_a_slow_disk_refuses_is_asked_about(cx: &mut TestAppContext) {
    let leaves: [fn(&mut Lab<'_>); 2] = [|lab| lab.quit(), |lab| lab.open_other(0)];
    for leave in leaves {
        let mut lab = Lab::new(cx);
        let work = workers(&lab.app);
        lab.fill_the_disk(true);
        let write = SlowWrite::next(&lab.shop);
        leave(&mut lab);
        write.wait_for_its_start(&mut lab.app);
        lab.type_later();
        write.end();
        lab.wait_for_the_question();
        drop(work);
        lab.app.settle();
        assert!(lab.app.is_focused("stay-here"));
        lab.app.click("stay-here");
        assert!(is_in(&mut lab.app, SHOP));
        assert!(lab.app.says(TYPED) && lab.app.says(LATER));
        assert_eq!(listening(&lab.others), [0, 0]);
    }
}

#[gpui_kit::test]
fn who_stays_is_not_taken_out_when_the_disk_is_done(cx: &mut TestAppContext) {
    let mut lab = Lab::new(cx);
    lab.fill_the_disk(true);
    lab.app.press("cmd-q");
    assert!(lab.app.is_focused("stay-here"));
    lab.fill_the_disk(false);
    let work = workers(&lab.app);
    let write = SlowWrite::next(&lab.shop);
    lab.quit();
    write.wait_for_its_start(&mut lab.app);
    lab.at_once(|app| app.cx.update(|window, cx| window.click("stay-here", cx)));
    write.end();
    drop(work);
    lab.app.settle();
    assert!(lab.has_a_window());
    assert!(!lab.app.has("modal-panel"));
    assert!(lab.draft().contains(TYPED));
    lab.app.cx.simulate_keystrokes("cmd-q");
    assert!(!lab.has_a_window());
}

#[gpui_kit::test]
fn a_workspace_that_waits_is_closed_with_the_app(cx: &mut TestAppContext) {
    for waits_for_an_answer in [false, true] {
        let mut lab = Lab::new(cx);
        let work = workers(&lab.app);
        lab.fill_the_disk(waits_for_an_answer);
        let write = SlowWrite::next(&lab.shop);
        lab.open_other(0);
        write.wait_for_its_start(&mut lab.app);
        write.end();
        if waits_for_an_answer {
            lab.wait_for_the_question();
        }
        assert_eq!(listening(&lab.others), [1, 0]);
        let desk = lab.app.desk.clone();
        lab.app
            .cx
            .update(|_, cx| desk.update(cx, |desk, cx| desk.finish(cx)));
        assert_eq!(listening(&lab.others), [0, 0]);
        drop(work);
    }
}

fn choose_a_folder(app: &mut Opened<'_>, folder: &str) {
    app.press("cmd-o");
    let folder = PathBuf::from(folder);
    app.cx
        .simulate_path_prompt_response(move |_| Some(vec![folder]));
    app.settle();
}

fn can_open(app: &mut Opened<'_>) -> bool {
    app.find("open-workspace").disabled() != Some(true)
}

#[gpui_kit::test]
fn the_chooser_waits_with_its_workspace(cx: &mut TestAppContext) {
    let mut lab = Lab::new(cx);
    lab.fill_the_disk(true);
    choose_a_folder(&mut lab.app, OTHERS[0]);
    let work = workers(&lab.app);
    let write = SlowWrite::next(&lab.shop);
    lab.at_once(|app| {
        app.cx
            .update(|window, cx| window.click("open-workspace", cx))
    });
    write.wait_for_its_start(&mut lab.app);
    assert!(!can_open(&mut lab.app));
    lab.quit();
    write.end();
    lab.wait_for_the_question();
    drop(work);
    lab.app.settle();
    lab.app.click("stay-here");
    assert!(can_open(&mut lab.app));
    assert_eq!(listening(&lab.others), [0, 0]);
}

#[gpui_kit::test]
fn a_workspace_that_waits_can_be_given_up(cx: &mut TestAppContext) {
    let mut lab = Lab::new(cx);
    lab.fill_the_disk(true);
    choose_a_folder(&mut lab.app, OTHERS[0]);
    lab.fill_the_disk(false);
    let work = workers(&lab.app);
    let write = SlowWrite::next(&lab.shop);
    lab.at_once(|app| {
        app.cx
            .update(|window, cx| window.click("open-workspace", cx))
    });
    write.wait_for_its_start(&mut lab.app);
    lab.at_once(|app| app.cx.update(|window, cx| window.click("leave-folder", cx)));
    write.end();
    lab.wait_until_open([0, 0]);
    drop(work);
    lab.app.settle();
    assert!(is_in(&mut lab.app, SHOP) && lab.app.has("rail"));
    assert!(lab.draft().contains(TYPED));
}

#[derive(Clone, Default)]
struct Looks(Arc<Mutex<Vec<String>>>);

impl Looks {
    fn at(shop: &Shop) -> Self {
        let looks = Self::default();
        let (locks, files) = (looks.clone(), looks.clone());
        let documents = &shop.workspace.documents;
        documents.before_each_lock(move || locks.look());
        shop.fakes.files.before_each_look(move || files.look());
        looks
    }

    fn look(&self) {
        let trace = Backtrace::force_capture().to_string();
        self.0.lock().expect("a list").push(trace);
    }

    fn assert_none_is_by_the_window(&self, call: &str) {
        let looks = std::mem::take(&mut *self.0.lock().expect("a list"));
        let is_named = looks.iter().any(|trace| trace.contains(call));
        assert!(is_named, "nothing called {call}");
        let by_the_window = looks.iter().filter(|trace| trace.contains("update_window"));
        assert_eq!(by_the_window.count(), 0, "the window calls {call} itself");
    }
}

fn orders() -> DocPath {
    path("collections/orders/collection.yaml")
}

#[gpui_kit::test]
fn a_certificate_row_is_removed_without_a_wait_for_the_lock(cx: &mut TestAppContext) {
    let shop = shop_with([(in_orders("list"), request("List", "GET"))]);
    let mut app = open_requests(&shop, cx);
    app.send(Command::Request(RequestCommand::Keep(orders())));
    let change = |change| {
        Command::Request(RequestCommand::Certificate {
            path: orders(),
            change,
        })
    };
    app.send(change(CertificateChange::Add));
    let rows = |app: &mut Opened<'_>| {
        let group = app.page().group.expect("a collection is open");
        group.group.client_certificates
    };
    let row = rows(&mut app)[0].id.clone();
    let documents = &shop.workspace.documents;
    let file = CertificateFiles::Pfx("any.p12".to_owned());
    let put = documents.change_certificates(&orders(), &|paths| {
        paths.insert(row.clone(), file.clone());
    });
    assert_eq!(put.expect("the paths are kept").len(), 1);

    let looks = Looks::at(&shop);
    app.send(change(CertificateChange::Remove(row)));
    assert!(rows(&mut app).is_empty());
    looks.assert_none_is_by_the_window("change_certificates");
    let left = documents.load_certificates(&orders());
    assert!(left.expect("the paths are kept").is_empty());
}

fn with_a_file() -> Request {
    Request {
        body: Body::Binary {
            file: "slip.pdf".to_owned(),
            extra: Default::default(),
        },
        ..request("List", "GET")
    }
}

#[gpui_kit::test]
fn a_key_does_not_wait_for_the_attached_files(cx: &mut TestAppContext) {
    let shop = shop_with([(in_orders("list"), with_a_file())]);
    let mut app = open_requests(&shop, cx);
    let looks = Looks::at(&shop);
    app.send(Command::Request(RequestCommand::Keep(in_orders("list"))));
    let missing = [("slip.pdf".to_owned(), UnreadyFile::Missing)];
    assert_eq!(app.page().unready_files, missing.clone().into());
    app.change_url("http://shop.test/typed");
    looks.assert_none_is_by_the_window("real_file");

    let work = workers(&app);
    let (ends, end) = channel::<()>();
    let (start, has_started) = channel();
    let end = Mutex::new(end);
    shop.fakes.files.before_each_look(move || {
        let _ = start.send(());
        let _ = end.lock().expect("one look at a time").recv_timeout(SLOW);
    });
    shop.fakes.files.put("/work/shop/slip.pdf", "x");
    let place = app.page().place.expect("a request has a place");
    let change = RequestChange::Address("http://shop.test/more".to_owned());
    let before = Instant::now();
    send_at_once(
        &mut app,
        Command::Request(RequestCommand::Edit { place, change }),
    );
    app.run_the_window_until("the files are looked at", |_| {
        has_started.try_recv().is_ok()
    });
    app.run_the_window_until("the key is shown", |app| {
        app.page().request.url == "http://shop.test/more"
    });
    assert_eq!(app.page().unready_files, missing.into());
    assert!(before.elapsed() < AT_ONCE, "{:?}", before.elapsed());
    drop(ends);
    app.run_the_window_until("what was found is shown", |app| {
        app.page()
            .unready_files
            .values()
            .eq([&UnreadyFile::NotChosen])
    });
    drop(work);
}

#[gpui_kit::test]
fn a_key_after_a_refused_package_does_not_wait_for_the_lock(cx: &mut TestAppContext) {
    let package: PackageId = "npm:ajv-formats@3.0.1".parse().expect("a package");
    let refusal = PackageRefusal::ChecksumDiffers {
        package,
        saved: PackageChecksum::of(b"promised"),
        received: PackageChecksum::of(b"received"),
    };
    let mut list = request("List", "GET");
    "pm.require".clone_into(&mut list.scripts.before_request);
    let mut shop = shop_with([(in_orders("list"), list)]);
    shop.fakes.scripts = Arc::new(FakeScripts::new(move |order, _, _| {
        let mut outcome = outcome_of(order);
        outcome.error = Some(ScriptError {
            fault: ScriptFault::Package(Box::new(refusal.clone())),
            line: None,
            column: None,
        });
        outcome
    }));
    let mut app = open_requests(&shop, cx);
    app.send(Command::Request(RequestCommand::Keep(in_orders("list"))));
    let looks = Looks::at(&shop);
    app.click("send");
    let started = Instant::now();
    while !app.has("send-again") {
        assert!(started.elapsed() < SLOW * 2, "{:?}", app.texts());
        app.settle();
    }
    app.settle();
    assert!(!app.page().is_in_the_lock, "the lock does not name it");
    app.change_url("http://shop.test/typed");
    looks.assert_none_is_by_the_window("load_package_lock");
}

const ON_MAIN: &str = "http://shop.test/on-main";
const ON_WORK: &str = "http://shop.test/on-work";

fn with_a_draft_on_two_branches<'a>(shop: &Shop, cx: &'a mut TestAppContext) -> Opened<'a> {
    let list = in_orders("list");
    let mut app = open_requests(shop, cx);
    app.send(Command::Request(RequestCommand::Keep(list.clone())));
    app.change_url(ON_MAIN);
    shop.switch_git_to("work");
    app.settle();
    app.send(Command::Request(RequestCommand::Keep(list)));
    app.change_url(ON_WORK);
    shop.switch_git_to("main");
    app.settle();
    assert_eq!(app.page().request.url, ON_MAIN);
    app
}

fn a_switch_overtakes(shop: &Shop, app: &mut Opened<'_>, command: Command) {
    send_at_once(app, command);
    shop.switch_git_to("work");
    app.settle();
}

fn assert_says_the_branch_moved(app: &mut Opened<'_>) {
    let refusal = Msg::ToastBranchMoved.in_language(Language::english());
    assert!(app.says(&refusal), "{:?}", app.texts());
}

fn assert_list_is_left_alone(shop: &Shop, app: &mut Opened<'_>) {
    let file = shop.workspace.documents.load(&in_orders("list"));
    let file = file.expect("the file can be read");
    assert_eq!(file.document, document(request("List", "GET")));
    assert_eq!(app.page().request.url, ON_WORK);
    assert_says_the_branch_moved(app);
    shop.switch_git_to("main");
    app.settle();
    assert_eq!(app.page().request.url, ON_MAIN);
}

fn shop_with_a_list() -> Shop {
    shop_with([(in_orders("list"), request("List", "GET"))])
}

#[gpui_kit::test]
fn a_save_that_a_branch_switch_overtakes_leaves_the_other_draft_alone(cx: &mut TestAppContext) {
    let shop = shop_with_a_list();
    let mut app = with_a_draft_on_two_branches(&shop, cx);
    let save = RequestCommand::Save(in_orders("list"));
    a_switch_overtakes(&shop, &mut app, Command::Request(save));
    assert_list_is_left_alone(&shop, &mut app);
}

#[gpui_kit::test]
fn a_discard_that_a_branch_switch_overtakes_leaves_the_other_draft_alone(cx: &mut TestAppContext) {
    let shop = shop_with_a_list();
    let mut app = with_a_draft_on_two_branches(&shop, cx);
    let discard = RequestCommand::Discard(in_orders("list"));
    a_switch_overtakes(&shop, &mut app, Command::Request(discard));
    assert_list_is_left_alone(&shop, &mut app);
}

#[gpui_kit::test]
fn a_delete_that_a_branch_switch_overtakes_leaves_the_other_branch_alone(cx: &mut TestAppContext) {
    let shop = shop_with_a_list();
    let mut app = with_a_draft_on_two_branches(&shop, cx);
    let delete = RequestCommand::Tree(TreeCommand::Delete(in_orders("list")));
    a_switch_overtakes(&shop, &mut app, Command::Request(delete));
    assert_list_is_left_alone(&shop, &mut app);
}

fn assert_dev_is_left_alone(cx: &mut TestAppContext, command: Command) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    app.click(("variable-value", BASE_URL));
    app.replace("typed-on-main");
    shop.switch_git_to("work");
    app.settle();
    app.click(("variable-value", BASE_URL));
    app.replace("typed-on-work");
    shop.switch_git_to("main");
    app.settle();

    let documents = shop.workspace.documents.clone();
    let before = documents.load(&dev()).expect("the file can be read");
    a_switch_overtakes(&shop, &mut app, command);
    let after = documents.load(&dev()).expect("the file is still there");
    assert_eq!(after.document, before.document);
    for (branch, typed) in [("main", "typed-on-main"), ("work", "typed-on-work")] {
        let draft = documents.load_draft(&head(branch).branch, &dev());
        let draft = draft.expect("the drafts can be read");
        let draft = draft.expect("the draft is kept");
        let text = format!("{:?}", draft.draft.document);
        assert!(text.contains(typed), "{branch}: {text}");
    }
    assert_says_the_branch_moved(&mut app);
}

#[gpui_kit::test]
fn a_save_of_an_environment_that_a_branch_switch_overtakes_changes_nothing(
    cx: &mut TestAppContext,
) {
    assert_dev_is_left_alone(cx, Command::SaveEnvironment(dev()));
}

#[gpui_kit::test]
fn a_discard_in_an_environment_that_a_branch_switch_overtakes_changes_nothing(
    cx: &mut TestAppContext,
) {
    assert_dev_is_left_alone(cx, Command::TakeFile(dev()));
}

#[gpui_kit::test]
fn a_delete_of_an_environment_that_a_branch_switch_overtakes_changes_nothing(
    cx: &mut TestAppContext,
) {
    assert_dev_is_left_alone(cx, Command::DeleteEnvironment(dev()));
}

#[gpui_kit::test]
fn files_are_looked_at_again_after_a_look_that_broke(cx: &mut TestAppContext) {
    let shop = shop_with([(in_orders("list"), with_a_file())]);
    let mut app = open_requests(&shop, cx);
    let breaks = AtomicBool::new(true);
    shop.fakes.files.before_each_look(move || {
        assert!(!breaks.swap(false, Ordering::SeqCst), "the look breaks");
    });
    app.send(Command::Request(RequestCommand::Keep(in_orders("list"))));
    app.change_url("http://shop.test/typed");
    let missing = [("slip.pdf".to_owned(), UnreadyFile::Missing)];
    assert_eq!(app.page().unready_files, missing.into());
}

fn name_a_folder_at_once(app: &mut Opened<'_>, name: &str) {
    let row = app.row("Orders");
    app.cx.update(|window, cx| {
        window.click(("row-menu", row), cx);
        window.render_frame(cx);
        window.click("tree-new-folder", cx);
        window.render_frame(cx);
        window.input(name, cx);
        window.press("enter", cx);
        window.render_frame(cx);
    });
}

fn after_two_names_on_their_way<'a>(
    refused: &str,
    cx: &'a mut TestAppContext,
) -> (Shop, Opened<'a>) {
    let shop = shop_with_a_list();
    let mut app = open_requests(&shop, cx);
    app.click_row("Orders");
    let work = workers(&app);
    let write = SlowWrite::next(&shop);
    name_a_folder_at_once(&mut app, "First");
    write.wait_for_its_start(&mut app);
    name_a_folder_at_once(&mut app, "Second");
    let documents = shop.workspace.documents.clone();
    let fail = move || documents.fail_next(StoreError::DiskFull);
    if refused == "First" {
        fail();
    } else {
        shop.workspace.documents.before_next_write(fail);
    }
    write.end();
    let made = ["First", "Second"]
        .into_iter()
        .find(|name| *name != refused);
    let made = made.expect("one of the two is made");
    app.run_the_window_until("the other folder is made", |app| has_row(app, made));
    drop(work);
    app.settle();
    (shop, app)
}

fn has_row(app: &mut Opened<'_>, name: &str) -> bool {
    let shell = app.shell.clone();
    shell.read_with(app.cx, |shell, cx| {
        let menu = &shell.request.read(cx).model.menu;
        menu.tree.iter().any(|item| item.name == name)
    })
}

fn assert_the_refused_name_comes_back(refused: &str, cx: &mut TestAppContext) {
    let (_shop, mut app) = after_two_names_on_their_way(refused, cx);
    assert!(app.has("tree-name"), "{:?}", app.texts());
    assert_eq!(app.find("tree-name").value(), Some(refused));
    assert!(app.is_focused("tree-name"));
    assert!(!has_row(&mut app, refused));

    app.press("enter");
    app.settle_until("the name is used", |app| has_row(app, refused));
    assert!(!app.has("tree-name"));
    app.close();
}

#[gpui_kit::test]
fn a_refused_name_comes_back_although_another_was_sent_after_it(cx: &mut TestAppContext) {
    assert_the_refused_name_comes_back("First", cx);
}

#[gpui_kit::test]
fn a_refused_name_comes_back_although_one_sent_before_it_was_used(cx: &mut TestAppContext) {
    assert_the_refused_name_comes_back("Second", cx);
}
