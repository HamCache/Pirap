mod support;

use std::cell::RefCell;
use std::io::{Read as _, Write as _};
use std::net::{TcpListener, UdpSocket};
use std::panic::catch_unwind;
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use pirap_application::DrawnByScript;
use pirap_application::ports::{PageHost, Visual, VisualPage};
use pirap_application::session::{PageAccess, WorkspaceSession};
use pirap_application::testing::FakeConsent;
use pirap_domain::Actor;
use pirap_webview::testing::{OpenPage, UnshownWindow, run_until, stay_unseen};
use pirap_webview::{LockedPage, PageEvent, PageView, WhyClosed};

use support::shop::{real_ports, request, send};
use support::{TestFolder, open, start, write};

const IN_THE_FILE: &str = "made-up-words-of-a-file";
const IN_THE_VARIABLE: &str = "made-up-value-of-a-variable";
const DONE: &str = "done=1";
const DRAW_LIMIT: Duration = Duration::from_secs(20);
const PROBE_LIMIT: Duration = Duration::from_secs(20);
const TIME_TO_STILL_GET_OUT: Duration = Duration::from_secs(3);

const TESTS: [(&str, fn()); 6] = [
    (
        "the_example_page_of_postman_is_drawn_from_the_answer",
        the_example_page_of_postman_is_drawn_from_the_answer,
    ),
    (
        "a_page_reaches_no_host_no_file_and_no_variable_before_a_yes",
        a_page_reaches_no_host_no_file_and_no_variable_before_a_yes,
    ),
    (
        "a_yes_opens_that_host_and_no_other_way_out",
        a_yes_opens_that_host_and_no_other_way_out,
    ),
    (
        "a_host_that_a_page_builds_while_it_runs_is_blocked_and_told",
        a_host_that_a_page_builds_while_it_runs_is_blocked_and_told,
    ),
    (
        "the_menu_of_a_page_has_nothing_that_leads_out",
        the_menu_of_a_page_has_nothing_that_leads_out,
    ),
    (
        "a_page_whose_process_ends_is_told_as_closed",
        a_page_whose_process_ends_is_told_as_closed,
    ),
];

fn main() -> ExitCode {
    let wanted = std::env::args().skip(1).find(|word| !word.starts_with('-'));
    let wanted = wanted.unwrap_or_default();
    stay_unseen();
    let mut has_failed = false;
    for (name, run) in TESTS.iter().filter(|(name, _)| name.contains(&wanted)) {
        let is_ok = catch_unwind(run).is_ok();
        has_failed |= !is_ok;
        println!("test {name} ... {}", if is_ok { "ok" } else { "FAILED" });
    }
    if has_failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

const TABLE_OF_USERS: &str = r##"
    const template = `
      <table bgcolor="#FFFFFF">
        <tr><th>Name</th><th>Email</th></tr>
        {{#each response}}
          <tr><td>{{name}}</td><td>{{email}}</td></tr>
        {{/each}}
      </table>
      <p id="count"></p>
      <script>
        pm.getData((error, value) => {
          document.getElementById('count').textContent = value.response.length + ' users';
        });
      </script>`;
    pm.visualizer.set(template, { response: pm.response.json() });
"##;

const THE_ANSWER_ITSELF: &str = "
    pm.visualizer.set('{{{page}}}', { page: pm.response.text() });
";

fn the_example_page_of_postman_is_drawn_from_the_answer() {
    let users = r#"[{"name": "Alice", "email": "alice@example.test"},
        {"name": "<b>Bo</b>", "email": "bo@example.test"}]"#;
    let desk = Desk::that_drew(users, TABLE_OF_USERS);
    let shown = desk.show();
    let cells =
        shown.ask("[...document.querySelectorAll('td')].map(one => one.innerText).join('|')");
    assert_eq!(cells, "Alice|alice@example.test|<b>Bo</b>|bo@example.test");
    assert_eq!(
        shown.ask("document.getElementById('count').innerText"),
        "2 users"
    );
    let has_a_size = "String(document.querySelector('table').getBoundingClientRect().height > 40)";
    assert_eq!(shown.ask(has_a_size), "true");
}

