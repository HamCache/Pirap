use super::changed;
use crate::screens::request::model::RequestModel;

pub(super) fn state(name: &str) -> Option<RequestModel> {
    Some(match name {
        "script" => changed(|page| {
            let script = "const order = pm.response.json();\n\npm.test(\"order created\", () => {\n  pm.expect(pm.response.code).to.equal(201);\n});\npm.environment.set(\"order_id\", order.id);";
            script.clone_into(&mut page.request.scripts.after_response);
            page.around.scripts_above.after_response = vec!["Orders".to_owned()];
        }),
        _ => return None,
    })
}
