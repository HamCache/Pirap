use pirap_application::ports::ScriptMoment;
use pirap_domain::{HeaderEntry, SecretValue};
use pirap_text::Msg;

use super::{asking, create, in_orders};
use crate::screens::request::model::{
    GuardedField, GuardedValue, Question, RequestGuard, RequestModel, RequestNotice, Spot, ToFix,
};

const OPS_LINE: &str = "pm.variables.set(\"ops_key\", \"made-up-4242424242\")";
const DOCS: &str =
    "# Create order\n\nCreates an order from the cart.\n\nTry it: `X-Api-Key: ••••••••`\n";
const NOTE: &str = "Ask ops. Old key: ••••••••";
const SCRIPT: &str = "pm.test(\"created\", () => {\n    pm.response.to.have.status(201);\n});\n\nconst order = pm.response.json();\npm.variables.set(\"order_id\", order.id);\n";

fn named(text: &str) -> Msg {
    Msg::RequestGuardName {
        name: text.to_owned(),
    }
}

fn movable(kind: &str, name: &str, becomes: &'static str) -> GuardedField {
    GuardedField {
        kind: named(kind),
        name: named(name),
        values: vec![GuardedValue {
            secret: SecretValue::new("made-up-4242424242"),
            becomes: Some(becomes.into()),
        }],
        lines: Vec::new(),
        spot: None,
        can_be_moved: true,
    }
}

fn stuck(kind: Msg, name: Msg, line: (usize, &str), spot: Spot) -> GuardedField {
    GuardedField {
        kind,
        name,
        values: Vec::new(),
        lines: vec![(line.0, line.1.to_owned().into())],
        spot: Some(spot),
        can_be_moved: false,
    }
}

const SPOTS: [Spot; 3] = [
    Spot::Script {
        moment: ScriptMoment::AfterAnswer,
        line: 7,
    },
    Spot::Docs { line: 5 },
    Spot::HeaderNote { row: 2 },
];

fn in_the_script() -> GuardedField {
    let name = Msg::RequestGuardInLine {
        moment: "Post-response".to_owned(),
        line: "7".to_owned(),
    };
    let line = (7, "pm.variables.set(\"ops_key\", \"••••••••\")");
    stuck(named("Script"), name, line, SPOTS[0])
}

fn in_the_docs() -> GuardedField {
    let name = Msg::RequestGuardLine {
        line: "5".to_owned(),
    };
    let line = (5, "Try it: `X-Api-Key: ••••••••`");
    stuck(named("Docs"), name, line, SPOTS[1])
}

fn in_a_note() -> GuardedField {
    let name = Msg::RequestGuardRow {
        section: "Headers".to_owned(),
        row: "3".to_owned(),
    };
    let line = (1, NOTE);
    stuck(Msg::RequestGuardDescription, name, line, SPOTS[2])
}

fn moved_fields() -> [GuardedField; 2] {
    [
        movable("Header", "X-Api-Key", "{{x_api_key}}"),
        movable("Body", "partner_key", "{{partner_key}}"),
    ]
}

fn window(values: Vec<GuardedField>) -> RequestModel {
    asking(Question::Guard(RequestGuard {
        path: in_orders("create-order"),
        file: "create-order.yaml".into(),
        group: "Orders".into(),
        values,
        moves_first: true,
    }))
}

pub(super) fn only_movable() -> RequestModel {
    window(moved_fields().into())
}

pub(super) fn mixed() -> RequestModel {
    let stuck = [in_the_script(), in_the_docs(), in_a_note()];
    window(moved_fields().into_iter().chain(stuck).collect())
}

pub(super) fn only_stuck() -> RequestModel {
    window(vec![in_the_script()])
}

pub(super) fn to_fix(at: usize) -> RequestModel {
    let mut model = create();
    if let Some(page) = &mut model.page {
        page.request.scripts.after_response = format!("{SCRIPT}{OPS_LINE}");
        page.request.docs = DOCS.to_owned();
        let mut note = HeaderEntry::new("X-Client", "shop");
        note.description = NOTE.to_owned();
        page.request.headers.push(HeaderEntry::new("Accept", "*/*"));
        page.request.headers.push(note);
        let row = page.request.headers.len() - 1;
        let places = [SPOTS[0], SPOTS[1], Spot::HeaderNote { row }];
        model.notice = Some(RequestNotice::ToFix(ToFix {
            number: 1 + at as u64,
            first: at,
            moved: 2,
            group: "Orders".into(),
            places: places.map(Some).into(),
        }));
    }
    model
}