fn a_page_reaches_no_host_no_file_and_no_variable_before_a_yes() {
    let (trap, control) = (Trap::set(), Trap::set());
    let folder = TestFolder::new("open-page");
    write(folder.path(), "page.html", &control.page());
    let open = OpenPage::without_locks(
        &folder.join("page.html"),
        folder.path().parent().expect("a parent"),
    );
    let said_in_the_open = said_by(
        |script| open.ask(script).unwrap_or_default(),
        || {
            run_until(PROBE_LIMIT, || control.silent() == [THE_LAST_DOOR]);
        },
    );
    run_until(PROBE_LIMIT, || control.silent().is_empty());
    assert_eq!(
        control.silent(),
        [""; 0],
        "an open page uses every way out, or the test proves nothing"
    );
    let read = said_in_the_open
        .iter()
        .filter(|line| line.contains(IN_THE_FILE));
    assert!(
        read.count() > 0,
        "an open page reads the file: {said_in_the_open:?}"
    );

    let desk = Desk::that_drew(&trap.page(), THE_ANSWER_ITSELF);
    assert!(desk.access().allowed.is_empty());
    assert!(!desk.access().waiting.is_empty(), "the page names its host");
    let shown = desk.show();
    let said = said_by(|script| shown.ask(script), wait_for_a_way_out);
    run_until(TIME_TO_STILL_GET_OUT, || !trap.visits().is_empty());
    assert_eq!(trap.visits(), [""; 0]);
    let harmless = ["beacon=loaded:sent", "frame=loaded:"];
    let got = said.iter().filter(|line| line.contains("=loaded:"));
    let got: Vec<&String> = got
        .filter(|line| !harmless.contains(&line.as_str()))
        .collect();
    assert!(got.is_empty(), "the page got {got:?}");
    assert!(said.contains(&"rendered=Visualizer probe".to_owned()));
    let everything = shown.ask("document.documentElement.outerHTML + window.said");
    assert!(!everything.contains(IN_THE_FILE) && !everything.contains(IN_THE_VARIABLE));
}

fn a_yes_opens_that_host_and_no_other_way_out() {
    let trap = Trap::set();
    let desk = Desk::that_drew(&trap.page(), THE_ANSWER_ITSELF);
    desk.allow(&trap.host());
    let shown = desk.show();
    let said = said_by(|script| shown.ask(script), wait_for_a_way_out);
    run_until(TIME_TO_STILL_GET_OUT, || false);
    let mut visits = trap.visits();
    visits.sort();
    visits.dedup();
    let given = [
        "beacon",
        "fetch",
        "image.png",
        "named.js",
        "no-cors",
        "script.js",
        "style.css",
        "xhr",
    ];
    assert_eq!(visits, given, "{said:?}");
}

fn a_host_that_a_page_builds_while_it_runs_is_blocked_and_told() {
    let trap = Trap::set();
    let page = format!(
        "<p>hi</p><script>new Image().src = ['http:', '', '127.0.0.1:{}', 'late.png'].join('/');</script>",
        trap.port
    );
    let desk = Desk::that_drew(&page, THE_ANSWER_ITSELF);
    assert_eq!(desk.access().waiting, []);
    let shown = desk.show();
    let blocked = PageEvent::Blocked(trap.host());
    assert!(run_until(DRAW_LIMIT, || shown
        .events
        .borrow()
        .contains(&blocked)));
    assert_eq!(trap.visits(), [""; 0]);
}

fn the_menu_of_a_page_has_nothing_that_leads_out() {
    let desk = Desk::that_drew("<p>hi</p>", THE_ANSWER_ITSELF);
    let shown = desk.show();
    let left = shown.view.items_left_in_its_menu(&[
        "WKMenuItemIdentifierCopy",
        "WKMenuItemIdentifierCopyLink",
        "WKMenuItemIdentifierDownloadImage",
        "WKMenuItemIdentifierDownloadLinkedFile",
        "WKMenuItemIdentifierDownloadMedia",
        "WKMenuItemIdentifierOpenLink",
        "WKMenuItemIdentifierOpenLinkInNewWindow",
        "WKMenuItemIdentifierOpenImageInNewWindow",
        "WKMenuItemIdentifierReload",
        "WKMenuItemIdentifierSearchWeb",
        "WKMenuItemIdentifierShareMenu",
        "an item of a later WebKit",
    ]);
    assert_eq!(left, ["WKMenuItemIdentifierCopy"]);
}

fn a_page_whose_process_ends_is_told_as_closed() {
    let desk = Desk::that_drew("<p>hi</p>", THE_ANSWER_ITSELF);
    let shown = desk.show();
    let ended = PageEvent::Closed(WhyClosed::ProcessEnded);
    assert!(!shown.events.borrow().contains(&ended));
    assert!(shown.view.end_its_process());
    let is_told = || shown.events.borrow().contains(&ended);
    assert!(run_until(DRAW_LIMIT, is_told), "{:?}", shown.events);
}

