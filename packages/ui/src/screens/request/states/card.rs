use gpui_kit::{Bounds, Context, Window};
use pirap_components::{
    CardContent, CardHolder, CardInUse, CardSlot, CardStanding, CardValue, VariableEvent,
    VariablePlace,
};
use pirap_domain::template::placeholders;
use pirap_domain::{Level, ValueSource, VarName};

use super::path;
use crate::screens::request::RequestScreen;

fn content(name: VarName) -> CardContent {
    let slot = |document: &str, title: &'static str, value: &'static str, standing| CardSlot {
        holder: CardHolder {
            document: path(document),
            title: title.into(),
        },
        value: Some(CardValue::Plain(value.into())),
        standing,
        is_in_a_draft: false,
        problem: None,
    };
    let environment = slot(
        "environments/dev.yaml",
        "dev",
        "http://localhost:3000",
        CardStanding::InUse,
    );
    CardContent {
        name,
        in_use: environment.value.clone().map(|value| CardInUse {
            value,
            level: Level::Environment,
            source: ValueSource::Document,
            holder: Some(environment.holder.clone()),
        }),
        is_secret_somewhere: false,
        collection: Ok(slot(
            "collections/orders/collection.yaml",
            "Orders",
            "http://localhost:8080",
            CardStanding::Overridden,
        )),
        environment,
    }
}

pub(super) fn open(window: &mut Window, cx: &mut Context<RequestScreen>) {
    cx.defer_in(window, |screen, window, cx| {
        let Some(editor) = &screen.editor else {
            return;
        };
        let address = editor.address.clone();
        let Some(variable) = placeholders(&address.read(cx).text(cx)).into_iter().next() else {
            return;
        };
        let content = content(variable.name.clone());
        let place = VariablePlace {
            name: variable.name,
            range: variable.range,
            bounds: Bounds::default(),
        };
        address.update(cx, |_, cx| cx.emit(VariableEvent::Entered(place)));
        cx.defer_in(window, |screen, window, cx| {
            screen.show_the_card(content, window, cx);
        });
    });
}
