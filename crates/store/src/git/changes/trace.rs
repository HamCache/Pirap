use std::path::Path;

use serde_json::Value;

const HOOKS_THAT_REFUSE: [&str; 5] = [
    "pre-commit",
    "prepare-commit-msg",
    "commit-msg",
    "pre-merge-commit",
    "reference-transaction",
];

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Culprit {
    Hook(String),
    Signing,
}

pub(super) fn culprit(trace: &Path) -> Option<Culprit> {
    find(&std::fs::read_to_string(trace).ok()?)
}

fn find(trace: &str) -> Option<Culprit> {
    let events: Vec<Value> = trace
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .filter(|event: &Value| {
            let session = event["sid"].as_str();
            session.is_some_and(|session| !session.contains('/'))
        })
        .collect();
    let failed = events.iter().filter(|event| {
        event["event"] == "child_exit" && event["code"].as_i64().is_some_and(|code| code != 0)
    });
    failed
        .filter_map(|exit| {
            let mut started = events.iter();
            started.find(|event| {
                event["event"] == "child_start" && event["child_id"] == exit["child_id"]
            })
        })
        .find_map(|child| {
            if child["child_class"] == "hook" {
                let hook = child["hook_name"].as_str()?;
                return HOOKS_THAT_REFUSE
                    .contains(&hook)
                    .then(|| Culprit::Hook(hook.to_owned()));
            }
            let arguments: Vec<&str> = child["argv"]
                .as_array()?
                .iter()
                .filter_map(Value::as_str)
                .collect();
            let signs = arguments.contains(&"-bsau") || arguments.contains(&"sign");
            signs.then_some(Culprit::Signing)
        })
}
