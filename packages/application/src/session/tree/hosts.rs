use std::collections::{BTreeMap, BTreeSet};

use pirap_domain::{Carried, Delivery, DocKind, DocPath, SecretSlot};

use super::super::WorkspaceSession;
use super::carry::Holder;
use super::plan::Plan;
use crate::sending::Level;

impl WorkspaceSession {
    pub(super) fn known_hosts_after(&self, plan: &Plan) -> BTreeSet<Delivery> {
        let known = self.app.store.known_deliveries(&self.root);
        let known = known.unwrap_or_default();
        if known.is_empty() || plan.documents.is_empty() {
            return BTreeSet::new();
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
        for environment in environments.chain([None::<Level>]) {
            on_screen.environment = environment;
            if let Ok(prepared) = self.prepare_to_send(&on_screen) {
                deliveries.extend(prepared.deliveries);
                deliveries.extend(prepared.of_the_login);
            }
        }
        deliveries
    }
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
