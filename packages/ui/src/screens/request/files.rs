use std::path::PathBuf;

use gpui_kit::{Context, PathPromptOptions, Window};

use super::RequestScreen;
use super::model::{FilePlace, RequestCommand};
use super::outcome::Got;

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

    pub(super) fn choose_again(
        &mut self,
        file: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.choose_file(FilePlace::Again(file), window, cx);
    }
}
