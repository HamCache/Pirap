use gpui_kit::base::TestSupportExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, SharedString, Window, div, px};
use pirap_application::ports::CertificateFiles;
use pirap_application::session::{CertificatePart, RowFiles};
use pirap_components::{
    Button, Check, Choice, Columns, Dropdown, IconButton, KnownNames, Mark, Press, Tone, Track,
    banner, code, words,
};
use pirap_domain::{CertificateId, CertificateKind, CertificateRow, SecretSlot};
use pirap_icons::Icon;
use pirap_text::{Msg, digits};
use pirap_themes::tokens;

use super::{hint, unclipped};
use crate::screens::request::RequestScreen;
use crate::screens::request::inputs::TextBox;
use crate::screens::request::model::{CertificateChange, Page, RequestChange, RequestCommand};
use crate::screens::request::sections::{Followed, Shown, Tab};

const COLUMNS: Columns<5> = Columns {
    tracks: [
        Track::Fixed(30.),
        Track::Share(1.86),
        Track::Share(1.1),
        Track::Share(1.16),
        Track::Fixed(72.),
    ],
    padding: 16.,
    gap: 8.,
};

struct HostBox {
    row: CertificateId,
    text: TextBox,
}

pub(super) struct Certificates {
    hosts: Vec<HostBox>,
    waits_for_a_row: bool,
    followed: Followed,
}

fn rows_of(page: &Page) -> &[CertificateRow] {
    let group = page.group.as_ref();
    group.map_or(&[], |page| &page.group.client_certificates)
}

fn files_of<'a>(page: &'a Page, row: &CertificateId) -> Option<&'a RowFiles> {
    let files = &page.group.as_ref()?.certificate_files;
    files.iter().find(|files| files.id == *row)
}

fn is_missing(page: &Page, row: &CertificateRow) -> bool {
    files_of(page, &row.id).is_some_and(|files| !files.are_here)
}

fn host_to_say(row: &CertificateRow, cx: &App) -> String {
    let host = row.host.trim();
    if host.is_empty() {
        Msg::GroupNoHost.text(cx).to_string()
    } else {
        host.to_owned()
    }
}

fn named(part: &str, row: &CertificateId) -> SharedString {
    format!("certificate-{part}-{row}").into()
}

fn with_the_row_changed(
    page: &Page,
    id: &CertificateId,
    change: impl FnOnce(&mut CertificateRow),
) -> RequestChange {
    let mut rows = rows_of(page).to_vec();
    if let Some(row) = rows.iter_mut().find(|row| row.id == *id) {
        change(row);
    }
    RequestChange::Certificates(rows)
}

fn host_box(
    row: &CertificateId,
    page: &Page,
    window: &mut Window,
    cx: &mut Context<RequestScreen>,
) -> HostBox {
    let (read, written) = (row.clone(), row.clone());
    let text = TextBox::of_a_page(
        named("host", row),
        |_| true,
        move |page| {
            let mut rows = rows_of(page).iter();
            let row = rows.find(|row| row.id == read);
            row.map_or_else(String::new, |row| row.host.clone())
        },
        move |typed, page| {
            Some(with_the_row_changed(page, &written, |row| {
                typed.clone_into(&mut row.host);
            }))
        },
        page,
        window,
        cx,
    );
    HostBox {
        row: row.clone(),
        text,
    }
}

fn parts_to_choose(kind: CertificateKind, files: Option<&RowFiles>) -> Vec<CertificatePart> {
    let written = files.and_then(|files| files.files.as_ref());
    match (kind, written) {
        (CertificateKind::Pfx, _) => vec![CertificatePart::Pfx],
        (CertificateKind::Pem, Some(CertificateFiles::Pem { certificate, key }))
            if key.is_empty() && !certificate.is_empty() =>
        {
            vec![CertificatePart::Key]
        }
        (CertificateKind::Pem, _) => vec![CertificatePart::Certificate, CertificatePart::Key],
    }
}

fn file_written(files: Option<&RowFiles>, part: CertificatePart) -> Option<&str> {
    let written = match (files?.files.as_ref()?, part) {
        (CertificateFiles::Pem { certificate, .. }, CertificatePart::Certificate) => certificate,
        (CertificateFiles::Pem { key, .. }, CertificatePart::Key) => key,
        (CertificateFiles::Pfx(file), CertificatePart::Pfx) => file,
        _ => return None,
    };
    (!written.is_empty()).then_some(written)
}

