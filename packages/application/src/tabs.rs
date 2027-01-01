use std::collections::{BTreeMap, BTreeSet};

use pirap_domain::{BranchKey, DocPath, TabMenu, TabSet, WorkspaceState};

pub fn open(state: &mut WorkspaceState, menu: TabMenu, path: &DocPath) {
    let set = state.open_tabs.entry(menu).or_default();
    if !set.tabs.contains(path) {
        set.tabs.push(path.clone());
    }
    set.active = Some(path.clone());
}

pub fn open_for_good(state: &mut WorkspaceState, menu: TabMenu, path: &DocPath) {
    open(state, menu, path);
    keep(state, menu, path);
}

pub fn open_as_a_preview(state: &mut WorkspaceState, menu: TabMenu, path: &DocPath) {
    let set = state.open_tabs.entry(menu).or_default();
    if !set.tabs.contains(path) {
        let before = set.preview.replace(path.clone());
        let place = before.and_then(|before| set.tabs.iter().position(|tab| *tab == before));
        match place {
            Some(place) => set.tabs[place] = path.clone(),
            None => set.tabs.push(path.clone()),
        }
    }
    set.active = Some(path.clone());
}

pub fn keep(state: &mut WorkspaceState, menu: TabMenu, path: &DocPath) {
    if let Some(set) = state.open_tabs.get_mut(&menu) {
        set.preview.take_if(|preview| preview == path);
    }
}

pub fn keep_everywhere(state: &mut WorkspaceState, path: &DocPath) {
    for set in state.open_tabs.values_mut() {
        set.preview.take_if(|preview| preview == path);
    }
}

pub fn rename(state: &mut WorkspaceState, from: &DocPath, to: &DocPath) {
    let renamed = |tab: &mut DocPath| {
        if tab == from {
            tab.clone_from(to);
        }
    };
    for set in state.open_tabs.values_mut() {
        set.tabs.iter_mut().for_each(renamed);
        set.active.iter_mut().for_each(renamed);
        set.preview.iter_mut().for_each(renamed);
    }
}

pub fn close(state: &mut WorkspaceState, menu: TabMenu, path: &DocPath) {
    if let Some(set) = state.open_tabs.get_mut(&menu) {
        keep_only(set, |tab| tab != path);
    }
    for menus in state.tabs_when_left.values_mut() {
        if let Some(tabs) = menus.get_mut(&menu) {
            tabs.retain(|tab| tab != path);
        }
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
    let open_tabs = state.open_tabs.iter();
    let left: BTreeMap<TabMenu, Vec<DocPath>> = open_tabs
        .filter(|(_, set)| !set.tabs.is_empty())
        .map(|(menu, set)| (*menu, set.tabs.clone()))
        .collect();
    if left.is_empty() {
        state.tabs_when_left.remove(branch);
    } else {
        state.tabs_when_left.insert(branch.clone(), left);
    }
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
    let left = state.tabs_when_left.remove(branch).unwrap_or_default();
    for (menu, order) in left {
        put_back_in_order(state.open_tabs.entry(menu).or_default(), &order);
    }
    for (menu, tab) in active {
        state.open_tabs.entry(menu).or_default().active = Some(tab);
    }
    close_missing(state, still_exists);
}

fn put_back_in_order(set: &mut TabSet, order: &[DocPath]) {
    let place = |tab: &DocPath| order.iter().position(|known| known == tab);
    let new = set.tabs.iter().filter(|tab| place(tab).is_none()).cloned();
    set.tabs = order.iter().cloned().chain(new).collect();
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
    set.preview.take_if(|tab| !keep(tab));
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
        assert_eq!(shown(&state), (vec!["a", "b", "c"], Some("b")));
        assert!(state.tabs_when_left.contains_key(&feature));
        assert!(state.draft_tabs.is_empty() && state.active_draft_tabs.is_empty());
    }

    #[test]
    fn a_tab_that_was_closed_on_another_branch_stays_closed() {
        let main: BranchKey = "branch:main".parse().unwrap();
        let feature: BranchKey = "branch:feature".parse().unwrap();
        let mut state = state(&["a", "b", "c"], "a");
        leave_branch(&mut state, &main, &BTreeSet::new());
        arrive_at_branch(&mut state, &feature, |_| true);
        close(&mut state, TabMenu::Environment, &path("b"));
        open(&mut state, TabMenu::Environment, &path("d"));
        leave_branch(&mut state, &feature, &BTreeSet::new());
        arrive_at_branch(&mut state, &main, |_| true);
        assert_eq!(shown(&state), (vec!["a", "c", "d"], Some("d")));
    }

    #[test]
    fn one_preview_takes_the_place_of_the_other_until_it_is_kept() {
        let menu = TabMenu::Environment;
        let mut state = state(&["a"], "b");
        open_as_a_preview(&mut state, menu, &path("c"));
        open(&mut state, menu, &path("d"));
        open_as_a_preview(&mut state, menu, &path("e"));
        assert_eq!(shown(&state), (vec!["a", "b", "e", "d"], Some("e")));
        keep(&mut state, menu, &path("e"));
        open_as_a_preview(&mut state, menu, &path("f"));
        assert_eq!(shown(&state), (vec!["a", "b", "e", "d", "f"], Some("f")));
        open_as_a_preview(&mut state, menu, &path("a"));
        assert_eq!(state.open_tabs[&menu].preview, Some(path("f")));
        close(&mut state, menu, &path("f"));
        assert_eq!(state.open_tabs[&menu].preview, None);
    }
}
