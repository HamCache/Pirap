mod locks;
#[cfg(feature = "testing")]
pub mod testing;
mod view;

use std::collections::BTreeSet;
use std::fmt;
use std::path::PathBuf;

use pirap_application::ports::PageHost;

pub use view::PageView;

#[derive(Clone)]
pub struct LockedPage {
    pub document: String,
    pub allowed: BTreeSet<PageHost>,
    pub rules_folder: PathBuf,
}

impl fmt::Debug for LockedPage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LockedPage")
            .field("document_bytes", &self.document.len())
            .field("allowed", &self.allowed)
            .field("rules_folder", &self.rules_folder)
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageEvent {
    Drawn,
    Blocked(PageHost),
    Closed(WhyClosed),
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WhyClosed {
    #[error("this WebKit cannot turn off {0}")]
    NoSwitch(&'static str),
    #[error("WebKit did not take the rules that close a page")]
    NoRules,
    #[error("the window cannot show a page")]
    NoPlace,
    #[error("the process of the page ended")]
    ProcessEnded,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_output_tells_the_size_of_a_page_and_not_its_text() {
        let page = LockedPage {
            document: "<p>made-up-words</p>".to_owned(),
            allowed: BTreeSet::new(),
            rules_folder: "/rules".into(),
        };
        assert_eq!(
            format!("{page:?}"),
            r#"LockedPage { document_bytes: 20, allowed: {}, rules_folder: "/rules" }"#
        );
    }
}
