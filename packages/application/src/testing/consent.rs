use std::sync::Mutex;

use pirap_domain::Delivery;

use super::lock;
use crate::ports::{Consent, StopSwitch};

type Decide = dyn Fn(&[Delivery], &StopSwitch) -> bool + Send + Sync;

pub struct FakeConsent {
    decide: Box<Decide>,
    asked: Mutex<Vec<Vec<Delivery>>>,
}

impl FakeConsent {
    pub fn new(decide: impl Fn(&[Delivery], &StopSwitch) -> bool + Send + Sync + 'static) -> Self {
        Self {
            decide: Box::new(decide),
            asked: Mutex::default(),
        }
    }

    pub fn yes() -> Self {
        Self::new(|_, _| true)
    }

    pub fn no() -> Self {
        Self::new(|_, _| false)
    }

    pub fn asked(&self) -> Vec<Vec<Delivery>> {
        lock(&self.asked).clone()
    }
}

impl Consent for FakeConsent {
    fn may_deliver(&self, new: &[Delivery], stop: &StopSwitch) -> bool {
        lock(&self.asked).push(new.to_vec());
        (self.decide)(new, stop)
    }
}
