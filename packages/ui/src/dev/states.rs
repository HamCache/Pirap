use gpui_kit::{Context, Window};
use pirap_domain::{
    BranchKey, BranchName, CommitId, DocPath, FileStem, Timestamp, VarName, WorkspaceRoot,
};

use crate::screens::{branches, choose, environment, git, history, request, settings};
use crate::shared::Menu;
use crate::shell::{Shell, rail};

pub const NOW: i64 = 1_798_641_200_000;
pub(crate) const MINUTE: i64 = 60_000;
pub(crate) const HOUR: i64 = 60 * MINUTE;
pub(crate) const DAY: i64 = 24 * HOUR;

pub const STATES: &[&str] = &[
    "ws-recent",
    "ws-first",
    "ws-found",
    "ws-error",
    "req-tabs",
    "req-new",
    "req-empty",
    "req-first",
    "req-close",
    "req-conflict",
    "req-save-to",
    "req-guard",
    "req-moved",
    "req-changes",
    "req-naming",
    "req-no-collections",
    "req-example",
    "req-ok",
    "req-sending",
    "req-stopped",
    "req-error",
    "req-missing",
    "req-newhost",
    "req-newhost-script",
    "req-newhost-cookies",
    "req-newhost-file",
    "req-tls",
    "req-answer-headers",
    "req-answer-cookies",
    "req-answer-tests",
    "req-answer-empty",
    "req-answer-binary",
    "req-answer-picture",
    "req-answer-markdown",
    "req-answer-not-json",
    "req-answer-large",
    "req-answer-too-large",
    "req-params",
    "req-params-path",
    "req-auth",
    "req-auth-hidden",
    "req-auth-inherit",
    "req-auth-none",
    "req-auth-api-key",
    "req-auth-jwt",
    "req-auth-digest",
    "req-auth-oauth1",
    "req-auth-aws",
    "req-auth-ntlm",
    "req-auth-hawk",
    "req-auth-edgegrid",
    "req-auth-oauth2",
    "req-auth-oauth2-client",
    "req-auth-oauth2-password",
    "req-auth-oauth2-implicit",
    "req-auth-openid",
    "req-auth-token-waiting",
    "req-auth-token-waiting-browser",
    "req-auth-token-got",
    "req-auth-token-other",
    "req-auth-token-refused",
    "req-auth-token-stopped",
    "req-headers",
    "req-headers-added",
    "req-header-sets",
    "req-set-name",
    "req-set-delete",
    "req-body",
    "req-body-none",
    "req-body-form",
    "req-body-form-unready",
    "req-body-urlencoded",
    "req-body-binary",
    "req-body-binary-missing",
    "req-body-graphql",
    "req-body-graphql-loading",
    "req-body-graphql-failed",
    "req-body-graphql-loaded",
    "req-script",
    "req-script-off",
    "req-script-error",
    "req-settings",
    "req-settings-proxy",
    "req-settings-tls",
    "req-settings-wrong",
    "req-docs",
    "req-docs-none",
    "env-list",
    "env-no-side",
    "env-changed",
    "env-source-unread",
    "env-import",
    "env-compose",
    "env-warn",
    "env-error",
    "env-broken",
    "env-edit",
    "env-lines",
    "env-unwritten",
    "env-unwritten-quit",
    "env-unwritten-row",
    "env-row-menu",
    "env-row-menu-secret",
    "env-row-menu-local",
    "env-row-off",
    "env-env-menu",
    "env-rename",
    "env-duplicate",
    "env-delete",
    "env-delete-kept",
    "env-source-ask",
    "env-newer",
    "env-newer-edit",
    "env-stray",
    "env-stray-edit",
    "env-script-secret",
    "env-import-newer",
    "env-recent",
    "env-other-window",
    "env-tracked",
    "env-unignored",
    "env-found-tracked",
    "env-found-open",
    "env-leak",
    "env-leak-copy",
    "env-leak-name",
    "env-moved",
    "env-asis",
    "env-empty",
    "env-conflict",
    "env-export",
    "env-export-secret",
    "env-export-all",
    "env-export-left",
    "env-export-error",
    "env-export-done",
    "hist-list",
    "hist-mcp",
    "hist-none",
    "hist-empty",
    "hist-error",
    "hist-tracked",
    "hist-unignored",
    "hist-request",
    "hist-request-tests",
    "hist-request-stopped",
    "hist-request-failed",
    "hist-request-script",
    "hist-request-host",
    "hist-request-skipped",
    "hist-request-empty",
    "set-general",
    "set-history",
    "set-unread",
    "set-ask",
    "set-over",
    "set-confirm",
    "set-cleared",
    "set-error",
    "set-newer",
    "git-changes",
    "git-tree",
    "git-outside",
    "git-nomsg",
    "git-secret",
    "git-hook",
    "git-done",
    "git-clean",
    "git-merge",
    "git-graph",
    "git-nogit",
    "git-nogit-failed",
    "git-nogit-running",
    "git-first",
    "git-binary",
    "git-large",
    "git-running",
    "git-quitting",
    "git-quit-message",
    "git-secret-message",
    "git-no-convert",
    "git-secrets",
    "git-unchecked",
    "git-private",
    "git-by-hook",
    "git-head-moved",
    "git-late",
    "git-late-first",
    "branch",
    "branch-other",
    "branch-refused",
    "branch-switching",
    "branch-none",
    "branch-long",
    "footer-none",
    "footer-long",
    "rail-drag",
    "rail-menu",
    "soon",
];

