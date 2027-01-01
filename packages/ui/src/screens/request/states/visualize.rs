use std::rc::Rc;

use pirap_application::ports::{
    PageHost, ScriptMoment, TemplateFault, Visual, VisualPage, VisualProblem,
};
use pirap_application::session::{HostQuestion, PageAccess, PageResource};
use pirap_application::{DrawnByScript, ScriptReport};
use pirap_domain::ContentHash;

use super::answer::{answered, create_order_script, with};
use crate::desk::pages::PageToOpen;
use crate::screens::request::model::{DrawnPage, Home, Question, RequestModel};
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
    model_with(script, visual, bytes, PageAccess::default())
}

fn model_with(
    script: &str,
    visual: Option<Visual>,
    bytes: u64,
    access: PageAccess,
) -> RequestModel {
    let Reply::Answered(got) = answered(201, "") else {
        return with(Reply::NotSent);
    };
    let mut sent = (*got).clone();
    sent.answer.body_size = bytes;
    let drawn = match &visual {
        Some(Visual::Page(page)) => Some(DrawnPage {
            to_open: Some(Rc::new(PageToOpen {
                document: access.document(page),
                allowed: access.allowed.clone(),
            })),
            access,
        }),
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

const WITH_A_CHART: &str = "const order = pm.response.json();
const page = `
<script src=\"https://cdn.jsdelivr.net/npm/chart.js@4.4.6\"></script>
<h1>Order {{id}}</h1>
<canvas id=\"chart\"></canvas>`;

pm.visualizer.set(page, order);";

const HTML_WITH_A_CHART: &str = "<h1>Order 1042</h1>
<p>pending, 59000 in total</p>
<div>Chart</div>";

fn with_a_chart(answer: Option<bool>) -> Option<RequestModel> {
    let host = PageHost::of("https://cdn.jsdelivr.net").ok()?;
    let mut access = PageAccess::default();
    let asked = HostQuestion {
        host: host.clone(),
        path: "/npm/chart.js@4.4.6".to_owned(),
        resource: PageResource::Script,
    };
    match answer {
        Some(true) => access.allowed.extend([host]),
        Some(false) => access.denied.extend([host]),
        None => access.waiting.push(asked.clone()),
    }
    let page = Visual::Page(VisualPage {
        html: HTML_WITH_A_CHART.to_owned(),
        data: "{}".to_owned(),
        template: ContentHash::of(WITH_A_CHART.as_bytes()),
    });
    let mut model = model_with(WITH_A_CHART, Some(page), BYTES, access);
    if answer.is_none() {
        model.question = Some(Question::PageHost {
            question: 1,
            name: model.page.as_ref()?.item.name.clone().into(),
            counts_in: None,
            asked,
        });
    }
    Some(model)
}

fn with_hosts_left_to_ask_about() -> Option<RequestModel> {
    let mut model = with_a_chart(Some(true))?;
    let access = &mut model.page.as_mut()?.drawn.as_mut()?.access;
    let other = |name: &str| PageHost::of(&format!("https://{name}.example.com")).ok();
    access
        .allowed
        .extend(["fonts", "img"].into_iter().filter_map(other));
    let left = ["a", "b", "c", "d", "e"];
    access.denied.extend(left.into_iter().filter_map(other));
    Some(model)
}

fn with_a_chart_of_the_collection() -> Option<RequestModel> {
    let mut model = with_a_chart(None)?;
    if let Some(Question::PageHost { counts_in, .. }) = &mut model.question {
        *counts_in = Some(Home::Collection("Orders".to_owned()));
    }
    Some(model)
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
        "vizhost" => with_a_chart(None)?,
        "vizgroup" => with_a_chart_of_the_collection()?,
        "vizmore" => with_hosts_left_to_ask_about()?,
        "vizblock" => with_a_chart(Some(false))?,
        "vizon" => with_a_chart(Some(true))?,
        "vizerr" => model(WRONG, Some(wrong()), BYTES),
        _ => return None,
    })
}
