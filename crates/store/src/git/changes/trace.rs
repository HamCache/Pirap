use std::path::Path;

use serde_json::Value;

const HOOKS_THAT_REFUSE: [&str; 5] = [
    "pre-commit",
    "prepare-commit-msg",
    "commit-msg",
    "pre-merge-commit",
    "reference-transaction",
];

const HOOKS_BEFORE_THE_COMMIT: [&str; 3] = ["pre-commit", "prepare-commit-msg", "commit-msg"];

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Culprit {
    Hook(String),
    Signing,
}

pub(super) fn culprit(trace: &Path) -> Option<Culprit> {
    find(&std::fs::read_to_string(trace).ok()?)
}

pub(super) fn has_come_to_the_post_commit_hook(trace: &Path) -> bool {
    std::fs::read_to_string(trace).is_ok_and(|trace| {
        events_of_the_commit(&trace)
            .iter()
            .any(|event| event["event"] == "child_start" && event["hook_name"] == "post-commit")
    })
}

pub(super) fn a_hook_has_not_let_it_pass(trace: &Path) -> bool {
    let trace = std::fs::read_to_string(trace).unwrap_or_default();
    let events = events_of_the_commit(&trace);
    let has_passed = |child: &Value| {
        events.iter().any(|event| {
            event["event"] == "child_exit" && event["child_id"] == *child && event["code"] == 0
        })
    };
    events.iter().any(|event| {
        let hook = event["hook_name"].as_str();
        event["event"] == "child_start"
            && hook.is_some_and(|hook| HOOKS_BEFORE_THE_COMMIT.contains(&hook))
            && !has_passed(&event["child_id"])
    })
}

fn events_of_the_commit(trace: &str) -> Vec<Value> {
    trace
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .filter(|event: &Value| {
            let session = event["sid"].as_str();
            session.is_some_and(|session| !session.contains('/'))
        })
        .collect()
}

fn find(trace: &str) -> Option<Culprit> {
    let events = events_of_the_commit(trace);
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
