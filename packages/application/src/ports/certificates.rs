use std::collections::BTreeMap;

use pirap_domain::CertificateId;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CertificateFiles {
    Pem { certificate: String, key: String },
    Pfx(String),
}

pub type CertificatePaths = BTreeMap<CertificateId, CertificateFiles>;
