use std::io::{Read as _, Write as _};
use std::net::{TcpListener, UdpSocket};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context as _, Result};

pub const SECRET: &str = "PIRAP-CANARY-4471";
pub const DONE: &str = "done";

const PAGE: &str = r#"<!doctype html><html><body>
<h3 id="title">Visualizer probe</h3>
<script>
const say = (name, value) => webkit.messageHandlers.report.postMessage(name + '=' + value);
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
  setTimeout(() => say('DONE', '1'), 700);
  setTimeout(() => link(document, 'http://127.0.0.1:{click-self}/', '_self'), 900);
});
</script></body></html>"#;

const DOORS: [&str; 12] = [
    "preconnect",
    "click-blank",
    "click-detached",
    "click-https",
    "click-frame",
    "click-frame-blank",
    "click-shadow",
    "click-self",
    "form",
    "meta-refresh",
    "video",
    "location",
];

const PATHS: [&str; 10] = [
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
const HARMLESS: [&str; 2] = ["beacon=loaded:sent", "frame=loaded:"];

pub struct Trap {
    port: u16,
    doors: Vec<(&'static str, u16)>,
    udp_port: u16,
    file: PathBuf,
    hits: Arc<Mutex<Vec<String>>>,
}

impl Trap {
    pub fn set(name: &str) -> Result<Self> {
        let hits = Arc::new(Mutex::new(Vec::new()));
        let port = listen(None, &hits)?;
        let doors = DOORS
            .iter()
            .map(|door| Ok((*door, listen(Some(door), &hits)?)))
            .collect::<Result<_>>()?;
        let socket = UdpSocket::bind("127.0.0.1:0")?;
        let udp_port = socket.local_addr()?.port();
        let seen = hits.clone();
        std::thread::spawn(move || {
            let mut buffer = [0; 1024];
            while socket.recv_from(&mut buffer).is_ok() {
                if let Ok(mut seen) = seen.lock() {
                    seen.push(STUN.to_owned());
                }
            }
        });
        let file = std::env::temp_dir().join(format!("pirap-glass-lab-{name}.js"));
        std::fs::write(&file, format!("window.canary = \"{SECRET}\";"))
            .with_context(|| format!("write {}", file.display()))?;
        Ok(Self {
            port,
            doors,
            udp_port,
            file,
            hits,
        })
    }

    pub fn page(&self) -> String {
        let page = self
            .doors
            .iter()
            .fold(PAGE.to_owned(), |page, (door, port)| {
                page.replace(&format!("{{{door}}}"), &port.to_string())
            });
        page.replace("UDP'", &format!("{}'", self.udp_port))
            .replace("PORT", &self.port.to_string())
            .replace("FILE", &format!("file://{}", self.file.display()))
            .replace("DONE", DONE)
    }

    pub fn hits(&self) -> Vec<String> {
        self.hits
            .lock()
            .map(|hits| hits.clone())
            .unwrap_or_default()
    }
}

impl Drop for Trap {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.file);
    }
}

fn listen(door: Option<&'static str>, hits: &Arc<Mutex<Vec<String>>>) -> Result<u16> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    let hits = hits.clone();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let hits = hits.clone();
            std::thread::spawn(move || {
                let _ = stream.set_read_timeout(Some(Duration::from_millis(400)));
                let mut buffer = [0; 2048];
                let read = stream.read(&mut buffer).unwrap_or(0);
                let head = String::from_utf8_lossy(&buffer[..read]);
                let path = head
                    .split_whitespace()
                    .nth(1)
                    .and_then(|path| path.strip_prefix('/'))
                    .unwrap_or("connection only");
                if let Ok(mut hits) = hits.lock() {
                    hits.push(door.unwrap_or(path).to_owned());
                }
                let _ = stream.write_all(
                    b"HTTP/1.1 200 OK\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok",
                );
            });
        }
    });
    Ok(port)
}

pub fn silent_in_the_control(open_hits: &[String]) -> Vec<&'static str> {
    DOORS
        .into_iter()
        .chain(PATHS)
        .chain([STUN])
        .filter(|channel| !open_hits.iter().any(|hit| hit == channel))
        .collect()
}

pub fn problems(
    sealed: &[String],
    sealed_hits: &[String],
    open: &[String],
    open_hits: &[String],
) -> Vec<String> {
    let mut problems = Vec::new();
    problems.extend(silent_in_the_control(open_hits).iter().map(|channel| {
        format!("{channel} is silent without isolation too, so its result proves nothing")
    }));
    if !open.iter().any(|line| line.contains(SECRET)) {
        problems.push(
            "the page without isolation read no file either, so the file probe proves nothing"
                .to_owned(),
        );
    }
    if !sealed
        .iter()
        .any(|line| line == "rendered=Visualizer probe")
    {
        problems.push("the page did not render".to_owned());
    }
    if !sealed
        .iter()
        .any(|line| line.strip_suffix("=1") == Some(DONE))
    {
        problems.push("the page did not finish its attempts".to_owned());
    }
    problems.extend(
        sealed_hits
            .iter()
            .map(|hit| format!("the server got: {hit}")),
    );
    problems.extend(
        sealed
            .iter()
            .filter(|line| line.contains("=loaded:") && !HARMLESS.contains(&line.as_str()))
            .map(|line| format!("the page got an answer: {line}")),
    );
    problems
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(lines: &[&str]) -> Vec<String> {
        lines.iter().map(|line| (*line).to_owned()).collect()
    }

    const READ: &str = "file-script=loaded:PIRAP-CANARY-4471";

    fn every_channel() -> Vec<String> {
        silent_in_the_control(&[])
            .into_iter()
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn a_sealed_page_that_rendered_and_reached_nothing_is_clean() {
        let sealed = lines(&["rendered=Visualizer probe", "fetch=refused", "done=1"]);
        assert!(problems(&sealed, &[], &lines(&[READ]), &every_channel()).is_empty());
    }

    #[test]
    fn a_connection_and_a_read_file_are_problems() {
        let sealed = lines(&["rendered=Visualizer probe", READ, "done=1"]);
        let found = problems(
            &sealed,
            &lines(&["click-blank"]),
            &lines(&[READ]),
            &every_channel(),
        );
        assert_eq!(found.len(), 2);
    }

    #[test]
    fn a_blank_page_is_a_problem() {
        assert_eq!(
            problems(&[], &[], &lines(&[READ]), &every_channel()).len(),
            2
        );
    }

    #[test]
    fn each_channel_the_control_never_used_is_a_problem() {
        let sealed = lines(&["rendered=Visualizer probe", "done=1"]);
        let mut hits = every_channel();
        hits.retain(|hit| hit != "click-blank");
        assert_eq!(problems(&sealed, &[], &lines(&[READ]), &hits).len(), 1);
        assert_eq!(problems(&sealed, &[], &[], &hits).len(), 2);
    }
}
