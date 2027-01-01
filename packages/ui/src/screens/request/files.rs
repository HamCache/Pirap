use std::path::PathBuf;

use gpui_kit::{App, Context, PathPromptOptions, Window};
use pirap_application::FileUse;
use pirap_application::session::CertificatePart;
use pirap_domain::CertificateId;
use pirap_domain::request::ClientCertificate;

use pirap_text::Msg;

use super::RequestScreen;
use super::model::{FilePlace, RequestCommand};
use super::outcome::Got;
use super::sections::Section;

fn one_file_of(part: CertificatePart, cx: &App) -> PathPromptOptions {
    let prompt = match part {
        CertificatePart::Certificate => Msg::GroupCertificateChoose,
        CertificatePart::Key => Msg::GroupCertificateChooseKey,
        CertificatePart::Pfx => Msg::GroupCertificateChoosePfx,
    };
    PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: Some(prompt.text(cx)),
    }
}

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

    pub(super) fn choose_files_of_a_row(
        &mut self,
        row: &CertificateId,
        parts: Vec<CertificatePart>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let page = self.model.page.as_ref();
        let Some(place) = page.and_then(|page| page.place.clone()) else {
            return;
        };
        let row = row.clone();
        cx.spawn_in(window, async move |screen, cx| {
            for part in parts {
                let asked = screen.update(cx, |_, cx| cx.prompt_for_paths(one_file_of(part, cx)));
                let Ok(answer) = asked else {
                    return;
                };
                let Ok(Ok(Some(chosen))) = answer.await else {
                    return;
                };
                let Some(file) = chosen.into_iter().next() else {
                    return;
                };
                let chosen = RequestCommand::ChooseFile {
                    place: place.clone(),
                    wanted: FilePlace::RowOfCertificates {
                        row: row.clone(),
                        part,
                    },
                    file,
                };
                let _ = screen.update(cx, |screen, cx| screen.send(chosen, cx));
            }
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

    fn empty_field_of_the_certificate(&self) -> Option<FilePlace> {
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
        part.map(FilePlace::Certificate)
    }

    pub(super) fn choose_again(
        &mut self,
        purpose: FileUse,
        file: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !file.as_os_str().is_empty() {
            self.choose_file(FilePlace::Again(file), window, cx);
            return;
        }
        match purpose {
            FileUse::Body => self.show_section(Section::Body, window, cx),
            FileUse::Certificate => match self.empty_field_of_the_certificate() {
                Some(empty) => self.choose_file(empty, window, cx),
                None => self.show_section(Section::Settings, window, cx),
            },
        }
    }
}
