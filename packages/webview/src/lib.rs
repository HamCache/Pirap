mod locks;
#[cfg(feature = "testing")]
pub mod testing;
mod view;

use std::collections::BTreeSet;
use std::path::PathBuf;

use pirap_application::ports::PageHost;

pub use view::PageView;

#[derive(Debug, Clone)]
pub struct LockedPage {
    pub document: String,
    pub allowed: BTreeSet<PageHost>,
    pub rules_folder: PathBuf,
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
