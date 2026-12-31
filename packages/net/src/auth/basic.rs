use pirap_application::ports::SendError;
use pirap_domain::SecretValue;

use super::added::Added;
use super::encoding::base64;
use crate::wire::Unsigned;

pub fn sign(
    username: &str,
    password: &SecretValue,
    request: &mut Unsigned<'_>,
    added: &mut Added,
) -> Result<(), SendError> {
    let login = base64(format!("{username}:{}", password.expose()).as_bytes());
    added.authorization(request, &format!("Basic {login}"))
}
