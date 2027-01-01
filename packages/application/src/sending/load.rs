use std::collections::{BTreeMap, BTreeSet};

use pirap_domain::{Address, Carried, ServerOrigin};

#[derive(Debug, Clone, Default)]
pub(crate) struct Load {
    for_anyone: BTreeSet<Carried>,
    answers: BTreeMap<ServerOrigin, Carried>,
}

impl Load {
    pub fn insert(&mut self, carried: Carried) {
        self.for_anyone.insert(carried);
    }

    pub fn insert_answers_of(&mut self, origins: &BTreeSet<ServerOrigin>, carried: &Carried) {
        let origins = origins.iter().cloned();
        self.answers
            .extend(origins.map(|origin| (origin, carried.clone())));
    }

    pub fn add(&mut self, other: Self) {
        self.for_anyone.extend(other.for_anyone);
        self.answers.extend(other.answers);
    }

    pub fn is_empty(&self) -> bool {
        self.for_anyone.is_empty() && self.answers.is_empty()
    }

    pub fn to(self, address: &Address) -> BTreeSet<Carried> {
        let to = ServerOrigin::of(address);
        self.into_what_all_get_but(Some(&to))
    }

    pub fn into_what_anyone_gets(self) -> BTreeSet<Carried> {
        self.into_what_all_get_but(None)
    }

    fn into_what_all_get_but(self, own: Option<&ServerOrigin>) -> BTreeSet<Carried> {
        let Self {
            mut for_anyone,
            answers,
        } = self;
        let foreign = answers.into_iter().filter(|(from, _)| Some(from) != own);
        for_anyone.extend(foreign.map(|(_, carried)| carried));
        for_anyone
    }
}

impl Extend<Carried> for Load {
    fn extend<T: IntoIterator<Item = Carried>>(&mut self, more: T) {
        self.for_anyone.extend(more);
    }
}
