use std::path::PathBuf;

use pirap_domain::{Address, Carried, CertificateRow, DocPath, SecretSlot, SecretValue};

use super::fill::{Filled, Filling};
use super::{FileUse, OnScreen, SendProblem};
use crate::ports::Certificate;

pub(crate) trait FilesHere {
    fn chosen(&self, purpose: FileUse, file: &str) -> Result<PathBuf, SendProblem>;

    fn of_a_row(
        &self,
        collection: &DocPath,
        row: &CertificateRow,
    ) -> Result<RowCertificate, SendProblem>;
}

pub(crate) struct RowCertificate {
    pub certificate: Certificate,
    pub carried: Carried,
}

pub(super) fn certificate_by_host(
    on_screen: &OnScreen,
    url: &str,
    files: &dyn FilesHere,
    filling: &mut Filling<'_>,
    of_the_proxy: &mut Filled,
) -> Option<Result<RowCertificate, SendProblem>> {
    let collection = on_screen.collection()?;
    let address = Address::of(url).ok()?;
    let mut rows = collection.group.client_certificates.iter();
    let row = rows.find(|row| row.is_for(&address))?;
    let slot = SecretSlot::certificate_of_a_row(&row.id);
    let mut kept_here = Filled::default();
    let passphrase = filling.secret_field(collection, &slot, Some(&row.passphrase), &mut kept_here);
    of_the_proxy.secrets.append(&mut kept_here.secrets);
    let found = files.of_a_row(&collection.path, row);
    Some(found.map(|found| {
        RowCertificate {
            certificate: found
                .certificate
                .with_passphrase(SecretValue::new(passphrase)),
            ..found
        }
    }))
}
