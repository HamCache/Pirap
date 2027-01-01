use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use pirap_domain::{Address, Carried, Delivery, DocKind, DocPath, SecretSlot, VarName};

use super::super::tokens::for_a_login;
use super::super::{State, WorkspaceSession};
use super::carry::{Holder, Reading};
use super::plan::Plan;
use super::surroundings::Surroundings;
use crate::ports::StopSwitch;
use crate::sending::{
    Around, Level, OnScreen, Prepared, ValuesOfScripts, deliveries_to, deliveries_to_the_browser,
};

const LONGEST_LOOK: Duration = Duration::from_secs(5);

struct AllThatWasAgreed<'a>(&'a WorkspaceSession);

impl ValuesOfScripts for AllThatWasAgreed<'_> {
    fn may_hide_a_secret(&self, collection: &DocPath, home: &DocPath) -> bool {
        self.0.may_hide_a_secret(collection, home)
    }

    fn reached_something_private(&self) -> bool {
        true
    }
}

impl WorkspaceSession {
    pub(super) fn known_hosts_after(&self, plan: &Plan) -> Vec<Delivery> {
        let known = self.app.store.known_deliveries(&self.root);
        let known = known.unwrap_or_default();
        if known.is_empty() || plan.documents.is_empty() {
            return Vec::new();
        }
        let requests = plan.documents.iter();
        let requests = requests.filter(|path| path.kind() == DocKind::Request);
        let until = Instant::now() + LONGEST_LOOK;
        let requests = requests.take_while(|_| Instant::now() < until);
        let deliveries =
            requests.flat_map(|request| self.deliveries_in_every_environment(request, until));
        deliveries
            .filter(|delivery| known.contains(&delivery.key()))
            .filter_map(|delivery| moved_with(delivery, plan))
            .collect()
    }

    fn deliveries_in_every_environment(&self, request: &DocPath, until: Instant) -> Vec<Delivery> {
        let (on_screen, environments, mentioned) = {
            let state = self.state();
            let mentioned = state.names_mentioned_around(request);
            (state.on_screen(request), state.environments(), mentioned)
        };
        let Ok(mut on_screen) = on_screen else {
            return Vec::new();
        };
        let mut deliveries_with = |environment: Option<Level>| {
            on_screen.environment = environment;
            let stop = StopSwitch::default();
            let around = Around {
                scripts: &AllThatWasAgreed(self),
                ..self.around(None, &stop)
            };
            let prepared = self.prepare_to_send(&on_screen, around);
            let prepared = prepared.ok().into_iter();
            prepared
                .flat_map(|prepared| all_that_may_go_out(&on_screen, prepared))
                .collect::<Vec<Delivery>>()
        };
        let without_an_environment = deliveries_with(None);
        let mut deliveries = without_an_environment.clone();
        for (path, level) in environments {
            if Instant::now() >= until {
                break;
            }
            let environment = Surroundings::of_an_environment(level.clone());
            if environment.declared().is_disjoint(&mentioned) {
                let same = without_an_environment.iter().cloned();
                deliveries.extend(same.map(|delivery| Delivery {
                    environment: Some(path.clone()),
                    ..delivery
                }));
            } else {
                deliveries.extend(deliveries_with(Some(level)));
            }
        }
        deliveries
    }
}

impl State {
    fn names_mentioned_around(&self, request: &DocPath) -> BTreeSet<VarName> {
        let around = request.groups_around().into_iter();
        let around = around.chain([request.clone(), DocPath::globals()]);
        around
            .flat_map(|path| self.names_used_in(&path, Reading::TheScreen).0)
            .collect()
    }
}

fn all_that_may_go_out(on_screen: &OnScreen, prepared: Prepared) -> BTreeSet<Delivery> {
    let Prepared {
        order,
        login,
        environment,
        mut deliveries,
        ..
    } = prepared;
    let environment = environment.as_ref();
    let by_a_script = Carried::Script {
        document: on_screen.holder_of_the_scripts().clone(),
    };
    if let Ok(address) = Address::of(&order.url) {
        let carried = BTreeSet::from([by_a_script.clone()]);
        deliveries.append(&mut deliveries_to(
            &address,
            &order.settings,
            carried,
            environment,
        ));
    }
    if let Some(login) = login {
        let settings = for_a_login(&order.settings);
        let mut carried = login.everything_it_carries();
        carried.insert(by_a_script);
        for address in login.written_addresses() {
            deliveries.append(&mut deliveries_to_the_browser(
                &address,
                carried.clone(),
                environment,
            ));
            deliveries.append(&mut deliveries_to(
                &address,
                &settings,
                carried.clone(),
                environment,
            ));
        }
    }
    deliveries
}

fn moved_with(delivery: Delivery, plan: &Plan) -> Option<Delivery> {
    let what = match &delivery.what {
        Carried::Secret { document, slot } => {
            let (document, slot) = moved_holder(document, slot, &plan.holders, plan)?;
            Carried::Secret { document, slot }
        }
        Carried::Certificate {
            document,
            row,
            file,
            written,
            is_elsewhere,
        } => Carried::Certificate {
            document: plan.relocation.target_of(document)?,
            row: row.clone(),
            file: file.clone(),
            written: written.clone(),
            is_elsewhere: *is_elsewhere,
        },
        Carried::Attached {
            document,
            file,
            written,
            is_elsewhere,
        } => Carried::Attached {
            document: plan.relocation.target_of(document)?,
            file: file.clone(),
            written: written.clone(),
            is_elsewhere: *is_elsewhere,
        },
        Carried::Script { document } => Carried::Script {
            document: plan.relocation.target_of(document)?,
        },
        Carried::Cookies => return None,
    };
    Some(Delivery { what, ..delivery })
}

fn moved_holder(
    document: &DocPath,
    slot: &SecretSlot,
    holders: &BTreeMap<Holder, Holder>,
    plan: &Plan,
) -> Option<(DocPath, SecretSlot)> {
    if let Some(document) = plan.relocation.target_of(document) {
        return Some((document, slot.clone()));
    }
    let name = slot.as_variable()?;
    let (document, name) = holders.get(&(document.clone(), name))?;
    Some((document.clone(), SecretSlot::variable(name)))
}
