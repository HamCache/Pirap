use std::collections::BTreeMap;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};

use pirap_application::ports::{
    Answer, CookieJar, ScriptHost, ScriptInfo, ScriptLevel, ScriptLimits, ScriptLine, ScriptMoment,
    ScriptOrder, ScriptRunner, SecretHider, Sent, StopSwitch, Timings, ValueChange, VaultCall,
    VaultRefusal,
};
use pirap_domain::request::Request;
use pirap_domain::{Level, SecretValue};
use pirap_script::QuickJs;

const RUNS: usize = 300;
const BUDGET: Duration = Duration::from_millis(20);
const SCRIPTS: [(&str, &str); 4] = [
    (
        "variables",
        "pm.environment.set('token', pm.response.json().items[0].id); console.log('saved');",
    ),
    (
        "tests",
        "pm.test('status', () => pm.response.to.have.status(200));\n\
         pm.test('items', () => pm.expect(pm.response.json().items).to.have.lengthOf(200));",
    ),
    (
        "schema",
        "pm.test('schema', () => pm.response.to.have.jsonSchema({ type: 'object', required: ['items'],\n\
         properties: { items: { type: 'array', items: { type: 'object', required: ['id'] } } } }));",
    ),
    (
        "every library",
        "const lodash = require('lodash');\n\
         pm.test('status', () => pm.response.to.have.status(200));\n\
         pm.test('schema', () => pm.response.to.have.jsonSchema({ type: 'object' }));\n\
         pm.environment.set('at', moment().format()); pm.environment.set('hash', CryptoJS.SHA256('text').toString());\n\
         console.log(_.pluck(pm.response.json().items, 'id').length, lodash.map(pm.response.json().items, 'id').length);",
    ),
];

struct Silent;

struct NoSecrets;

impl SecretHider for NoSecrets {
    fn hide(&self, text: String) -> String {
        text
    }
}

impl ScriptHost for Silent {
    fn send(&self, _: &Request, _: &[ValueChange], _: &StopSwitch) -> Result<Answer, String> {
        Err("nothing answers here".to_owned())
    }

    fn cookies(&self) -> Option<Arc<dyn CookieJar>> {
        None
    }

    fn secrets(&self) -> Arc<dyn SecretHider> {
        Arc::new(NoSecrets)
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

fn answer() -> Answer {
    let items: Vec<String> = (0..200)
        .map(|id| format!("{{\"id\":{id},\"name\":\"item {id}\"}}"))
        .collect();
    let body = format!("{{\"items\":[{}]}}", items.join(","));
    Answer {
        status: 200,
        reason: "OK".to_owned(),
        http: "HTTP/1.1".to_owned(),
        headers: vec![("Content-Type".to_owned(), "application/json".to_owned())],
        body_size: body.len() as u64,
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

fn main() -> ExitCode {
    let answer = Arc::new(answer());
    let mut is_fast = true;
    for (name, source) in SCRIPTS {
        let order = ScriptOrder {
            name: name.to_owned(),
            source: source.to_owned(),
            moment: ScriptMoment::AfterAnswer,
            request: Request::default(),
            answer: Some(Arc::clone(&answer)),
            levels_nearest_first: vec![ScriptLevel {
                level: Level::Environment,
                values: BTreeMap::from([("host".to_owned(), "a.test".into())]),
            }],
            info: ScriptInfo::default(),
            limits: ScriptLimits::default(),
        };
        let mut times = Vec::with_capacity(RUNS);
        for _ in 0..=RUNS {
            let start = Instant::now();
            let outcome = QuickJs.run(&order, &Silent, &StopSwitch::default());
            times.push(start.elapsed());
            if let Some(error) = outcome.error {
                eprintln!("speed: {name}: {error}");
                return ExitCode::FAILURE;
            }
        }
        let first = times.remove(0);
        times.sort();
        let (median, p95) = (times[RUNS / 2], times[RUNS * 95 / 100]);
        is_fast &= p95 <= BUDGET;
        println!("{name}: first {first:.1?}, median {median:.1?}, p95 {p95:.1?}");
    }
    if is_fast {
        ExitCode::SUCCESS
    } else {
        eprintln!("speed: a p95 is over {BUDGET:?}");
        ExitCode::FAILURE
    }
}
