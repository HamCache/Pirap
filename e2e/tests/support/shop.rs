use std::io::{ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use pirap_application::ports::StopSwitch;
use pirap_application::session::WorkspaceSession;
use pirap_application::testing::{FakeConsent, send_ports};
use pirap_application::{SendPorts, SendProblem, SentAnswer};
use pirap_domain::{Actor, DocPath};
use pirap_net::Http;
use pirap_script::QuickJs;
use serde_json::{Value, json};

use super::write;

pub const SESSION: &str = "q7Rv2Lm9Xc4Tz8Kp1Wd6Hs3B";
pub const VISITOR: &str = "Jn5Gy0Ua8Ef3Qk7Vb2Mx9Zt4";
pub const LOGIN: &str = "Pw4Hd8Sk1Yr6Cn3Ft9Jv2Lz7";
pub const COOKIE: &str = "Bx6Tm2Wq9Gc5Rs1Dn8Kf4Vh3";
pub const ORDER_ID: u64 = 104_277;

const LONGEST_READ: Duration = Duration::from_secs(20);

#[derive(Debug, Clone)]
pub struct Received {
    pub method: String,
    pub path: String,
    pub headers: Vec<(String, String)>,
    pub body: Value,
}

impl Received {
    pub fn header(&self, name: &str) -> &str {
        let found = self.headers.iter().find(|(header, _)| header == name);
        found.map_or("", |(_, value)| value)
    }

    fn may_come_in(&self) -> bool {
        self.header("authorization") == format!("Bearer {SESSION}")
    }
}

#[derive(Clone)]
pub struct Shop {
    pub address: SocketAddr,
    received: Arc<Mutex<Vec<Received>>>,
}

impl Shop {
    pub fn open() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port is free");
        let address = listener.local_addr().expect("the port is known");
        let received = Arc::new(Mutex::new(Vec::new()));
        let shop = Self { address, received };
        let its_received = shop.received.clone();
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let received = its_received.clone();
                thread::spawn(move || serve(stream, &received));
            }
        });
        shop
    }

    pub fn url(&self) -> String {
        format!("http://{}", self.address)
    }

    pub fn received(&self) -> Vec<Received> {
        self.received.lock().expect("no request panicked").clone()
    }

    pub fn paths(&self) -> Vec<String> {
        let received = self.received().into_iter();
        received
            .map(|one| format!("{} {}", one.method, one.path))
            .collect()
    }
}

fn serve(mut stream: TcpStream, received: &Mutex<Vec<Received>>) {
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(LONGEST_READ));
    let mut bytes = Vec::new();
    while let Some(request) = next_request(&mut stream, &mut bytes) {
        let (status, more, body) = answer(&request);
        received.lock().expect("no request panicked").push(request);
        let body = body.to_string();
        let head = format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\n{more}Content-Length: {}\r\n\r\n",
            body.len()
        );
        if stream
            .write_all(format!("{head}{body}").as_bytes())
            .is_err()
        {
            return;
        }
    }
}

