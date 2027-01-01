use std::io;
use std::sync::Arc;

use pirap_application::SendPorts;
use pirap_application::ports::{
    PackagePorts, PackageRegistries, PackageStore, ScriptEvent, ScriptWatcher,
};
use pirap_domain::DocPath;
use pirap_net::{CallbackWords, Callbacks, Http};
use pirap_script::QuickJs;
use pirap_text::{LANGUAGES, Msg, without_word_ends};

use crate::system::{DefaultBrowser, SystemRandomness};

struct NobodyWatches;

impl ScriptWatcher for NobodyWatches {
    fn saw(&self, _: &DocPath, _: &ScriptEvent) {}
}

pub fn send_ports(store: Arc<dyn PackageStore>) -> io::Result<SendPorts> {
    Ok(SendPorts {
        sender: Arc::new(Http::new()?),
        browser: Arc::new(DefaultBrowser::default()),
        callbacks: Arc::new(Callbacks::saying(callback_words())),
        random: Arc::new(SystemRandomness),
        scripts: Arc::new(QuickJs),
        watcher: Arc::new(NobodyWatches),
        packages: PackagePorts {
            store,
            registries: PackageRegistries::default(),
        },
    })
}

fn callback_words() -> Vec<CallbackWords> {
    let in_each = LANGUAGES.iter().map(|language| {
        let say = |message: Msg| without_word_ends(&message.in_language(language)).to_string();
        CallbackWords {
            language: language.code.to_owned(),
            received: say(Msg::CallbackReceived),
            nothing: say(Msg::CallbackNothing),
            another: say(Msg::CallbackAnother),
        }
    });
    in_each.collect()
}

#[cfg(test)]
mod tests {
    use pirap_store::AppFolder;

    use super::*;

    #[test]
    fn the_page_after_a_login_speaks_every_language_without_marks() {
        let words = callback_words();
        let codes: Vec<&str> = words.iter().map(|words| words.language.as_str()).collect();
        assert_eq!(codes, ["en", "th"]);
        assert!(words[0].received.contains("close this tab"));
        assert!(words[1].received.contains("ปิด tab นี้"));
        assert!(words[0].another.contains("does not belong to the login"));
        assert!(words[1].another.contains("ไม่ใช่ของ login"));
        assert!(!format!("{words:?}").contains("200b"));
    }

    #[test]
    fn every_part_of_a_send_starts() {
        let store = AppFolder::at(&std::env::temp_dir());
        assert!(send_ports(Arc::new(store)).is_ok());
    }
}
