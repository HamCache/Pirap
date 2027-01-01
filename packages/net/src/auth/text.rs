use pirap_application::ports::SendError;
use pirap_domain::SecretValue;
use pirap_domain::request::Place;

use super::added::Added;
use crate::wire::Unsigned;

pub fn sign(
    place: Place,
    name: &str,
    value: &SecretValue,
    request: &mut Unsigned<'_>,
    added: &mut Added,
) -> Result<(), SendError> {
    added.put(request, place, name, value.expose())
}
