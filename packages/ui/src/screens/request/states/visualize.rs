use std::rc::Rc;

use pirap_application::ports::{ScriptMoment, TemplateFault, Visual, VisualPage, VisualProblem};
use pirap_application::session::PageAccess;
use pirap_application::{DrawnByScript, ScriptReport};
use pirap_domain::ContentHash;

use super::answer::{answered, create_order_script, with};
use crate::desk::pages::PageToOpen;
use crate::screens::request::model::RequestModel;
use crate::screens::request::outcome::{Got, Reply};

const BYTES: u64 = 388;
const BYTES_OF_A_SCRIPT_WITHOUT_A_PAGE: u64 = 312;

const SCRIPT: &str = "const order = pm.response.json();
const page = `
<h1>Order {{id}}</h1>
<p>{{status}}, {{total}} in total</p>
<table>
  <tr><th>SKU</th><th>Qty</th></tr>
  {{#each items}}
  <tr><td>{{sku}}</td><td>{{qty}}</td></tr>
  {{/each}}
</table>`;

pm.visualizer.set(page, order);";

const WRONG: &str = "const order = pm.response.json();
const page = `
<table>
  <tr><th>SKU</th></tr>
  {{#each items}}
  <tr><td>{{sku}}</td></tr>
</table>`;

pm.visualizer.set(page, order);";

const WITHOUT_A_PAGE: &str = "const order = pm.response.json();

pm.test(\"order created\", () => {
  pm.expect(pm.response.code).to.equal(201);
});
pm.environment.set(\"order_id\", order.id);";

const HTML: &str = "<h1>Order 1042</h1>
<p>pending, 59000 in total</p>
<table>
<tr><th>SKU</th> <th>Qty</th></tr>
<tr><td>SEED-1KG</td> <td>2</td></tr>
<tr><td>SOIL-5L</td> <td>1</td></tr>
</table>";

fn model(script: &str, visual: Option<Visual>, bytes: u64) -> RequestModel {
    let Reply::Answered(got) = answered(201, "") else {
        return with(Reply::NotSent);
    };
    let mut sent = (*got).clone();
    sent.answer.body_size = bytes;
    let drawn = match &visual {
        Some(Visual::Page(page)) => Some(Rc::new(PageToOpen {
            document: PageAccess::default().document(page),
            allowed: Default::default(),
        })),
        Some(Visual::Problem(_) | Visual::Cleared) | None => None,
    };
    sent.scripts = ScriptReport {
        visual: visual.map(|visual| DrawnByScript {
            place: create_order_script(ScriptMoment::AfterAnswer),
            visual,
        }),
        ..ScriptReport::default()
    };
    let mut model = with(Reply::Answered(Got::new(sent)));
    if let Some(page) = &mut model.page {
        script.clone_into(&mut page.request.scripts.after_response);
        page.drawn = drawn;
    }
    model
}

pub(super) fn state(name: &str) -> Option<RequestModel> {
    let page = || {
        Visual::Page(VisualPage {
            html: HTML.to_owned(),
            data: "{}".to_owned(),
            template: ContentHash::of(SCRIPT.as_bytes()),
        })
    };
    let wrong = || {
        Visual::Problem(VisualProblem {
            fault: TemplateFault::Unclosed {
                opened: "{{#each items}}".to_owned(),
                missing: "{{/each}}".to_owned(),
                template_line: 4,
                after_line: 5,
            },
            line: Some(5),
        })
    };
    Some(match name {
        "viz" => model(SCRIPT, Some(page()), BYTES),
        "vizempty" => model(WITHOUT_A_PAGE, None, BYTES_OF_A_SCRIPT_WITHOUT_A_PAGE),
        "vizerr" => model(WRONG, Some(wrong()), BYTES),
        _ => return None,
    })
}
