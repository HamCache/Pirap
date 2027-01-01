use std::path::PathBuf;

use gpui_kit::{Context, Window};
use pirap_application::session::{CertificatePart, RowFiles, SessionError};
use pirap_domain::{CertificateId, CertificateKind, DocPath};

use crate::desk::Desk;
use crate::screens::request::model::{CertificateChange, RequestModel};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RowsShown {
    collection: DocPath,
    rows: Vec<(CertificateId, CertificateKind)>,
}

#[derive(Default)]
pub(super) struct FilesOfRows {
    asked: Option<RowsShown>,
    asks: u64,
    found: Option<(DocPath, Vec<RowFiles>)>,
}

impl FilesOfRows {
    pub fn of(&self, collection: &DocPath) -> Vec<RowFiles> {
        let found = self.found.as_ref();
        let found = found.filter(|(path, _)| path == collection);
        found.map(|(_, files)| files.clone()).unwrap_or_default()
    }

    pub fn look_again(&mut self) -> bool {
        self.asked.take().is_some()
    }

    fn must_look(&mut self, shown: Option<RowsShown>) -> Option<(u64, DocPath)> {
        if self.asked == shown {
            return None;
        }
        self.asks += 1;
        self.asked = shown;
        let asked = self.asked.as_ref()?;
        Some((self.asks, asked.collection.clone()))
    }
}

pub(super) fn rows_shown(model: &RequestModel) -> Option<RowsShown> {
    let page = model.page.as_ref()?;
    let rows = &page.group.as_ref()?.group.client_certificates;
    (!rows.is_empty()).then(|| RowsShown {
        collection: page.item.path.clone(),
        rows: rows.iter().map(|row| (row.id.clone(), row.kind)).collect(),
    })
}

impl Desk {
    pub(super) fn look_for_certificate_files(
        &mut self,
        shown: Option<RowsShown>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let files = self.open.as_mut().map(|open| &mut open.request.files);
        let Some((ask, collection)) = files.and_then(|files| files.must_look(shown)) else {
            return;
        };
        let path = collection.clone();
        self.in_background(
            window,
            cx,
            move |session| session.certificate_files(&path),
            move |desk, found, window, cx| {
                let found = match found {
                    Ok(found) => found,
                    Err(SessionError::NotOpen(_)) => return,
                    Err(error) => return desk.complain(&error, cx),
                };
                let files = desk.open.as_mut().map(|open| &mut open.request.files);
                if let Some(files) = files.filter(|files| files.asks == ask) {
                    files.found = Some((collection, found));
                    desk.show_requests(window, cx);
                }
            },
        );
    }

    pub(super) fn choose_certificate_file(
        &mut self,
        collection: DocPath,
        row: CertificateId,
        part: CertificatePart,
        file: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.in_background(
            window,
            cx,
            move |session| session.choose_certificate_file(&collection, &row, part, &file),
            |desk, chosen, window, cx| {
                if let Err(error) = chosen {
                    desk.complain(&error, cx);
                }
                if let Some(open) = &mut desk.open {
                    open.request.files.look_again();
                }
                desk.show_requests(window, cx);
            },
        );
    }

    pub(super) fn change_certificates(
        &mut self,
        collection: &DocPath,
        change: CertificateChange,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(open) = &self.open else {
            return;
        };
        let session = &open.session;
        let mut gone = None;
        let changed = match change {
            CertificateChange::Add => session
                .add_certificate_row(collection, CertificateKind::Pem)
                .map(|_| ()),
            CertificateChange::Move { row, to } => {
                session.move_certificate_row(collection, &row, to)
            }
            CertificateChange::Remove(row) => session
                .take_out_certificate_row(collection, &row)
                .map(|row| gone = row),
        };
        if let Err(error) = changed {
            self.complain(&error, cx);
        }
        self.show_requests(window, cx);
        self.flush(window, cx);
        if let Some(gone) = gone {
            self.in_background(
                window,
                cx,
                move |session| session.forget_the_files_of(&gone),
                |desk, forgotten, _, cx| {
                    if let Err(error) = forgotten {
                        desk.complain(&error, cx);
                    }
                },
            );
        }
    }
}