pub fn root(path: &str) -> WorkspaceRoot {
    WorkspaceRoot::new(path).expect("test paths are absolute")
}

pub fn environment(name: &str) -> DocPath {
    DocPath::environment(&FileStem::parse(name).expect("test names are valid"))
}

pub fn variable(name: &str) -> VarName {
    VarName::parse(name).expect("test names are valid")
}

pub(crate) fn named(branch: &str) -> BranchKey {
    BranchKey::Named(branch_name(branch))
}

pub fn branch_name(branch: &str) -> BranchName {
    BranchName::parse(branch).expect("test branches are valid")
}

pub fn commit(short: &str) -> CommitId {
    CommitId::parse(&format!("{short:0<40}")).expect("test commits are hex")
}

pub fn is_chooser(state: &str) -> bool {
    state.starts_with("ws-")
}

pub fn show(shell: &mut Shell, state: &str, window: &mut Window, cx: &mut Context<Shell>) -> bool {
    let (group, name) = state.split_once('-').unwrap_or((state, ""));
    if group == "ws" {
        return match choose::states::chooser_state(name) {
            Some(model) => {
                shell.choose(model, cx);
                true
            }
            None => false,
        };
    }
    let chooser = choose::states::chooser_state("recent").unwrap_or_default();
    let shop = chooser.recent[0].root.clone();
    shell.choose(chooser, cx);
    shell.enter(shop, cx);
    shell.branches.update(cx, |panel, cx| {
        panel.now = Timestamp::from_millis(NOW);
        panel.set(branches::states::git(), cx);
    });
    shell.environment.update(cx, |screen, cx| {
        screen.set(environment::states::dev(), window, cx)
    });
    match group {
        "req" => {
            if name == "answer-markdown" {
                request::RequestScreen::preview_the_next_answer(cx);
            }
            if name == "headers-added" {
                request::RequestScreen::preview_the_added_headers(cx);
            }
            return request::states::show(shell, name, window, cx);
        }
        "env" => return environment::states::show(shell, name, window, cx),
        "hist" => return history::states::show(shell, name, window, cx),
        "set" => return settings::states::show(shell, name, window, cx),
        "git" => return git::states::show(shell, name, window, cx),
        "branch" => return branches::states::show(shell, name, window, cx),
        "footer" => return branches::states::show_closed(shell, name, cx),
        "rail" => return rail::states::show(shell, name, window, cx),
        "soon" => shell.show(Menu::Flows, cx),
        _ => return false,
    }
    true
}