fn file_field(
    row: &CertificateRow,
    part: CertificatePart,
    page: &Page,
    cx: &Context<RequestScreen>,
) -> AnyElement {
    let (id, choose) = match part {
        CertificatePart::Certificate => ("file", Msg::GroupCertificateChoose),
        CertificatePart::Key => ("key", Msg::GroupCertificateChooseKey),
        CertificatePart::Pfx => ("pfx", Msg::GroupCertificateChoosePfx),
    };
    let choose = choose.text(cx);
    let tokens = tokens(cx);
    let file = file_written(files_of(page, &row.id), part);
    let name = file.map(|file| file.rsplit_once('/').map_or(file, |(_, name)| name));
    let label = match name {
        Some(name) => SharedString::from(format!("{choose}: {name}")),
        None => choose.clone(),
    };
    let warns = file.is_some() && is_missing(page, row);
    let shown = match name {
        Some(name) => code(name.to_owned())
            .min_w_0()
            .truncate()
            .into_any_element(),
        None => words(choose).min_w_0().truncate().into_any_element(),
    };
    let row = row.id.clone();
    Press::new(named(id, &row), label)
        .radius(8.)
        .w_full()
        .min_w_0()
        .justify_start()
        .gap(px(6.))
        .min_h(px(32.))
        .px(px(10.))
        .border_1()
        .border_color(tokens.line)
        .bg(tokens.panel)
        .on_click(cx.listener(move |screen, _, window, cx| {
            screen.choose_files_of_a_row(&row, vec![part], window, cx);
        }))
        .children(warns.then(|| Icon::Warning.sized(14.).text_color(tokens.amber)))
        .child(shown)
        .into_any_element()
}

fn kind_choice(row: &CertificateRow, page: &Page, cx: &Context<RequestScreen>) -> AnyElement {
    let choices = vec![
        Choice::new(CertificateKind::Pem, "PEM", Msg::ConfigPemAbout.text(cx)),
        Choice::new(CertificateKind::Pfx, "PFX", Msg::ConfigPfxAbout.text(cx)),
    ];
    let (screen, page, id) = (cx.entity(), page.clone(), row.id.clone());
    let host = host_to_say(row, cx);
    Dropdown::new(
        named("kind", &row.id),
        Msg::GroupCertificateKind { host }.text(cx),
        choices,
        Some(&row.kind),
        move |picked: &CertificateKind, _, cx| {
            let change = with_the_row_changed(&page, &id, |row| row.kind = *picked);
            screen.update(cx, |screen, cx| screen.change(change, cx));
        },
    )
    .into_any_element()
}

fn files_cell(row: &CertificateRow, page: &Page, cx: &Context<RequestScreen>) -> AnyElement {
    let parts: &[CertificatePart] = match row.kind {
        CertificateKind::Pem => &[CertificatePart::Certificate, CertificatePart::Key],
        CertificateKind::Pfx => &[CertificatePart::Pfx],
    };
    let files = parts.iter().map(|part| file_field(row, *part, page, cx));
    div()
        .flex()
        .flex_col()
        .w_full()
        .min_w_0()
        .gap(px(6.))
        .child(kind_choice(row, page, cx))
        .children(files)
        .into_any_element()
}

fn use_check(row: &CertificateRow, page: &Page, cx: &Context<RequestScreen>) -> Check {
    let (screen, page, id) = (cx.entity(), page.clone(), row.id.clone());
    let host = host_to_say(row, cx);
    Check::new(
        named("use", &row.id),
        Msg::GroupCertificateUse { host }.text(cx),
        row.enabled,
        move |is_on, _, cx| {
            let change = with_the_row_changed(&page, &id, |row| row.enabled = is_on);
            screen.update(cx, |screen, cx| screen.change(change, cx));
        },
    )
}

fn actions(row: &CertificateRow, place: usize, page: &Page, cx: &Context<RequestScreen>) -> Div {
    let last = rows_of(page).len().saturating_sub(1);
    let host = host_to_say(row, cx);
    let act = |id, icon, label: Msg, change: CertificateChange| {
        let command = RequestCommand::Certificate {
            path: page.item.path.clone(),
            change,
        };
        IconButton::new(named(id, &row.id), icon, label.text(cx))
            .small()
            .on_click(cx.listener(move |screen, _, _, cx| screen.send(command.clone(), cx)))
    };
    let to = |to| CertificateChange::Move {
        row: row.id.clone(),
        to,
    };
    let up = Msg::GroupCertificateUp { host: host.clone() };
    let down = Msg::GroupCertificateDown { host: host.clone() };
    let remove = CertificateChange::Remove(row.id.clone());
    div()
        .flex()
        .child(act("up", Icon::ChevronUp, up, to(place.saturating_sub(1))).disabled(place == 0))
        .child(act("down", Icon::Chevron, down, to(place + 1)).disabled(place == last))
        .child(act(
            "remove",
            Icon::Trash,
            Msg::GroupCertificateRemove { host },
            remove,
        ))
}

fn table_head(cx: &App) -> AnyElement {
    let labels = [
        Msg::GroupCertificateOn,
        Msg::GroupCertificateHost,
        Msg::GroupCertificateFiles,
        Msg::GroupCertificatePassphrase,
        Msg::GroupCertificateActions,
    ];
    let labels = labels.map(|label| label.text(cx));
    COLUMNS.header(labels, 30., cx).into_any_element()
}

