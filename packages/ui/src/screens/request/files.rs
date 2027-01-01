use std::path::PathBuf;

use gpui_kit::{Context, PathPromptOptions, Window};
use pirap_domain::request::{Body, ClientCertificate};

use super::RequestScreen;
use super::model::{CertificatePart, FilePlace, RequestCommand};
use super::outcome::Got;
use super::sections::Section;

impl RequestScreen {
    pub(super) fn choose_file(
        &mut self,
        wanted: FilePlace,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let page = self.model.page.as_ref();
        let Some(place) = page.and_then(|page| page.place.clone()) else {
            return;
        };
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn_in(window, async move |screen, cx| {
            let Ok(Ok(Some(chosen))) = answer.await else {
                return;
            };
            let Some(file) = chosen.into_iter().next() else {
                return;
            };
            let _ = screen.update(cx, |screen, cx| {
                screen.send(
                    RequestCommand::ChooseFile {
                        place,
                        wanted,
                        file,
                    },
                    cx,
                );
            });
        })
        .detach();
    }

    pub(super) fn choose_where_to_save(
        &mut self,
        got: Got,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let downloads = std::env::home_dir().map(|home| home.join("Downloads"));
        let folder = downloads.unwrap_or_default();
        let answer = cx.prompt_for_new_path(&folder, Some(name));
        cx.spawn_in(window, async move |screen, cx| {
            let Ok(Ok(Some(file))) = answer.await else {
                return;
            };
            let _ = screen.update(cx, |screen, cx| {
                screen.send(RequestCommand::SaveAnswer { got, file }, cx);
            });
        })
        .detach();
    }

    fn empty_file_field(&self) -> Option<FilePlace> {
        let request = &self.model.page.as_ref()?.request;
        let part = match &request.settings.client_certificate {
            Some(ClientCertificate::Pem { certificate, .. }) if certificate.is_empty() => {
                Some(CertificatePart::Certificate)
            }
            Some(ClientCertificate::Pem { key, .. }) if key.is_empty() => {
                Some(CertificatePart::Key)
            }
            Some(ClientCertificate::Pfx { file, .. }) if file.is_empty() => {
                Some(CertificatePart::Pfx)
            }
            _ => None,
        };
        let body = match &request.body {
            Body::Binary { file, .. } if file.is_empty() => Some(FilePlace::Body),
            _ => None,
        };
        part.map(FilePlace::Certificate).or(body)
    }

    pub(super) fn choose_again(
        &mut self,
        file: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !file.as_os_str().is_empty() {
            self.choose_file(FilePlace::Again(file), window, cx);
        } else if let Some(empty) = self.empty_file_field() {
            self.choose_file(empty, window, cx);
        } else {
            self.show_section(Section::Body, window, cx);
        }
    }
}
