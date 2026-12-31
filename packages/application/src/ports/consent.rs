use pirap_domain::Delivery;

use super::StopSwitch;

pub trait Consent: Send + Sync {
    fn may_deliver(&self, new: &[Delivery], stop: &StopSwitch) -> bool;
}
