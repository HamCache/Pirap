use pirap_application::session::{AroundGroup, AuthAbove, GroupCounts, HeaderAbove, TreeItem};
use pirap_domain::{AuthData, Group, HeaderEntry, VarName, Variable, VariableValue};

use super::auth::filled;
use super::{create, draft, item, page, path, tree};
use crate::dev::states::variable;
use crate::screens::environment::model::{Shown, Source, VariableKind, VariableRow};
use crate::screens::request::group::GroupTab;
use crate::screens::request::model::{GroupPage, Page, RequestModel};

const ORDERS: &str = "collections/orders/collection.yaml";
const REFUNDS: &str = "collections/orders/refunds/folder.yaml";
const NOT_ON_THIS_MAC: &str = "refund_pin";
const ANSWERS_IN_TIME: &str = "pm.test(\"answers within 500 ms\", () => {\n  pm.expect(pm.response.responseTime).to.be.below(500);\n});\npm.test(\"has a request id\", () => {\n  pm.response.to.have.header(\"X-Request-Id\");\n});";
const HAS_A_REFUND: &str = "pm.test(\"has a refund id\", () => {\n  pm.expect(pm.response.json().refund_id).to.exist;\n});";

fn header(name: &str, value: &str, description: &str) -> HeaderEntry {
    HeaderEntry {
        description: description.to_owned(),
        ..HeaderEntry::new(name, value)
    }
}

fn bearer() -> AuthData {
    AuthData(
        [("type", "bearer"), ("token", "{{access_token}}")]
            .map(|(key, value)| (key.to_owned(), value.into()))
            .into(),
    )
}

fn orders() -> Group {
    let mut group = Group {
        name: "Orders".to_owned(),
        auth: Some(bearer()),
        headers: vec![
            header("Accept", "application/json", ""),
            header("X-Tenant", "{{tenant_id}}", "Test shop id"),
            HeaderEntry {
                enabled: false,
                ..header("X-Debug", "1", "Off, not sent")
            },
        ],
        variables: vec![
            Variable::plain(variable("base_url"), "http://localhost:3000"),
            Variable::plain(variable("tenant_id"), "shop-7"),
            Variable::secret(variable("partner_key")),
        ],
        ..Group::default()
    };
    ANSWERS_IN_TIME.clone_into(&mut group.scripts.after_response);
    group
}

fn refunds() -> Group {
    let mut group = Group {
        name: "Refunds".to_owned(),
        headers: vec![header(
            "X-Reason",
            "customer-request",
            "Why the money goes back",
        )],
        variables: vec![
            Variable::plain(variable("refund_reason"), "customer-request"),
            Variable::secret(variable("refund_pin")),
        ],
        ..Group::default()
    };
    HAS_A_REFUND.clone_into(&mut group.scripts.after_response);
    group
}

fn around_orders() -> AroundGroup {
    AroundGroup {
        covered_by_the_environment: [variable("base_url")].into(),
        counts: GroupCounts {
            requests: 6,
            folders: 1,
            requests_with_its_auth: 5,
            ..GroupCounts::default()
        },
        environment: Some("dev".to_owned()),
        ..AroundGroup::default()
    }
}

fn around_refunds() -> AroundGroup {
    let above = |name: &str| HeaderAbove {
        path: path(ORDERS),
        title: "Orders".to_owned(),
        name: name.to_owned(),
    };
    AroundGroup {
        auth_above: Some(AuthAbove {
            path: path(ORDERS),
            title: "Orders".to_owned(),
            auth: bearer(),
        }),
        headers_above: vec![above("Accept"), above("X-Tenant")],
        environment: Some("dev".to_owned()),
        ..AroundGroup::default()
    }
}

fn row(variable: &Variable) -> VariableRow {
    let (value, kind) = match &variable.value {
        VariableValue::Plain(text) => (Shown::Plain(text.clone().into()), VariableKind::Normal),
        VariableValue::Secret if variable.name.as_str() == NOT_ON_THIS_MAC => {
            (Shown::Missing, VariableKind::Secret)
        }
        VariableValue::Secret => (Shown::Hidden, VariableKind::Secret),
    };
    VariableRow {
        name: variable.name.clone(),
        value,
        kind,
        source: Source::Typed,
        is_from_script: false,
        is_in_the_file: true,
        is_edited: false,
        is_off: !variable.enabled,
    }
}

fn put(page: &mut Page, group: Group, around: AroundGroup) {
    page.request.url.clear();
    page.request.params.clear();
    page.request.headers.clone_from(&group.headers);
    page.request.auth.clone_from(&group.auth);
    page.request.scripts.clone_from(&group.scripts);
    page.around.auth_above.clone_from(&around.auth_above);
    page.around.host = None;
    page.around.names.extend(
        ["tenant_id", "access_token", "partner_key"]
            .iter()
            .filter_map(|name| VarName::parse(name).ok()),
    );
    page.group = Some(Box::new(GroupPage {
        certificate_files: Vec::new(),
        rows: group.variables.iter().map(row).collect(),
        group,
        around,
        secrets: Vec::new(),
        as_text: None,
    }));
    if page.request.auth.is_some() {
        page.secrets = vec![filled("token", "{{access_token}}")];
    }
}

fn tree_with_refunds() -> Vec<TreeItem> {
    let mut tree = tree();
    for row in &mut tree {
        if row.path == path("collections/orders/webhooks/folder.yaml") {
            row.path = path(REFUNDS);
            "Refunds".clone_into(&mut row.name);
        }
    }
    tree
}

fn open(path_of: &str, groups: &[&'static str], group: Group, around: AroundGroup) -> RequestModel {
    let shown = item(path(path_of), &group.name, "", draft(1));
    let mut shown_page = page(shown.clone(), groups);
    put(&mut shown_page, group, around);
    let mut model = create();
    model.menu.tree = tree_with_refunds().into();
    model.menu.tabs.insert(0, shown.clone());
    model.menu.active = Some(shown.path);
    model.page = Some(shown_page);
    model
}

fn of_orders() -> RequestModel {
    open(ORDERS, &[], orders(), around_orders())
}

fn of_refunds() -> RequestModel {
    open(REFUNDS, &["Orders"], refunds(), around_refunds())
}

pub(super) fn state(name: &str) -> Option<(RequestModel, GroupTab)> {
    Some(match name {
        "headers" => (of_orders(), GroupTab::Headers),
        "vars" | "vars-text" => (of_orders(), GroupTab::Vars),
        "auth" => (of_orders(), GroupTab::Auth),
        "script" => (of_orders(), GroupTab::Script),
        "folder-headers" => (of_refunds(), GroupTab::Headers),
        "folder-vars" | "folder-vars-text" => (of_refunds(), GroupTab::Vars),
        "folder-auth" => (of_refunds(), GroupTab::Auth),
        "folder-script" => (of_refunds(), GroupTab::Script),
        _ => return None,
    })
}
