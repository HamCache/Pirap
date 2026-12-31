use super::changed;
use crate::screens::request::model::RequestModel;

pub(super) fn state(name: &str) -> Option<RequestModel> {
    Some(match name {
        "docs" => changed(|page| {
            let docs = "# Create order\n\nCreates an order from the cart.\n\n## Answers\n\n| Status | Meaning |\n| --- | --- |\n| 201 | The order is created |\n| 409 | The Idempotency-Key repeats |\n";
            docs.clone_into(&mut page.request.docs);
        }),
        "docs-none" => changed(|_| {}),
        _ => return None,
    })
}
