use std::path::PathBuf;

use gpui_kit::{Context, PathPromptOptions, Window};

use super::RequestScreen;
use super::model::{FilePlace, RequestCommand};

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

    pub(super) fn choose_again(
        &mut self,
        file: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.choose_file(FilePlace::Again(file), window, cx);
    }
}
