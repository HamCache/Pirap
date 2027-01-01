use std::collections::{BTreeMap, BTreeSet};

use pirap_domain::{Address, Carried, Delivery, DocKind, DocPath, SecretSlot};

use super::super::WorkspaceSession;
use super::super::tokens::for_a_login;
use super::carry::Holder;
use super::plan::Plan;
use crate::ports::StopSwitch;
use crate::sending::{Level, OnScreen, Prepared, deliveries_to, deliveries_to_the_browser};

impl WorkspaceSession {
    pub(super) fn known_hosts_after(&self, plan: &Plan) -> Vec<Delivery> {
        let known = self.app.store.known_deliveries(&self.root);
        let known = known.unwrap_or_default();
        if known.is_empty() || plan.documents.is_empty() {
            return Vec::new();
        }
        let requests = plan.documents.iter();
        let requests = requests.filter(|path| path.kind() == DocKind::Request);
        let deliveries = requests.flat_map(|request| self.deliveries_in_every_environment(request));
        deliveries
            .filter(|delivery| known.contains(&delivery.key()))
            .filter_map(|delivery| moved_with(delivery, plan))
            .collect()
    }

    fn deliveries_in_every_environment(&self, request: &DocPath) -> Vec<Delivery> {
        let (on_screen, environments) = {
            let state = self.state();
            (state.on_screen(request), state.environments())
        };
        let Ok(mut on_screen) = on_screen else {
            return Vec::new();
        };
        let environments = environments.into_iter().map(|(_, level)| Some(level));
        let mut deliveries = Vec::new();
        let stop = StopSwitch::default();
        for environment in environments.chain([None::<Level>]) {
            on_screen.environment = environment;
            let around = self.around(None, &stop);
            if let Ok(prepared) = self.prepare_to_send(&on_screen, around) {
                deliveries.extend(all_that_may_go_out(&on_screen, prepared));
            }
        }
        deliveries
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
        Carried::Certificate { document, file } => Carried::Certificate {
            document: plan.relocation.target_of(document)?,
            file: file.clone(),
        },
        Carried::Attached { document, file } => Carried::Attached {
            document: plan.relocation.target_of(document)?,
            file: file.clone(),
        },
        Carried::Script { document } => Carried::Script {
            document: plan.relocation.target_of(document)?,
        },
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