fn next_request(stream: &mut TcpStream, bytes: &mut Vec<u8>) -> Option<Received> {
    let mut block = [0; 4096];
    loop {
        if let Some((request, length)) = parse(bytes) {
            bytes.drain(..length);
            return Some(request);
        }
        match stream.read(&mut block) {
            Ok(0) => return None,
            Ok(count) => bytes.extend_from_slice(&block[..count]),
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
}

fn parse(bytes: &[u8]) -> Option<(Received, usize)> {
    let end = bytes.windows(4).position(|four| four == b"\r\n\r\n")?;
    let head = String::from_utf8_lossy(&bytes[..end]);
    let mut lines = head.lines();
    let mut start = lines.next()?.split(' ');
    let (method, path) = (start.next()?.to_owned(), start.next()?.to_owned());
    let headers: Vec<(String, String)> = lines
        .filter_map(|line| line.split_once(": "))
        .map(|(name, value)| (name.to_ascii_lowercase(), value.to_owned()))
        .collect();
    let length = headers.iter().find(|(name, _)| name == "content-length");
    let length = length.map_or(0, |(_, value)| value.parse().unwrap_or(0));
    let body = bytes.get(end + 4..end + 4 + length)?;
    let body = serde_json::from_slice(body)
        .unwrap_or_else(|_| Value::from(String::from_utf8_lossy(body).into_owned()));
    let request = Received {
        method,
        path,
        headers,
        body,
    };
    Some((request, end + 4 + length))
}

fn answer(request: &Received) -> (&'static str, String, Value) {
    let nothing = String::new();
    match (request.method.as_str(), request.path.as_str()) {
        ("POST", "/users") => {
            let user =
                json!({ "id": 7, "name": request.body["name"], "email": request.body["email"] });
            ("201 Created", nothing, user)
        }
        ("POST", "/login") => {
            let tokens = json!({ "token": SESSION, "visitor": VISITOR });
            let cookie = format!("Set-Cookie: basket={COOKIE}; Path=/\r\n");
            ("200 OK", cookie, tokens)
        }
        ("POST", "/oauth/token") => {
            let token =
                json!({ "access_token": LOGIN, "token_type": "Bearer", "expires_in": 3600 });
            ("200 OK", nothing, token)
        }
        ("GET", path) if path.starts_with("/open") => {
            ("200 OK", nothing, json!({ "headers": request.headers }))
        }
        (_, path) if path.starts_with("/orders") && !request.may_come_in() => (
            "401 Unauthorized",
            nothing,
            json!({ "error": "log in first" }),
        ),
        ("POST", "/orders") => {
            let order = json!({
                "id": ORDER_ID, "status": "pending", "total": 129.5,
                "user_id": request.body["user_id"], "items": request.body["items"],
            });
            ("201 Created", nothing, order)
        }
        ("GET", path) if path == format!("/orders/{ORDER_ID}") => {
            let order = json!({ "id": ORDER_ID, "status": "pending" });
            ("200 OK", nothing, order)
        }
        _ => ("404 Not Found", nothing, json!({ "error": "not found" })),
    }
}

pub fn real_ports() -> SendPorts {
    SendPorts {
        sender: Arc::new(Http::new().expect("the client starts")),
        scripts: Arc::new(QuickJs),
        ..send_ports()
    }
}

pub fn send(
    session: &WorkspaceSession,
    ports: &SendPorts,
    document: &DocPath,
    consent: &FakeConsent,
) -> Result<SentAnswer, SendProblem> {
    let stop = StopSwitch::default();
    session.send(ports, document, &Actor::User, consent, &stop)
}

pub fn request(name: &str) -> DocPath {
    let path = format!("collections/shop/{name}.yaml");
    path.parse().expect("a valid path")
}

pub fn write_the_requests(root: &Path, shop: &Shop) {
    let files = [
        (
            "environments/dev.yaml",
            format!(
                "pirap: 1\nvariables:\n- name: base_url\n  value: {}\n",
                shop.url()
            ),
        ),
        ("collections/shop/collection.yaml", COLLECTION.to_owned()),
        ("collections/shop/sign-up.yaml", SIGN_UP.to_owned()),
        ("collections/shop/log-in.yaml", LOG_IN.to_owned()),
        ("collections/shop/create-order.yaml", CREATE.to_owned()),
        ("collections/shop/get-order.yaml", GET.to_owned()),
    ];
    for (file, text) in files {
        write(root, &format!("pirap/{file}"), &text);
    }
}

const COLLECTION: &str = "\
pirap: 1
name: Shop
auth:
  type: bearer
  token: '{{session}}'
scripts:
  after_response: |
    pm.test('the server is well', () => pm.expect(pm.response.code).to.be.below(500));
";

const SIGN_UP: &str = "\
pirap: 1
name: Sign up
method: POST
url: '{{base_url}}/users'
auth:
  type: none
body:
  kind: raw
  language: json
  text: '{\"name\": \"{{user}}\", \"email\": \"{{user}}-{{$timestamp}}@example.test\"}'
scripts:
  before_request: |
    pm.environment.set('user', 'ann');
  after_response: |
    const user = pm.response.json();
    pm.test('is created', () => pm.response.to.have.status(201));
    pm.test('has the name', () => pm.expect(user.name).to.eql(pm.environment.get('user')));
    pm.collectionVariables.set('user_id', user.id);
";

const LOG_IN: &str = "\
pirap: 1
name: Log in
method: POST
url: '{{base_url}}/login'
auth:
  type: none
body:
  kind: raw
  language: json
  text: '{\"name\": \"{{user}}\"}'
scripts:
  after_response: |
    const { token, visitor } = pm.response.json();
    pm.test('has a token', () => pm.expect(token).to.be.a('string').and.not.empty);
    pm.environment.set('session', token);
    pm.collectionVariables.set('visitor', visitor);
    pm.globals.set('visitor', visitor);
    console.log('logged in with', token);
";

const CREATE: &str = "\
pirap: 1
name: Create order
method: POST
url: '{{base_url}}/orders'
body:
  kind: raw
  language: json
  text: '{\"user_id\": {{user_id}}, \"items\": [{\"sku\": \"mug\", \"qty\": 2}]}'
scripts:
  after_response: |
    const order = pm.response.json();
    pm.test('is created', () => pm.response.to.have.status(201));
    pm.test('has the shape', () => pm.response.to.have.jsonSchema({
      type: 'object', required: ['id', 'status', 'items'],
      properties: { id: { type: 'integer' }, items: { type: 'array', minItems: 1 } } }));
    pm.test('is for the user', () => pm.expect(String(order.user_id)).to.eql(String(pm.variables.get('user_id'))));
    pm.environment.set('order_id', order.id);
";

const GET: &str = "\
pirap: 1
name: Get order
method: GET
url: '{{base_url}}/orders/{{order_id}}'
scripts:
  after_response: |
    const order = pm.response.json();
    pm.test('is the same order', () => pm.expect(String(order.id)).to.eql(String(pm.environment.get('order_id'))));
    pm.test('is paid', () => {
      pm.expect(order.status).to.eql('paid');
    });
";
