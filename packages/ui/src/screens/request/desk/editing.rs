use gpui_kit::{Context, Window};
use pirap_application::session::EditPlace;
use pirap_domain::request::Request;
use pirap_domain::{Document, Group};

use crate::desk::Desk;
use crate::screens::request::model::RequestChange;

fn put(change: RequestChange, request: &mut Request) {
    match change {
        RequestChange::Address(line) => request.type_address(&line),
        RequestChange::Method(method) => request.method = method,
        RequestChange::Params(params) => request.params = params,
        RequestChange::PathVariables(rows) => request.path_variables = rows,
        RequestChange::Headers(headers) => request.headers = headers,
        RequestChange::AddedHeadersOff(names) => request.added_headers_off = names,
        RequestChange::Body(body) => request.body = body,
        RequestChange::Auth(auth) => request.auth = auth,
        RequestChange::Settings(settings) => request.settings = *settings,
        RequestChange::BeforeRequest(script) => request.scripts.before_request = script,
        RequestChange::AfterResponse(script) => request.scripts.after_response = script,
        RequestChange::Docs(docs) => request.docs = docs,
        RequestChange::Version(_)
        | RequestChange::Presets(_)
        | RequestChange::GroupName(_)
        | RequestChange::Certificates(_)
        | RequestChange::Secret { .. } => {}
    }
}

fn put_in_a_group(change: RequestChange, group: &mut Group) {
    match change {
        RequestChange::Headers(headers) => group.headers = headers,
        RequestChange::Auth(auth) => group.auth = auth,
        RequestChange::BeforeRequest(script) => group.scripts.before_request = script,
        RequestChange::AfterResponse(script) => group.scripts.after_response = script,
        RequestChange::Docs(docs) => group.docs = docs,
        RequestChange::Version(version) => group.version = version,
        RequestChange::Presets(presets) => group.presets = presets,
        RequestChange::GroupName(name) => group.name = name,
        RequestChange::Certificates(rows) => group.client_certificates = rows,
        RequestChange::Settings(settings) => group.proxy = settings.proxy,
        RequestChange::Address(_)
        | RequestChange::Method(_)
        | RequestChange::Params(_)
        | RequestChange::PathVariables(_)
        | RequestChange::AddedHeadersOff(_)
        | RequestChange::Body(_)
        | RequestChange::Secret { .. } => {}
    }
}

impl Desk {
    pub(crate) fn edit_request(
        &mut self,
        place: &EditPlace,
        change: RequestChange,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.open.is_none() {
            return;
        }
        self.put_in_the_draft(place, change, cx);
        self.show_requests(window, cx);
        self.flush(window, cx);
    }

    pub(crate) fn put_in_the_draft(
        &mut self,
        place: &EditPlace,
        change: RequestChange,
        cx: &mut Context<Self>,
    ) {
        let Some(open) = &self.open else {
            return;
        };
        let landed = match change {
            RequestChange::Secret { slot, value } => {
                open.session.set_secret_field_at(place, &slot, value)
            }
            change => open.session.edit_document_at(place, |document| {
                if let Document::Request(request) = document {
                    put(change, request);
                } else if let Some(group) = document.group_mut() {
                    put_in_a_group(change, group);
                }
            }),
        };
        if let Err(error) = landed {
            self.complain(&error, cx);
        }
    }
}
