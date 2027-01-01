use pirap_domain::Delivery;

use super::{StopSwitch, VaultQuestion};

pub trait Consent: Send + Sync {
    fn may_deliver(&self, new: &[Delivery], stop: &StopSwitch) -> bool;

    fn may_use_the_vault(&self, _question: &VaultQuestion, _stop: &StopSwitch) -> bool {
        false
    }
}
