use std::collections::BTreeSet;

use pirap_domain::{BranchKey, DocPath, TabMenu, TabSet, WorkspaceState};

pub fn open(state: &mut WorkspaceState, menu: TabMenu, path: &DocPath) {
    let set = state.open_tabs.entry(menu).or_default();
    if !set.tabs.contains(path) {
        set.tabs.push(path.clone());
    }
    set.active = Some(path.clone());
}

pub fn close(state: &mut WorkspaceState, menu: TabMenu, path: &DocPath) {
    if let Some(set) = state.open_tabs.get_mut(&menu) {
        keep_only(set, |tab| tab != path);
    }
}

pub fn close_everywhere(state: &mut WorkspaceState, path: &DocPath) {
    close_missing(state, |tab| tab != path);
}

pub fn close_missing(state: &mut WorkspaceState, still_exists: impl Fn(&DocPath) -> bool) {
    for set in state.open_tabs.values_mut() {
        keep_only(set, &still_exists);
    }
}

pub fn leave_branch(
    state: &mut WorkspaceState,
    branch: &BranchKey,
    with_drafts: &BTreeSet<DocPath>,
) {
    for (menu, set) in &mut state.open_tabs {
        let parked: Vec<DocPath> = set
            .tabs
            .iter()
            .filter(|tab| with_drafts.contains(*tab))
            .cloned()
            .collect();
        if parked.is_empty() {
            continue;
        }
        if let Some(active) = set.active.as_ref().filter(|tab| parked.contains(tab)) {
            state
                .active_draft_tabs
                .entry(branch.clone())
                .or_default()
                .insert(*menu, active.clone());
        }
        state
            .draft_tabs
            .entry(branch.clone())
            .or_default()
            .insert(*menu, parked);
        keep_only(set, |tab| !with_drafts.contains(tab));
    }
}

pub fn arrive_at_branch(
    state: &mut WorkspaceState,
    branch: &BranchKey,
    still_exists: impl Fn(&DocPath) -> bool,
) {
    let parked = state.draft_tabs.remove(branch).unwrap_or_default();
    let active = state.active_draft_tabs.remove(branch).unwrap_or_default();
    for (menu, tabs) in parked {
        let set = state.open_tabs.entry(menu).or_default();
        for tab in tabs {
            if !set.tabs.contains(&tab) {
                set.tabs.push(tab);
            }
        }
    }
    for (menu, tab) in active {
        state.open_tabs.entry(menu).or_default().active = Some(tab);
    }
    close_missing(state, still_exists);
}

fn keep_only(set: &mut TabSet, keep: impl Fn(&DocPath) -> bool) {
    let active_at = set
        .active
        .as_ref()
        .and_then(|active| set.tabs.iter().position(|tab| tab == active));
    let kept_before_active = set
        .tabs
        .iter()
        .take(active_at.unwrap_or_default())
        .filter(|tab| keep(tab))
        .count();
    set.tabs.retain(|tab| keep(tab));
    if !set
        .active
        .as_ref()
        .is_some_and(|tab| set.tabs.contains(tab))
    {
        set.active = set
            .tabs
            .get(kept_before_active)
            .or(set.tabs.last())
            .cloned();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(name: &str) -> DocPath {
        format!("environments/{name}.yaml").parse().unwrap()
    }

    fn state(tabs: &[&str], active: &str) -> WorkspaceState {
        let mut state = WorkspaceState::default();
        for tab in tabs.iter().chain([&active]) {
            open(&mut state, TabMenu::Environment, &path(tab));
        }
        state
    }

    fn shown(state: &WorkspaceState) -> (Vec<&str>, Option<&str>) {
        let set = &state.open_tabs[&TabMenu::Environment];
        (
            set.tabs.iter().map(DocPath::file_stem).collect(),
            set.active.as_ref().map(DocPath::file_stem),
        )
    }

    #[test]
    fn closing_the_active_tab_selects_the_next_one() {
        let mut state = state(&["a", "b", "c"], "b");
        close(&mut state, TabMenu::Environment, &path("b"));
        assert_eq!(shown(&state), (vec!["a", "c"], Some("c")));
        close(&mut state, TabMenu::Environment, &path("c"));
        assert_eq!(shown(&state), (vec!["a"], Some("a")));
        close(&mut state, TabMenu::Environment, &path("a"));
        assert_eq!(shown(&state), (vec![], None));
    }

    #[test]
    fn a_tab_with_a_draft_waits_with_its_branch() {
        let main: BranchKey = "branch:main".parse().unwrap();
        let feature: BranchKey = "branch:feature".parse().unwrap();
        let mut state = state(&["a", "b", "c"], "b");
        leave_branch(&mut state, &main, &BTreeSet::from([path("b")]));
        assert_eq!(shown(&state), (vec!["a", "c"], Some("c")));
        arrive_at_branch(&mut state, &feature, |tab| *tab != path("c"));
        assert_eq!(shown(&state), (vec!["a"], Some("a")));
        leave_branch(&mut state, &feature, &BTreeSet::new());
        arrive_at_branch(&mut state, &main, |_| true);
        assert_eq!(shown(&state), (vec!["a", "b"], Some("b")));
        assert!(state.draft_tabs.is_empty() && state.active_draft_tabs.is_empty());
    }
}
