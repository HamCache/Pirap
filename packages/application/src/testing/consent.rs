use std::sync::Mutex;

use pirap_domain::Delivery;

use super::lock;
use crate::ports::{Consent, PackageQuestion, StopSwitch, VaultQuestion};

type Decide = dyn Fn(&[Delivery], &StopSwitch) -> bool + Send + Sync;
type DecideOnTheVault = dyn Fn(&VaultQuestion, &StopSwitch) -> bool + Send + Sync;
type DecideOnPackages = dyn Fn(&PackageQuestion, &StopSwitch) -> bool + Send + Sync;

pub struct FakeConsent {
    decide: Box<Decide>,
    decide_on_the_vault: Box<DecideOnTheVault>,
    decide_on_packages: Box<DecideOnPackages>,
    asked: Mutex<Vec<Vec<Delivery>>>,
    asked_for_the_vault: Mutex<Vec<VaultQuestion>>,
    asked_for_packages: Mutex<Vec<PackageQuestion>>,
}

impl FakeConsent {
    pub fn new(decide: impl Fn(&[Delivery], &StopSwitch) -> bool + Send + Sync + 'static) -> Self {
        Self {
            decide: Box::new(decide),
            decide_on_the_vault: Box::new(|_, _| false),
            decide_on_packages: Box::new(|_, _| false),
            asked: Mutex::default(),
            asked_for_the_vault: Mutex::default(),
            asked_for_packages: Mutex::default(),
        }
    }

    pub fn yes() -> Self {
        Self::new(|_, _| true)
    }

    pub fn no() -> Self {
        Self::new(|_, _| false)
    }

    pub fn on_the_vault(
        mut self,
        decide: impl Fn(&VaultQuestion, &StopSwitch) -> bool + Send + Sync + 'static,
    ) -> Self {
        self.decide_on_the_vault = Box::new(decide);
        self
    }

    pub fn on_packages(
        mut self,
        decide: impl Fn(&PackageQuestion, &StopSwitch) -> bool + Send + Sync + 'static,
    ) -> Self {
        self.decide_on_packages = Box::new(decide);
        self
    }

    pub fn asked_for_packages(&self) -> Vec<PackageQuestion> {
        lock(&self.asked_for_packages).clone()
    }

    pub fn asked(&self) -> Vec<Vec<Delivery>> {
        lock(&self.asked).clone()
    }

    pub fn asked_for_the_vault(&self) -> Vec<VaultQuestion> {
        lock(&self.asked_for_the_vault).clone()
    }
}

impl Consent for FakeConsent {
    fn may_deliver(&self, new: &[Delivery], stop: &StopSwitch) -> bool {
        lock(&self.asked).push(new.to_vec());
        (self.decide)(new, stop)
    }

    fn may_use_the_vault(&self, question: &VaultQuestion, stop: &StopSwitch) -> bool {
        lock(&self.asked_for_the_vault).push(question.clone());
        (self.decide_on_the_vault)(question, stop)
    }

    fn may_download_packages(&self, question: &PackageQuestion, stop: &StopSwitch) -> bool {
        lock(&self.asked_for_packages).push(question.clone());
        (self.decide_on_packages)(question, stop)
    }
}
