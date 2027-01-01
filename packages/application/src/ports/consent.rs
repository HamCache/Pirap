use pirap_domain::Delivery;

use super::{PackageQuestion, StopSwitch, VaultQuestion};

pub trait Consent: Send + Sync {
    fn may_deliver(&self, new: &[Delivery], stop: &StopSwitch) -> bool;

    fn may_use_the_vault(&self, _question: &VaultQuestion, _stop: &StopSwitch) -> bool {
        false
    }

    fn may_download_packages(&self, _question: &PackageQuestion, _stop: &StopSwitch) -> bool {
        false
    }
}
