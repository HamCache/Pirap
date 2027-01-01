use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;

use pirap_application::ports::{
    Answer, CookieJar, ScriptHost, ScriptInfo, ScriptLevel, ScriptLimits, ScriptLine, ScriptMoment,
    ScriptOrder, ScriptRunner, ScriptValue, SecretHider, Sent, StopSwitch, Timings, ValueChange,
    VaultCall, VaultRefusal,
};
use pirap_application::testing::FakeConsent;
use pirap_domain::request::Request;
use pirap_domain::{Level, SecretValue};
use pirap_script::QuickJs;

use crate::fixture::{Fixture, document};
use crate::rows::{repeat, silent, timed};
use crate::support::shop::{Shop, real_ports, request, send};
use crate::support::write;

const ROUNDS: usize = 200;
const ITEMS: usize = 200;
const SCRIPT: &str = "\
pm.test('is ok', () => pm.response.to.have.status(200));
const { items } = pm.response.json();
pm.test('has every item', () => pm.expect(items).to.have.lengthOf(200));
pm.test('has the shape', () => pm.response.to.have.jsonSchema({ type: 'object', required: ['items'],
  properties: { items: { type: 'array', items: { type: 'object', required: ['id', 'name'] } } } }));
pm.environment.set('order_id', items[0].id);
console.log('saved', pm.environment.get('order_id'));
";

struct Nobody;

impl SecretHider for Nobody {
    fn hide(&self, text: String) -> String {
        text
    }
}

impl ScriptHost for Nobody {
    fn send(&self, _: &Request, _: &[ValueChange], _: &StopSwitch) -> Result<Answer, String> {
        Err("this script sends nothing".to_owned())
    }

    fn cookies(&self) -> Option<Arc<dyn CookieJar>> {
        None
    }

    fn secrets(&self) -> Arc<dyn SecretHider> {
        Arc::new(Self)
    }

    fn use_the_vault(
        &self,
        _: &VaultCall,
        _: &StopSwitch,
    ) -> Result<Option<SecretValue>, VaultRefusal> {
        Err(VaultRefusal::NotAllowed)
    }

    fn print(&self, _: ScriptLine) {}
}

fn a_list_of_items() -> Answer {
    let items = (0..ITEMS).map(|id| format!("{{\"id\":{id},\"name\":\"item {id}\"}}"));
    let body = format!("{{\"items\":[{}]}}", items.collect::<Vec<_>>().join(","));
    Answer {
        status: 200,
        reason: "OK".to_owned(),
        http: "HTTP/1.1".to_owned(),
        headers: vec![("Content-Type".to_owned(), "application/json".to_owned())],
        body_size: u64::try_from(body.len()).unwrap(),
        body: body.into_bytes(),
        is_body_cut: false,
        is_maybe_incomplete: false,
        timings: Timings::default(),
        hops: Vec::new(),
        sent: Sent {
            method: "GET".to_owned(),
            url: "http://127.0.0.1/".to_owned(),
            headers: Vec::new(),
            body_size: 0,
        },
        remote: None,
        tls: None,
    }
}

pub fn script(_: &Fixture) -> Vec<f64> {
    let variable = |number: usize| {
        let value = ScriptValue::from(format!("value {number}"));
        (format!("variable_{number}"), value)
    };
    let level = |level: Level| ScriptLevel {
        level,
        values: (0..20).map(variable).collect(),
    };
    let order = ScriptOrder {
        name: "Orders".to_owned(),
        source: SCRIPT.to_owned(),
        moment: ScriptMoment::AfterAnswer,
        request: Request::default(),
        answer: Some(Arc::new(a_list_of_items())),
        levels_nearest_first: vec![level(Level::Environment), level(Level::Global)],
        info: ScriptInfo::default(),
        limits: ScriptLimits::default(),
    };
    repeat(ROUNDS, |_| {
        let (took, outcome) = timed(|| QuickJs.run(&order, &Nobody, &StopSwitch::default()));
        assert_eq!((outcome.error, outcome.tests.len()), (None, 3));
        took
    })
}

struct BareClient(TcpStream);

impl BareClient {
    fn at(shop: &Shop) -> Self {
        let stream = TcpStream::connect(shop.address).unwrap();
        stream.set_nodelay(true).unwrap();
        Self(stream)
    }

    fn get(&mut self, path: &str, shop: &Shop) {
        let host = shop.address;
        let head = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nAccept: */*\r\n\r\n");
        self.0.write_all(head.as_bytes()).unwrap();
        let mut answer = Vec::new();
        let mut block = [0; 8192];
        while !is_whole(&answer) {
            let count = self.0.read(&mut block).unwrap();
            assert!(count > 0, "the server hung up");
            answer.extend_from_slice(&block[..count]);
        }
    }
}

fn is_whole(answer: &[u8]) -> bool {
    let Some(end) = answer.windows(4).position(|four| four == b"\r\n\r\n") else {
        return false;
    };
    let head = String::from_utf8_lossy(&answer[..end]);
    let length = head
        .lines()
        .find_map(|line| line.strip_prefix("Content-Length: "));
    answer.len() >= end + 4 + length.unwrap().parse::<usize>().unwrap()
}

pub fn send_overhead(fixture: &Fixture) -> Vec<f64> {
    let shop = Shop::open();
    let root = fixture.root();
    let collections = root.as_path().join("pirap/collections");
    write(
        root.as_path(),
        "pirap/collections/shop/open.yaml",
        &format!(
            "pirap: 1\nname: Open\nurl: '{}/open/{{{{variable_1}}}}'\n",
            shop.url()
        ),
    );
    let session = silent(fixture);
    let environment = Some(&document(3));
    session
        .switch_environment(environment, &pirap_domain::Actor::User)
        .unwrap();
    let (ports, consent) = (real_ports(), FakeConsent::yes());
    let mut bare = BareClient::at(&shop);
    let send_once = || send(&session, &ports, &request("open"), &consent).unwrap();
    assert_eq!(send_once().answer.status, 200);
    let took = repeat(ROUNDS, |_| {
        let (with_nothing, ()) = timed(|| bare.get("/open/main-3-1", &shop));
        let (with_pirap, sent) = timed(send_once);
        assert_eq!(sent.answer.status, 200);
        (with_pirap - with_nothing).max(0.0)
    });
    drop(session);
    fs::remove_dir_all(collections).unwrap();
    took
}