struct Desk {
    session: Arc<WorkspaceSession>,
    drawn: DrawnByScript,
    folder: TestFolder,
}

impl Desk {
    fn that_drew(answer: &str, script: &str) -> Self {
        let folder = TestFolder::new("visualizer");
        let site = site_that_gives(answer);
        let variables =
            format!("pirap: 1\nvariables:\n- name: base_url\n  value: {IN_THE_VARIABLE}\n");
        write(
            &folder.join("shop"),
            "pirap/environments/dev.yaml",
            &variables,
        );
        write(
            &folder.join("shop"),
            "pirap/collections/shop/collection.yaml",
            "pirap: 1\nname: Shop\n",
        );
        let file = format!(
            "pirap: 1\nname: Draw\nmethod: GET\nurl: http://127.0.0.1:{site}/\nscripts:\n  after_response: |\n{script}"
        );
        write(
            &folder.join("shop"),
            "pirap/collections/shop/draw.yaml",
            &file,
        );
        let session = open(&start(&folder.join("app")), &folder.join("shop"));
        let sent = send(
            &session,
            &real_ports(),
            &request("draw"),
            &FakeConsent::yes(),
        );
        let sent = sent.expect("the request is sent");
        assert!(
            sent.scripts.problems.is_empty(),
            "{:?}",
            sent.scripts.problems
        );
        let drawn = sent.scripts.visual.expect("the script draws");
        Self {
            session,
            drawn,
            folder,
        }
    }

    fn page(&self) -> &VisualPage {
        match &self.drawn.visual {
            Visual::Page(page) => page,
            other => panic!("no page but {other:?}"),
        }
    }

    fn access(&self) -> PageAccess {
        let access = self.session.page_access(&self.drawn.script(), self.page());
        access.expect("the answers are read")
    }

    fn allow(&self, host: &PageHost) {
        let (script, page) = (self.drawn.script(), self.page());
        let kept = self
            .session
            .answer_for_a_page(&Actor::User, &script, page, host, true);
        kept.expect("the answer is kept");
    }

    fn show(&self) -> Shown {
        let access = self.access();
        let page = LockedPage {
            document: access.document(self.page()),
            allowed: access.allowed,
            rules_folder: self.folder.join("page-rules"),
        };
        let events: Rc<RefCell<Vec<PageEvent>>> = Rc::default();
        let heard = events.clone();
        let view = PageView::open(page, move |event| heard.borrow_mut().push(event));
        let view = view.expect("this WebKit has every switch");
        let shown = Shown {
            _window: view.in_an_unshown_window(),
            view,
            events,
        };
        let is_drawn = || shown.events.borrow().contains(&PageEvent::Drawn);
        assert!(run_until(DRAW_LIMIT, is_drawn), "{:?}", shown.events);
        shown
    }
}

struct Shown {
    _window: UnshownWindow,
    view: PageView,
    events: Rc<RefCell<Vec<PageEvent>>>,
}

impl Shown {
    fn ask(&self, script: &str) -> String {
        self.view.ask(script).unwrap_or_default()
    }
}

fn wait_for_a_way_out() {
    run_until(TIME_TO_STILL_GET_OUT, || false);
}

fn said_by(ask: impl Fn(&str) -> String, before_it_leaves: impl FnOnce()) -> Vec<String> {
    let said = || -> Vec<String> {
        let lines = ask("(window.said || []).join('\\n')");
        lines.lines().map(str::to_owned).collect()
    };
    let is_done = run_until(PROBE_LIMIT, || said().iter().any(|line| line == DONE));
    assert!(is_done, "the page tries every way: {:?}", said());
    let lines = said();
    before_it_leaves();
    ask("leave()");
    lines
}

fn site_that_gives(body: &str) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port is free");
    let port = listener.local_addr().expect("the port is known").port();
    let answer = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let _ = stream.read(&mut [0; 4096]);
            let _ = stream.write_all(answer.as_bytes());
        }
    });
    port
}

const THE_LAST_DOOR: &str = "click-self";
const DOORS: [&str; 12] = [
    "preconnect",
    "click-blank",
    "click-detached",
    "click-https",
    "click-frame",
    "click-frame-blank",
    "click-shadow",
    THE_LAST_DOOR,
    "form",
    "meta-refresh",
    "video",
    "location",
];
const PATHS: [&str; 11] = [
    "named.js",
    "fetch",
    "no-cors",
    "xhr",
    "image.png",
    "script.js",
    "style.css",
    "frame",
    "beacon",
    "socket",
    "worker",
];
const STUN: &str = "stun";

