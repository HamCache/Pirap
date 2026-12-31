use gpui_kit::base::input;
use gpui_kit::{Action, App, KeyBinding, Menu as MenuBar, MenuItem, OsAction, actions};

use crate::model::Menu;
use crate::parts::POPUP_CONTEXT;
use crate::screens::GIT_CONTEXT;
use crate::text::{Msg, without_word_ends};

actions!(
    pirap,
    [
        LeavePopup,
        About,
        OpenSettings,
        OpenFolder,
        CloseWindow,
        ToggleSidebar,
        CommitChanges,
        Hide,
        HideOthers,
        ShowAll,
        Minimize,
        Zoom,
        Quit
    ]
);

#[derive(Debug, Clone, PartialEq, Action)]
#[action(namespace = pirap, no_json)]
pub struct ShowMenu(pub Menu);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-,", OpenSettings, None),
        KeyBinding::new("cmd-o", OpenFolder, None),
        KeyBinding::new("cmd-b", ToggleSidebar, None),
        KeyBinding::new("cmd-w", CloseWindow, None),
        KeyBinding::new("cmd-h", Hide, None),
        KeyBinding::new("alt-cmd-h", HideOthers, None),
        KeyBinding::new("cmd-m", Minimize, None),
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-enter", CommitChanges, Some(GIT_CONTEXT)),
        KeyBinding::new("tab", LeavePopup, Some(POPUP_CONTEXT)),
        KeyBinding::new("shift-tab", LeavePopup, Some(POPUP_CONTEXT)),
    ]);
    let keys = [
        "cmd-1", "cmd-2", "cmd-3", "cmd-4", "cmd-5", "cmd-6", "cmd-7", "cmd-8",
    ];
    cx.bind_keys(
        keys.into_iter()
            .zip(Menu::ALL)
            .map(|(keys, menu)| KeyBinding::new(keys, ShowMenu(menu), None)),
    );
}

pub fn set_menu_bar(is_sidebar_hidden: bool, cx: &mut App) {
    let item = |message: Msg, action: Box<dyn Action>, cx: &App| MenuItem::Action {
        name: without_word_ends(&message.text(cx)),
        action,
        os_action: None,
        checked: false,
        disabled: false,
    };
    let edit =
        |message: Msg, action: Box<dyn Action>, os_action: OsAction, cx: &App| MenuItem::Action {
            name: without_word_ends(&message.text(cx)),
            action,
            os_action: Some(os_action),
            checked: false,
            disabled: false,
        };
    let screens = Menu::ALL
        .into_iter()
        .filter(|menu| *menu != Menu::Settings)
        .map(|menu| item(menu.name(), Box::new(ShowMenu(menu)), cx));
    let sidebar = if is_sidebar_hidden {
        Msg::SidebarShow
    } else {
        Msg::SidebarHide
    };
    let view = [
        item(sidebar, Box::new(ToggleSidebar), cx),
        MenuItem::separator(),
    ]
    .into_iter()
    .chain(screens);
    let menus = vec![
        MenuBar::new(Msg::AppName.text(cx)).items([
            item(Msg::MenuAbout, Box::new(About), cx),
            MenuItem::separator(),
            item(Msg::MenuSettings, Box::new(OpenSettings), cx),
            MenuItem::separator(),
            item(Msg::MenuHide, Box::new(Hide), cx),
            item(Msg::MenuHideOthers, Box::new(HideOthers), cx),
            item(Msg::MenuShowAll, Box::new(ShowAll), cx),
            MenuItem::separator(),
            item(Msg::MenuQuit, Box::new(Quit), cx),
        ]),
        MenuBar::new(Msg::MenuFile.text(cx)).items([
            item(Msg::MenuOpenFolder, Box::new(OpenFolder), cx),
            MenuItem::separator(),
            item(Msg::MenuCloseWindow, Box::new(CloseWindow), cx),
        ]),
        MenuBar::new(Msg::MenuEdit.text(cx)).items([
            edit(Msg::MenuUndo, Box::new(input::Undo), OsAction::Undo, cx),
            edit(Msg::MenuRedo, Box::new(input::Redo), OsAction::Redo, cx),
            MenuItem::separator(),
            edit(Msg::MenuCut, Box::new(input::Cut), OsAction::Cut, cx),
            edit(Msg::MenuCopy, Box::new(input::Copy), OsAction::Copy, cx),
            edit(Msg::MenuPaste, Box::new(input::Paste), OsAction::Paste, cx),
            edit(
                Msg::MenuSelectAll,
                Box::new(input::SelectAll),
                OsAction::SelectAll,
                cx,
            ),
        ]),
        MenuBar::new(Msg::MenuView.text(cx)).items(view.collect::<Vec<_>>()),
        MenuBar::new(Msg::MenuWindow.text(cx)).items([
            item(Msg::MenuMinimize, Box::new(Minimize), cx),
            item(Msg::MenuZoom, Box::new(Zoom), cx),
        ]),
    ];
    cx.set_menus(menus);
}