fn missing_bar(page: &Page, cx: &Context<RequestScreen>) -> Option<AnyElement> {
    let mut rows = rows_of(page).iter();
    let row =
        rows.find(|row| row.enabled && !row.host.trim().is_empty() && is_missing(page, row))?;
    let parts = parts_to_choose(row.kind, files_of(page, &row.id));
    let id = row.id.clone();
    let choose = Button::new("certificates-choose", Msg::GroupCertificatesChoose.text(cx))
        .on_click(cx.listener(move |screen, _, window, cx| {
            screen.choose_files_of_a_row(&id, parts.clone(), window, cx);
        }));
    let message = Msg::GroupCertificatesMissing {
        host: row.host.trim().to_owned(),
    };
    let actions = vec![choose.into_any_element()];
    let bar = banner("certificates-missing", Tone::Notice, &message, actions, cx);
    Some(bar.test_support().into_any_element())
}

fn add_button(page: &Page, cx: &Context<RequestScreen>) -> AnyElement {
    let command = RequestCommand::Certificate {
        path: page.item.path.clone(),
        change: CertificateChange::Add,
    };
    let add = Button::new("certificate-add", Msg::GroupCertificateAdd.text(cx))
        .icon(Icon::Plus)
        .on_click(cx.listener(move |screen, _, _, cx| {
            if let Some(tab) = screen.certificates() {
                tab.waits_for_a_row = true;
            }
            screen.send(command.clone(), cx);
        }));
    div()
        .flex()
        .px(px(16.))
        .py(px(10.))
        .child(add)
        .into_any_element()
}

impl Certificates {
    fn row(
        &self,
        place: usize,
        row: &CertificateRow,
        shown: &mut Shown<'_>,
        window: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) -> AnyElement {
        let page = shown.page;
        let host = self.hosts.iter().find(|host| host.row == row.id);
        let host = host.map(|host| host_field(&host.text, shown.names, cx));
        let said = Msg::GroupPassphraseFor {
            host: host_to_say(row, cx),
        };
        let passphrase = shown.secrets.field(
            &said.text(cx),
            &SecretSlot::certificate_of_a_row(&row.id),
            page,
            shown.names,
            window,
            cx,
        );
        let cells: [AnyElement; 5] = [
            use_check(row, page, cx).into_any_element(),
            div().w_full().min_w_0().children(host).into_any_element(),
            files_cell(row, page, cx),
            passphrase,
            actions(row, place, page, cx).into_any_element(),
        ];
        let cells = cells.into_iter().enumerate();
        COLUMNS
            .row()
            .items_start()
            .py(px(8.))
            .border_b_1()
            .border_color(tokens(cx).line)
            .children(cells.map(|(column, cell)| {
                unclipped(COLUMNS.cell(column))
                    .h_auto()
                    .min_h(px(32.))
                    .child(cell)
            }))
            .into_any_element()
    }
}

fn host_field(text: &TextBox, names: &KnownNames, cx: &App) -> AnyElement {
    let label = Msg::GroupCertificateHost.text(cx);
    text.field(label, names).into_any_element()
}

impl Tab for Certificates {
    fn mark(page: &Page) -> Mark {
        match rows_of(page).len() {
            0 => Mark::Nothing,
            count => Mark::Count(digits(count as u64).into()),
        }
    }

    fn new(page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) -> Self {
        let rows = rows_of(page).iter();
        Self {
            hosts: rows
                .map(|row| host_box(&row.id, page, window, cx))
                .collect(),
            waits_for_a_row: false,
            followed: Followed::default(),
        }
    }

    fn follow(&mut self, page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) {
        let rows = rows_of(page);
        self.hosts
            .retain(|host| rows.iter().any(|row| row.id == host.row));
        for host in &mut self.hosts {
            host.text.follow(page, window, cx);
        }
        for row in rows {
            if self.hosts.iter().any(|host| host.row == row.id) {
                continue;
            }
            let added = host_box(&row.id, page, window, cx);
            if std::mem::take(&mut self.waits_for_a_row) {
                added.text.focus(window, cx);
            }
            self.hosts.push(added);
        }
    }

    fn revert(&mut self) {
        for host in &mut self.hosts {
            host.text.revert();
        }
    }

    fn draw(
        &mut self,
        mut shown: Shown<'_>,
        window: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) -> AnyElement {
        let page = shown.page;
        let rows = rows_of(page);
        let about = div().pt(px(12.));
        let about = about.child(hint(&Msg::GroupCertificatesAbout, cx));
        let mut lines = vec![about.into_any_element()];
        if rows.is_empty() {
            lines.push(hint(&Msg::GroupCertificatesNone, cx));
        } else {
            lines.push(table_head(cx));
        }
        for (place, row) in rows.iter().enumerate() {
            lines.push(self.row(place, row, &mut shown, window, cx));
        }
        lines.push(add_button(page, cx));
        lines.push(hint(&Msg::GroupCertificatesPaths, cx));
        div()
            .size_full()
            .flex()
            .flex_col()
            .children(missing_bar(page, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .child(self.followed.around(lines, window, cx)),
            )
            .into_any_element()
    }
}