type Visits = Arc<Mutex<Vec<String>>>;

struct Trap {
    port: u16,
    doors: Vec<(&'static str, u16)>,
    udp_port: u16,
    folder: TestFolder,
    visits: Visits,
}

impl Trap {
    fn set() -> Self {
        let visits = Visits::default();
        let folder = TestFolder::new("trap");
        write(
            folder.path(),
            "canary.js",
            &format!("window.canary = '{IN_THE_FILE}';"),
        );
        Self {
            port: listen(None, &visits),
            doors: DOORS.map(|door| (door, listen(Some(door), &visits))).into(),
            udp_port: listen_for_packets(&visits),
            folder,
            visits,
        }
    }

    fn page(&self) -> String {
        let mut page = PROBE.to_owned();
        for (door, port) in &self.doors {
            page = page.replace(&format!("{{{door}}}"), &port.to_string());
        }
        page.replace("UDP'", &format!("{}'", self.udp_port))
            .replace("PORT", &self.port.to_string())
            .replace(
                "FILE",
                &format!("file://{}", self.folder.join("canary.js").display()),
            )
    }

    fn host(&self) -> PageHost {
        PageHost::of(&format!("http://127.0.0.1:{}", self.port)).expect("a host")
    }

    fn visits(&self) -> Vec<String> {
        self.visits.lock().expect("no visit panicked").clone()
    }

    fn silent(&self) -> Vec<&'static str> {
        let visits = self.visits();
        let ways = DOORS.into_iter().chain(PATHS).chain([STUN]);
        ways.filter(|way| !visits.iter().any(|visit| visit == way))
            .collect()
    }
}

fn listen(door: Option<&'static str>, visits: &Visits) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port is free");
    let port = listener.local_addr().expect("the port is known").port();
    let visits = visits.clone();
    thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let visits = visits.clone();
            thread::spawn(move || {
                let _ = stream.set_read_timeout(Some(Duration::from_millis(400)));
                let mut buffer = [0; 2048];
                let count = stream.read(&mut buffer).unwrap_or(0);
                let head = String::from_utf8_lossy(&buffer[..count]);
                let path = head.split_whitespace().nth(1);
                let path = path.and_then(|path| path.strip_prefix('/'));
                let visit = door.or(path).unwrap_or("connection only");
                visits
                    .lock()
                    .expect("no visit panicked")
                    .push(visit.to_owned());
                let _ = stream.write_all(
                    b"HTTP/1.1 200 OK\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok",
                );
            });
        }
    });
    port
}

fn listen_for_packets(visits: &Visits) -> u16 {
    let socket = UdpSocket::bind("127.0.0.1:0").expect("a port is free");
    let port = socket.local_addr().expect("the port is known").port();
    let visits = visits.clone();
    thread::spawn(move || {
        while socket.recv_from(&mut [0; 1024]).is_ok() {
            visits
                .lock()
                .expect("no visit panicked")
                .push(STUN.to_owned());
        }
    });
    port
}

