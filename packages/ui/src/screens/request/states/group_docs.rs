use std::sync::Arc;

use gpui_kit::{Context, Window};
use pirap_application::session::{AroundGroup, GroupCounts, TreeItem, TreeKind};
use pirap_domain::Group;

use super::{create, draft, item, page, path};
use crate::screens::request::RequestScreen;
use crate::screens::request::group::GroupTab;
use crate::screens::request::model::{GroupPage, RequestModel};

const ORDERS: &str = "collections/orders/collection.yaml";
const PAYMENTS: &str = "collections/payments/collection.yaml";
const REFUNDS: &str = "collections/orders/refunds/folder.yaml";
const OF_ORDERS: &str = "# Orders API\n\nCreate, pay and cancel orders in axum-shop.\n\n## Before you start\n\n- Pick an environment at the top right.\n- Send **Login** in the Auth collection first.\n\n## Rules\n\n| Status | Meaning |\n| --- | --- |\n| `409` | The Idempotency-Key repeats |\n| `422` | One item is out of stock. |\n\n## Example\n\n```json\n{ \"items\": [{ \"sku\": \"SEED-1KG\", \"qty\": 2 }] }\n```\n";
const OF_REFUNDS: &str = "# Refunds\n\nSend money back for a paid order. Only orders paid in the last 30 days qualify.\n\n- **Refund order** starts the refund.\n- **Refund status** tells when it is done.\n";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Shown {
    Overview,
    Version,
    Docs,
    Editor,
}

impl Shown {
    pub fn show(
        self,
        screen: &mut RequestScreen,
        window: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) {
        match self {
            Self::Overview => screen.show_group_tab(GroupTab::Overview, window, cx),
            Self::Version => screen.preview_the_version(window, cx),
            Self::Docs => screen.show_group_tab(GroupTab::Docs, window, cx),
            Self::Editor => screen.open_the_docs_editor(window, cx),
        }
    }
}

fn opened(path_of: &str, groups: &[&'static str], group: Group, has_draft: bool) -> RequestModel {
    let draft = has_draft.then(|| draft(1)).flatten();
    let shown = item(path(path_of), &group.name, "", draft);
    let mut model = create();
    model.menu.active = Some(shown.path.clone());
    model.menu.preview = None;
    model.menu.tabs.insert(0, shown.clone());
    let is_listed = (model.menu.tree.iter()).any(|row| row.path == shown.path);
    if !is_listed {
        let is_folder = !groups.is_empty();
        let (kind, depth) = if is_folder {
            (TreeKind::Folder, 1)
        } else {
            (TreeKind::Collection, 0)
        };
        let row = TreeItem {
            path: shown.path.clone(),
            name: group.name.clone(),
            kind,
            depth,
            is_open: false,
            is_shown: true,
            has_draft,
            problem: None,
        };
        let last = model.menu.tree.len();
        let place = if is_folder { last - 1 } else { last };
        Arc::make_mut(&mut model.menu.tree).insert(place, row);
    }
    let mut page = page(shown, groups);
    group.docs.clone_into(&mut page.request.docs);
    page.group = Some(Box::new(GroupPage {
        as_text: None,
        certificate_files: Vec::new(),
        around: AroundGroup {
            counts: counts_of(&group),
            ..AroundGroup::default()
        },
        group,
        secrets: Vec::new(),
        rows: Vec::new(),
    }));
    model.page = Some(page);
    model
}

fn counts_of(group: &Group) -> GroupCounts {
    let is_new = group.version.is_empty();
    GroupCounts {
        requests: if is_new { 0 } else { 6 },
        folders: usize::from(!is_new),
        environments: 3,
        variables: if is_new { 0 } else { 3 },
        requests_with_its_auth: 0,
    }
}

fn group(name: &str, version: &str, docs: &str) -> Group {
    Group {
        name: name.to_owned(),
        version: version.to_owned(),
        docs: docs.to_owned(),
        ..Group::default()
    }
}

pub(super) fn state(name: &str) -> Option<(RequestModel, Shown)> {
    let orders = |has_draft| opened(ORDERS, &[], group("Orders", "1.4.0", OF_ORDERS), has_draft);
    let refunds =
        |docs, has_draft| opened(REFUNDS, &["Orders"], group("Refunds", "", docs), has_draft);
    Some(match name {
        "group-overview" => (orders(false), Shown::Overview),
        "group-overview-edit" => (orders(true), Shown::Editor),
        "group-overview-new" => (
            opened(PAYMENTS, &[], group("Payments", "", ""), false),
            Shown::Overview,
        ),
        "group-version" => (orders(false), Shown::Version),
        "group-folder-docs" => (refunds(OF_REFUNDS, false), Shown::Docs),
        "group-folder-docs-edit" => (refunds(OF_REFUNDS, true), Shown::Editor),
        "group-folder-docs-none" => (refunds("", false), Shown::Docs),
        _ => return None,
    })
}
