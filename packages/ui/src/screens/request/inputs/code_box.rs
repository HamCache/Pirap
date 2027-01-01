use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, SharedString, Subscription, Window};
use pirap_application::completion::{
    About, Choice, Choices, graphql_choices, name_choices, pm_choices,
};
use pirap_application::ports::{ApiEntry, ScriptMoment};
use pirap_components::{
    CodeEditor, CodeEvent, CodeLanguage, CodeText, KnownNames, Suggestion, Suggestions,
};
use pirap_domain::VarName;
use pirap_domain::graphql::Schema;
use pirap_domain::request::Request;
use pirap_text::Msg;

use crate::screens::request::RequestScreen;
use crate::screens::request::card::follow_with_the_card;
use crate::screens::request::model::{Page, RequestChange};

type Read = dyn Fn(&Request) -> &str;

#[derive(Debug, Clone, Copy)]
pub(in crate::screens::request) enum Completes {
    Script(ScriptMoment),
    Text,
    GraphQl,
}

#[derive(Default)]
struct AroundTheText {
    names: BTreeSet<VarName>,
    schema: Option<Arc<Schema>>,
}

impl AroundTheText {
    fn of(page: &Page) -> Self {
        Self {
            names: page.around.names.clone(),
            schema: page
                .around
                .schema
                .as_ref()
                .map(|loaded| loaded.schema.clone()),
        }
    }

    fn choices(&self, completes: Completes, source: &str, at: usize) -> Choices {
        name_choices(source, at, &self.names).unwrap_or_else(|| match completes {
            Completes::Script(moment) => pm_choices(source, at, moment),
            Completes::GraphQl => self
                .schema
                .as_deref()
                .map(|schema| graphql_choices(source, at, schema))
                .unwrap_or_default(),
            Completes::Text => Choices::default(),
        })
    }
}

fn words_of_a_command(entry: &ApiEntry, cx: &App) -> String {
    let words = Msg::pm(entry.words).map(|words| words.text(cx).to_string());
    let only = entry.only_in.map(|moment| match moment {
        ScriptMoment::BeforeRequest => Msg::ScriptOnlyBefore,
        ScriptMoment::AfterAnswer => Msg::ScriptOnlyAfter,
    });
    let only = only.map(|only| only.text(cx).to_string());
    let parts: Vec<String> = words.into_iter().chain(only).collect();
    parts.join(" · ")
}

fn suggestion(choice: Choice, cx: &App) -> Suggestion {
    let about = match choice.about {
        About::Nothing => String::new(),
        About::PmCommand(entry) => words_of_a_command(entry, cx),
        About::Written(written) => written,
    };
    Suggestion {
        label: choice.label.into(),
        kind: choice.kind.into(),
        about: about.into(),
        insert: choice.insert.into(),
    }
}

pub(in crate::screens::request) struct CodeBox {
    id: SharedString,
    code: Entity<CodeText>,
    read: Rc<Read>,
    around: Rc<RefCell<AroundTheText>>,
    _typing: Subscription,
}

impl CodeBox {
    pub fn new(
        id: impl Into<SharedString>,
        code: Entity<CodeText>,
        read: impl Fn(&Request) -> &str + 'static,
        write: impl Fn(String, &Request) -> RequestChange + 'static,
        cx: &mut Context<RequestScreen>,
    ) -> Self {
        let read: Rc<Read> = Rc::new(read);
        let reads = read.clone();
        let typing = cx.subscribe(&code, move |screen, code, event, cx| match event {
            CodeEvent::Changed => {
                let typed = code.read(cx).text(cx);
                let request = screen.model.page.as_ref().map(|page| &page.request);
                let change = request
                    .filter(|request| reads(request) != typed.as_ref())
                    .map(|request| write(typed.to_string(), request));
                if let Some(change) = change {
                    screen.change(change, cx);
                }
            }
            CodeEvent::CommandEnterPressed => screen.send_now(cx),
            CodeEvent::Focused | CodeEvent::Blurred => {}
        });
        Self {
            id: id.into(),
            code,
            read,
            around: Rc::default(),
            _typing: typing,
        }
    }

    pub fn followed_with_the_card(
        self,
        window: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) -> Self {
        follow_with_the_card(&self.code, window, cx);
        self
    }

    pub fn of_variables(
        id: impl Into<SharedString>,
        language: CodeLanguage,
        read: impl Fn(&Request) -> &str + 'static,
        write: impl Fn(String, &Request) -> RequestChange + 'static,
        page: &Page,
        window: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) -> Self {
        let text = read(&page.request).to_owned();
        let code = cx.new(|cx| CodeText::new(language, text, window, cx));
        Self::new(id, code, read, write, cx)
    }

    pub fn completing(
        self,
        completes: Completes,
        page: &Page,
        cx: &mut Context<RequestScreen>,
    ) -> Self {
        *self.around.borrow_mut() = AroundTheText::of(page);
        let around = self.around.clone();
        self.code.update(cx, |code, cx| {
            code.suggest(
                move |source, at, cx| {
                    let Choices { replaces, items } =
                        around.borrow().choices(completes, source, at);
                    let items = items.into_iter().map(|one| suggestion(one, cx));
                    Suggestions {
                        replaces,
                        items: items.collect(),
                    }
                },
                cx,
            );
        });
        self
    }

    pub fn of_a_script(
        id: impl Into<SharedString>,
        read: impl Fn(&Request) -> &str + 'static,
        write: impl Fn(String, &Request) -> RequestChange + 'static,
        page: &Page,
        window: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) -> Self {
        let text = read(&page.request).to_owned();
        let code =
            cx.new(|cx| CodeText::without_variables(CodeLanguage::JavaScript, text, window, cx));
        Self::new(id, code, read, write, cx)
    }

    pub fn follow(&mut self, page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) {
        *self.around.borrow_mut() = AroundTheText::of(page);
        let says = (self.read)(&page.request);
        if self.code.read(cx).text(cx).as_ref() != says {
            let says = says.to_owned();
            self.code
                .update(cx, |code, cx| code.set_text(says, window, cx));
        }
    }

    pub fn code(&self) -> &Entity<CodeText> {
        &self.code
    }

    pub fn editor(&self, label: impl Into<SharedString>, names: &KnownNames) -> CodeEditor {
        CodeEditor::new(self.id.clone(), label, &self.code).names(names)
    }
}
