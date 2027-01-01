use gpui_kit::base::TestSupportExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Role, SharedString, div, px};
use pirap_application::session::{LoadedSchema, SchemaProblem};
use pirap_components::{Button, Named as _, words};
use pirap_domain::graphql::UnreadableSchema;
use pirap_text::{Moment, Msg, digits};
use pirap_themes::tokens;

use crate::screens::request::RequestScreen;
use crate::screens::request::answer::failure::{About, Failure};
use crate::screens::request::model::{Page, RequestCommand};
use crate::screens::request::outcome::Reply;

const BUTTON: &str = "graphql-schema";

fn why(problem: &SchemaProblem, cx: &App) -> SharedString {
    let SchemaProblem::Unreadable { status, why } = problem else {
        return problem.to_string().into();
    };
    let status = digits(u64::from(*status));
    match why {
        UnreadableSchema::Refused(reason) => Msg::BodySchemaRefused {
            reason: reason.clone(),
        },
        UnreadableSchema::NotJson => Msg::BodySchemaNotJson { status },
        UnreadableSchema::TooLarge => Msg::BodySchemaTooLarge,
        UnreadableSchema::NotASchema => Msg::BodySchemaMissing { status },
    }
    .text(cx)
}

fn failure(page: &Page, cx: &App) -> Option<SharedString> {
    match &page.schema_load {
        Reply::NoSchema(problem) => Some(why(problem, cx)),
        Reply::Failed(problem) => {
            let failure = Failure::of(problem, page);
            let title = failure.title.text(cx);
            Some(match failure.about {
                About::Said(about) | About::NotAllowed(about) => {
                    format!("{title}. {}", about.text(cx)).into()
                }
                About::Technical(reason) => format!("{title}. {reason}").into(),
                About::Listed(..) | About::Package(_) => title,
            })
        }
        Reply::NotSent
        | Reply::Sending { .. }
        | Reply::Answered(_)
        | Reply::Stopped
        | Reply::StoppedBeforeSending => None,
    }
}

fn time_of(loaded: &LoadedSchema, cx: &App) -> String {
    Moment::new(loaded.at, cx).hour_and_minute().to_string()
}

pub(super) fn line(page: &Page, cx: &mut Context<RequestScreen>) -> AnyElement {
    let loaded = page.around.schema.as_ref();
    let path = page.item.path.clone();
    let failed = failure(page, cx);
    let is_failed = failed.is_some();
    let said = if page.schema_load.is_sending() {
        Msg::BodySchemaLoading.text(cx)
    } else {
        match (failed, loaded) {
            (Some(reason), None) => reason,
            (Some(reason), Some(loaded)) => {
                let time = time_of(loaded, cx);
                format!("{reason}. {}", Msg::BodySchemaKept { time }.text(cx)).into()
            }
            (None, Some(loaded)) => {
                let time = time_of(loaded, cx);
                Msg::BodySchemaLoaded { time }.text(cx)
            }
            (None, None) => Msg::BodySchemaAbout.text(cx),
        }
    };
    let (label, command) = if page.schema_load.is_sending() {
        (Msg::RequestStop, RequestCommand::StopSchema(path))
    } else if loaded.is_some() {
        (Msg::BodySchemaAgain, RequestCommand::LoadSchema(path))
    } else {
        (Msg::BodySchemaLoad, RequestCommand::LoadSchema(path))
    };
    let button =
        Button::new(BUTTON, label.text(cx)).on_click(cx.listener(move |screen, _, _, cx| {
            screen.send(command.clone(), cx);
        }));
    let tokens = tokens(cx);
    let ink = if is_failed && !page.schema_load.is_sending() {
        tokens.red
    } else {
        tokens.muted
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(12.))
        .px(px(16.))
        .pb(px(10.))
        .min_h(px(44.))
        .child(
            div()
                .id("graphql-schema-state")
                .test_support()
                .role(Role::Status)
                .named(said.clone())
                .flex_1()
                .min_w_0()
                .line_clamp(2)
                .text_size(px(12.5))
                .text_color(ink)
                .child(words(said)),
        )
        .child(div().flex_none().child(button))
        .into_any_element()
}
