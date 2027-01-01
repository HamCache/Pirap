use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, Window, div, px};
use pirap_components::{CodeLanguage, CodeProblem, CodeText, KnownNames};
use pirap_domain::request::{Body, GraphQl, RawLanguage, Request};
use pirap_text::Msg;

use crate::screens::request::RequestScreen;
use crate::screens::request::card::follow_with_the_card;
use crate::screens::request::inputs::{CodeBox, Completes, TextBox, head};
use crate::screens::request::model::{Page, RequestChange};

pub(super) fn colored(language: RawLanguage) -> CodeLanguage {
    match language {
        RawLanguage::Json => CodeLanguage::Json,
        RawLanguage::Text => CodeLanguage::Plain,
        RawLanguage::Javascript => CodeLanguage::JavaScript,
        RawLanguage::Html => CodeLanguage::Html,
        RawLanguage::Xml => CodeLanguage::Xml,
    }
}

fn raw_text(request: &Request) -> &str {
    match &request.body {
        Body::Raw { text, .. } => text,
        _ => "",
    }
}

fn raw_change(typed: String, request: &Request) -> RequestChange {
    let mut body = request.body.clone();
    if let Body::Raw { text, .. } = &mut body {
        *text = typed;
    }
    RequestChange::Body(body)
}

fn graphql(request: &Request) -> Option<&GraphQl> {
    match &request.body {
        Body::GraphQl(graphql) => Some(graphql),
        _ => None,
    }
}

fn graphql_change(request: &Request, edit: impl FnOnce(&mut GraphQl)) -> RequestChange {
    let mut body = request.body.clone();
    if let Body::GraphQl(graphql) = &mut body {
        edit(graphql);
    }
    RequestChange::Body(body)
}

pub(super) struct Raw {
    code: Entity<CodeText>,
    typing: CodeBox,
}

impl Raw {
    #[cfg(feature = "perf")]
    pub fn code(&self) -> &Entity<CodeText> {
        &self.code
    }

    pub fn new(page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) -> Self {
        let language = match &page.request.body {
            Body::Raw { language, .. } => colored(*language),
            _ => CodeLanguage::Json,
        };
        let text = raw_text(&page.request).to_owned();
        let code = cx.new(|cx| CodeText::new(language, text, window, cx));
        follow_with_the_card(&code, window, cx);
        let typing = CodeBox::new("body-raw", code.clone(), raw_text, raw_change, cx).completing(
            Completes::Text,
            page,
            cx,
        );
        Self { code, typing }
    }

    pub fn follow(&mut self, page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) {
        if let Body::Raw { language, .. } = &page.request.body {
            let language = colored(*language);
            self.code
                .update(cx, |code, cx| code.set_language(language, cx));
            self.typing.follow(page, window, cx);
        }
    }

    pub fn format(&self, window: &mut Window, cx: &mut Context<RequestScreen>) {
        self.code.update(cx, |code, cx| {
            if let Err(broken) = code.format(window, cx) {
                let line = broken.line;
                let said = Msg::BodyBroken.text(cx);
                code.set_problems(vec![CodeProblem::at_line(line, said)], cx);
                code.mark_line(Some(line), cx);
                code.jump_to(line, window, cx);
            }
        });
        cx.notify();
    }

    pub fn view(&self, names: &KnownNames, cx: &App) -> AnyElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .min_h_0()
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .child(self.typing.editor(Msg::BodyTab.text(cx), names)),
            )
            .into_any_element()
    }
}

pub(super) struct GraphQlView {
    query: CodeBox,
    variables: CodeBox,
    operation: TextBox,
}

impl GraphQlView {
    pub fn new(page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) -> Self {
        Self {
            query: CodeBox::of_variables(
                "body-query",
                CodeLanguage::GraphQl,
                |request| graphql(request).map_or("", |graphql| &graphql.query),
                |typed, request| graphql_change(request, |graphql| graphql.query = typed),
                page,
                window,
                cx,
            )
            .completing(Completes::GraphQl, page, cx)
            .followed_with_the_card(window, cx),
            variables: CodeBox::of_variables(
                "body-variables",
                CodeLanguage::Json,
                |request| graphql(request).map_or("", |graphql| &graphql.variables),
                |typed, request| graphql_change(request, |graphql| graphql.variables = typed),
                page,
                window,
                cx,
            )
            .completing(Completes::GraphQl, page, cx)
            .followed_with_the_card(window, cx),
            operation: TextBox::new(
                "body-operation",
                |request| {
                    let graphql = graphql(request);
                    graphql.map_or_else(String::new, |graphql| graphql.operation.clone())
                },
                |typed, request| {
                    Some(graphql_change(request, |graphql| {
                        typed.clone_into(&mut graphql.operation);
                    }))
                },
                page,
                window,
                cx,
            ),
        }
    }

    pub fn follow(&mut self, page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) {
        if graphql(&page.request).is_some() {
            self.query.follow(page, window, cx);
            self.variables.follow(page, window, cx);
            self.operation.follow(page, window, cx);
        }
    }

    pub fn view(&self, names: &KnownNames, schema: AnyElement, cx: &App) -> AnyElement {
        let editor = |box_: &CodeBox, label: Msg| {
            div()
                .flex_1()
                .min_h_0()
                .child(box_.editor(label.text(cx), names))
        };
        let operation = self
            .operation
            .field(Msg::BodyOperation.text(cx), names)
            .hint(Msg::BodyOperationAbout.text(cx));
        div()
            .size_full()
            .flex()
            .flex_col()
            .min_h_0()
            .child(head(Msg::BodyQuery.text(cx), []))
            .child(editor(&self.query, Msg::BodyQuery))
            .child(head(Msg::BodyVariables.text(cx), []))
            .child(editor(&self.variables, Msg::BodyVariables))
            .child(head(Msg::BodyOperation.text(cx), []))
            .child(div().flex_none().px(px(16.)).pb(px(12.)).child(operation))
            .child(schema)
            .into_any_element()
    }
}
