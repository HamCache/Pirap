use gpui_kit::SharedString;
use pirap_application::session::CookieList;

#[derive(Debug, Clone, Default)]
pub struct CookieModel {
    pub workspace: SharedString,
    pub view: CookieView,
}

#[derive(Debug, Clone, Default)]
pub enum CookieView {
    #[default]
    Loading,
    Ready(CookieList),
    Unreadable(SharedString),
}
