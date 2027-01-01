use pirap_application::ports::{ScriptError, ScriptFault, ScriptMoment, ScriptPlace};
use pirap_application::{ScriptReport, SendProblem, StoppedByScript, WhyStopped};

use super::changed;
use crate::screens::request::model::{Page, RequestModel};
use crate::screens::request::outcome::Reply;

const AFTER: &str = "const order = pm.response.json();\n\npm.test(\"order created\", () => {\n  pm.expect(pm.response.code).to.equal(201);\n});\npm.environment.set(\"order_id\", order.id);";

fn scripted(page: &mut Page) {
    AFTER.clone_into(&mut page.request.scripts.after_response);
    page.around.scripts_above.after_response = vec!["Orders".to_owned()];
}

fn stopped(page: &mut Page) {
    scripted(page);
    "const total = 100;\npm.variables.set(\"sum\", totl);"
        .clone_into(&mut page.request.scripts.before_request);
    let place = ScriptPlace {
        document: page.item.path.clone(),
        title: page.item.name.clone(),
        moment: ScriptMoment::BeforeRequest,
    };
    let error = ScriptError {
        fault: ScriptFault::Thrown("ReferenceError: totl is not defined".to_owned()),
        line: Some(2),
        column: Some(1),
    };
    let stopped = StoppedByScript {
        place,
        why: WhyStopped::Failed(error),
        report: ScriptReport::default(),
    };
    page.reply = Reply::Failed(SendProblem::ScriptStopped(Box::new(stopped)));
}

pub(super) fn state(name: &str) -> Option<RequestModel> {
    Some(match name {
        "script" => changed(scripted),
        "script-off" => changed(|page| {
            scripted(page);
            page.request.settings.run_scripts = false;
        }),
        "script-error" => changed(stopped),
        _ => return None,
    })
}
