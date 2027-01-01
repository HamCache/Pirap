use std::path::{Path, PathBuf};

use gpui_kit::{Context, Window};
use pirap_application::FileUse;
use pirap_application::session::{CertificatePart, EditPlace};
use pirap_components::Toast;
use pirap_domain::Document;
use pirap_domain::request::{Body, BodyKind, ClientCertificate, FormValue, Request};
use pirap_text::Msg;

use crate::desk::Desk;
use crate::desk::trouble::of_an_export;
use crate::screens::request::model::{FilePlace, RowIsGone};
use crate::screens::request::outcome::Got;

fn is_the_file(root: &Path, written: &str, file: &Path) -> bool {
    !written.is_empty() && root.join(written) == root.join(file)
}

fn purpose_of(wanted: &FilePlace, request: Option<&Request>, root: &Path) -> FileUse {
    match wanted {
        FilePlace::Certificate(_) | FilePlace::RowOfCertificates { .. } => FileUse::Certificate,
        FilePlace::Again(file)
            if request.is_some_and(|request| is_of_the_login(request, root, file)) =>
        {
            FileUse::Certificate
        }
        FilePlace::Body | FilePlace::Row(_) | FilePlace::Again(_) => FileUse::Body,
    }
}

fn is_of_the_login(request: &Request, root: &Path, file: &Path) -> bool {
    let is_this = |written: &String| is_the_file(root, written, file);
    match &request.settings.client_certificate {
        Some(ClientCertificate::Pem {
            certificate, key, ..
        }) => is_this(certificate) || is_this(key),
        Some(ClientCertificate::Pfx { file, .. }) => is_this(file),
        None => false,
    }
}

fn put(wanted: &FilePlace, written: &str, root: &Path, request: &mut Request) {
    let set = |file: &mut String| written.clone_into(file);
    match wanted {
        FilePlace::Row(_) | FilePlace::RowOfCertificates { .. } => {}
        FilePlace::Body => {
            let mut body = request.body.turned_into(BodyKind::Binary);
            if let Body::Binary { file, .. } = &mut body {
                set(file);
            }
            request.body = body;
        }
        FilePlace::Certificate(part) => {
            let certificate = &mut request.settings.client_certificate;
            match (part, certificate) {
                (
                    CertificatePart::Certificate,
                    Some(ClientCertificate::Pem { certificate, .. }),
                ) => {
                    set(certificate);
                }
                (CertificatePart::Key, Some(ClientCertificate::Pem { key, .. })) => set(key),
                (CertificatePart::Pfx, Some(ClientCertificate::Pfx { file, .. })) => set(file),
                _ => {}
            }
        }
        FilePlace::Again(old) => {
            let change = |file: &mut String| {
                if is_the_file(root, file, old) {
                    set(file);
                }
            };
            match &mut request.body {
                Body::Binary { file, .. } => change(file),
                Body::FormData { rows, .. } => {
                    for row in rows {
                        if let FormValue::Attached(file) = &mut row.value {
                            change(file);
                        }
                    }
                }
                _ => {}
            }
            match &mut request.settings.client_certificate {
                Some(ClientCertificate::Pem {
                    certificate, key, ..
                }) => {
                    change(certificate);
                    change(key);
                }
                Some(ClientCertificate::Pfx { file, .. }) => change(file),
                None => {}
            }
        }
    }
}

impl Desk {
    pub(super) fn save_answer_body(
        &mut self,
        got: Got,
        file: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (bytes, to) = (got.answer.body.clone(), file.clone());
        self.in_background(
            window,
            cx,
            move |session| session.save_bytes_to(&bytes, &to),
            move |desk, saved, _, cx| {
                let problem = saved.err().map(|error| of_an_export(&error));
                let screen = desk.shell.read(cx).request.clone();
                screen.update(cx, |screen, cx| {
                    screen.answer_was_saved(&got, file, problem, cx);
                });
            },
        );
    }

    pub(super) fn choose_request_file(
        &mut self,
        place: EditPlace,
        wanted: FilePlace,
        file: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let FilePlace::RowOfCertificates { row, part } = wanted {
            let collection = place.path().clone();
            self.choose_certificate_file(collection, row, part, file, window, cx);
            return;
        }
        let asked = place.clone();
        self.in_background(
            window,
            cx,
            move |session| {
                let request = session.request_at(&place);
                let root = session.root().as_path();
                let purpose = purpose_of(&wanted, request.as_ref(), root);
                let written = session.choose_file(purpose, &file)?;
                if !matches!(wanted, FilePlace::Row(_)) {
                    session.edit_document_at(&place, |document| {
                        if let Document::Request(request) = document {
                            put(&wanted, &written, root, request);
                        }
                    })?;
                }
                Ok((wanted, written))
            },
            move |desk, chosen: Result<_, pirap_application::session::SessionError>, window, cx| {
                match chosen {
                    Ok((FilePlace::Row(row), written)) => {
                        let screen = desk.shell.read(cx).request.clone();
                        match screen.update(cx, |screen, cx| screen.attach(row, written, cx)) {
                            Ok(Some(change)) => desk.edit_request(&asked, change, window, cx),
                            Ok(None) => {}
                            Err(RowIsGone) => {
                                desk.toast(Toast::Problem(Msg::BodyFileNotAdded), cx);
                            }
                        }
                    }
                    Ok(_) => {}
                    Err(error) => desk.complain(&error, cx),
                }
                desk.show_requests(window, cx);
                desk.flush(window, cx);
            },
        );
    }
}
