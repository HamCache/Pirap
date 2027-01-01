use pirap_application::session::{FieldState, SecretFieldView};
use pirap_domain::{AuthData, SecretSlot};

use super::changed;
use crate::screens::request::model::RequestModel;

pub(super) fn state(name: &str) -> Option<RequestModel> {
    Some(match name {
        "auth" => changed(|page| {
            let bearer = [("type", "bearer"), ("token", "{{api_token}}")];
            let bearer = bearer.map(|(key, value)| (key.to_owned(), value.into()));
            page.request.auth = Some(AuthData(bearer.into_iter().collect()));
            page.secrets = vec![SecretFieldView {
                slot: SecretSlot::auth_field("token"),
                state: FieldState::FilledByAVariable("{{api_token}}".to_owned()),
            }];
        }),
        "auth-hidden" => changed(|page| {
            let basic = [("type", "basic"), ("username", "shop-admin")];
            let basic = basic.map(|(key, value)| (key.to_owned(), value.into()));
            page.request.auth = Some(AuthData(basic.into_iter().collect()));
            page.secrets = vec![SecretFieldView {
                slot: SecretSlot::auth_field("password"),
                state: FieldState::OnThisComputer,
            }];
        }),
        _ => return None,
    })
}