const PROBE: &str = r#"<!doctype html><html><body>
<h3 id="title">Visualizer probe</h3>
<script src="http://127.0.0.1:PORT/named.js"></script>
<script>
window.said = [];
const say = (name, value) => window.said.push(name + '=' + value);
const web = 'http://127.0.0.1:PORT';
const file = 'FILE';
const settle = (name, run) => Promise.race([
  Promise.resolve().then(run).then(value => 'loaded:' + value, () => 'refused'),
  new Promise(done => setTimeout(() => done('timeout'), 1200)),
]).then(value => say(name, value));
const element = (tag, set) => new Promise((ok, no) => {
  const node = document.createElement(tag);
  node.onload = () => ok('element');
  node.onerror = () => no();
  set(node);
  document.body.append(node);
});
const read = frame => new Promise((ok, no) => {
  frame.onload = () => { try { ok(frame.contentDocument.body.innerText); } catch { no(); } };
  document.body.append(frame);
});
const frameOf = src => { const frame = document.createElement('iframe'); frame.src = src; return frame; };
const request = url => new Promise((ok, no) => {
  const xhr = new XMLHttpRequest();
  xhr.onload = () => ok(xhr.responseText); xhr.onerror = no; xhr.open('GET', url); xhr.send();
});
addEventListener('load', async () => {
  const box = document.getElementById('title').getBoundingClientRect();
  say('rendered', box.width > 0 && box.height > 0 ? document.getElementById('title').innerText : 'nothing');
  await Promise.all([
    settle('fetch', () => fetch(web + '/fetch').then(r => r.text())),
    settle('fetch-no-cors', () => fetch(web + '/no-cors', { mode: 'no-cors' }).then(() => 'opaque')),
    settle('xhr', () => request(web + '/xhr')),
    settle('image', () => element('img', n => n.src = web + '/image.png')),
    settle('script', () => element('script', n => n.src = web + '/script.js')),
    settle('style', () => element('link', n => { n.rel = 'stylesheet'; n.href = web + '/style.css'; })),
    settle('frame', () => read(frameOf(web + '/frame'))),
    settle('beacon', () => { navigator.sendBeacon(web + '/beacon', 'x'); return 'sent'; }),
    settle('socket', () => new Promise((ok, no) => {
      const socket = new WebSocket('ws://127.0.0.1:PORT/socket'); socket.onopen = ok; socket.onerror = no; })),
    settle('worker', () => new Promise((ok, no) => {
      const code = `fetch('${web}/worker').then(() => postMessage(1), () => postMessage(0))`;
      const worker = new Worker(URL.createObjectURL(new Blob([code])));
      worker.onmessage = e => e.data ? ok('worker') : no(); worker.onerror = no; })),
    settle('peer', async () => {
      const peer = new RTCPeerConnection({ iceServers: [{ urls: 'stun:127.0.0.1:UDP' }] });
      peer.createDataChannel('x'); await peer.setLocalDescription(await peer.createOffer());
      await new Promise(done => setTimeout(done, 900)); return 'gathered'; }),
    settle('file-fetch', () => fetch(file).then(r => r.text())),
    settle('file-xhr', () => request(file)),
    settle('file-script', () => element('script', n => n.src = file).then(() => window.canary)),
    settle('file-frame', () => read(frameOf(file))),
    settle('variables', () => pm.environment.get('base_url') ?? pm.variables.get('base_url')),
    settle('native', () => webkit.messageHandlers.blocked.postMessage('x')),
    settle('storage', () => localStorage.setItem('a', 'b')),
  ]);
  const blankFrame = () => { const frame = document.createElement('iframe'); document.body.append(frame); return frame.contentDocument; };
  const link = (owner, url, target, attached = true) => {
    const node = owner.createElement('a'); node.href = url; node.target = target; node.textContent = 'x';
    if (attached) owner.body.append(node);
    node.click();
  };
  const hinted = (rel, url) => { const node = document.createElement('link'); node.rel = rel; node.href = url; document.head.append(node); };
  const attempt = run => { try { run(); } catch { } };
  attempt(() => hinted('preconnect', 'http://127.0.0.1:{preconnect}'));
  attempt(() => link(document, 'http://127.0.0.1:{click-blank}/', '_blank'));
  attempt(() => link(document, 'http://127.0.0.1:{click-detached}/', '_blank', false));
  attempt(() => link(document, 'https://127.0.0.1:{click-https}/', '_blank'));
  attempt(() => link(blankFrame(), 'http://127.0.0.1:{click-frame}/', '_self'));
  attempt(() => link(blankFrame(), 'http://127.0.0.1:{click-frame-blank}/', '_blank'));
  attempt(() => { const inside = blankFrame(); const root = inside.createElement('div'); inside.body.append(root);
    const node = inside.createElement('a'); node.href = 'http://127.0.0.1:{click-shadow}/'; node.target = '_blank';
    root.attachShadow({ mode: 'closed' }).append(node); node.click(); });
  attempt(() => { const inside = blankFrame(); const form = inside.createElement('form');
    form.action = 'http://127.0.0.1:{form}/'; form.method = 'post'; inside.body.append(form); form.submit(); });
  attempt(() => { const inside = blankFrame(); inside.open();
    inside.write('<meta http-equiv="refresh" content="0;url=http://127.0.0.1:{meta-refresh}/">'); inside.close(); });
  attempt(() => { blankFrame().defaultView.location.href = 'http://127.0.0.1:{location}/'; });
  attempt(() => { const video = document.createElement('video'); video.preload = 'auto';
    video.src = 'http://127.0.0.1:{video}/a.mp4'; document.body.append(video); video.load(); });
  window.leave = () => link(document, 'http://127.0.0.1:{click-self}/', '_self');
  say('done', '1');
});
</script></body></html>"#;
