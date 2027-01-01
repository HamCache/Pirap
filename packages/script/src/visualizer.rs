use std::rc::Rc;

use pirap_application::ports::{
    MOST_BYTES_OF_A_PAGE, TemplateFault, Visual, VisualPage, VisualProblem,
};
use pirap_domain::ContentHash;
use rquickjs::{Ctx, Function, Object, Result};

use crate::engine::State;
use crate::place::Place;

const TAGS_WITHOUT_AN_END: [&str; 14] = [
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source",
    "track", "wbr",
];

pub(crate) struct Drawn {
    visual: Visual,
    template: String,
    line_of_the_call: Option<u32>,
}

impl Drawn {
    pub(crate) fn found_in(self, script: &str) -> Visual {
        let Visual::Problem(problem) = self.visual else {
            return self.visual;
        };
        let in_the_template = match &problem.fault {
            TemplateFault::Unclosed { template_line, .. } => Some(*template_line),
            TemplateFault::Wrong { template_line, .. } => *template_line,
            TemplateFault::TooLarge { .. } => None,
        };
        let line = in_the_template
            .and_then(|line| line_in_the_script(script, &self.template, line))
            .or(self.line_of_the_call);
        Visual::Problem(VisualProblem { line, ..problem })
    }
}

fn line_in_the_script(script: &str, template: &str, line: u32) -> Option<u32> {
    let mut places = script.match_indices(template);
    if let (Some((at, _)), None) = (places.next(), places.next()) {
        return Some(line_at(script, at) + line - 1);
    }
    let index = usize::try_from(line).ok()?.checked_sub(1)?;
    let wanted = template.lines().nth(index)?.trim();
    let mut same = (1_u32..)
        .zip(script.lines())
        .filter(|(_, written)| !wanted.is_empty() && written.contains(wanted));
    match (same.next(), same.next()) {
        (Some((found, _)), None) => Some(found),
        _ => None,
    }
}

fn line_at(text: &str, at: usize) -> u32 {
    let before = text[..at].matches('\n').count();
    u32::try_from(before).map_or(u32::MAX, |lines| lines.saturating_add(1))
}

pub(crate) fn give<'js>(ctx: &Ctx<'js>, native: &Object<'js>, state: &Rc<State>) -> Result<()> {
    let with = Rc::clone(state);
    let hide = move |template: String, data: String, stack: String| {
        if template.len().saturating_add(data.len()) > MOST_BYTES_OF_A_PAGE {
            with.is_too_large(template, &stack);
            return None;
        }
        let hide = |text| with.secrets.hide(text);
        Some(vec![hide(template), VisualPage::hidden_data(data, hide)])
    };
    native.set("hideForAPage", Function::new(ctx.clone(), hide)?)?;

    let with = Rc::clone(state);
    let draw = move |template: String, html: String, data: String, stack: String| {
        if html.len().saturating_add(data.len()) > MOST_BYTES_OF_A_PAGE {
            with.is_too_large(template, &stack);
            return;
        }
        let hidden = with.secrets.hide(template.clone());
        let page = Visual::Page(VisualPage {
            html,
            data,
            template: ContentHash::of(hidden.as_bytes()),
        });
        with.keep_drawn(page, template, &stack);
    };
    native.set("draw", Function::new(ctx.clone(), draw)?)?;

    let with = Rc::clone(state);
    let cannot_draw = move |template: String, message: String, stack: String| {
        let fault = unclosed(&template).unwrap_or_else(|| wrong(&message));
        with.keep_problem(fault, template, &stack);
    };
    native.set("cannotDraw", Function::new(ctx.clone(), cannot_draw)?)?;

    let with = Rc::clone(state);
    let clear = move || with.keep_drawn(Visual::Cleared, String::new(), "");
    native.set("clearPage", Function::new(ctx.clone(), clear)?)
}

impl State {
    fn is_too_large(&self, template: String, stack: &str) {
        let most_bytes = MOST_BYTES_OF_A_PAGE;
        self.keep_problem(TemplateFault::TooLarge { most_bytes }, template, stack);
    }

    fn keep_problem(&self, fault: TemplateFault, template: String, stack: &str) {
        let problem = VisualProblem { fault, line: None };
        self.keep_drawn(Visual::Problem(problem), template, stack);
    }

    fn keep_drawn(&self, visual: Visual, template: String, stack: &str) {
        let drawn = Drawn {
            visual: visual.with_hidden(|text| self.secrets.hide(text)),
            template,
            line_of_the_call: Place::in_stack(stack).map(|place| place.line),
        };
        self.record(|record| record.drawn = Some(drawn));
    }
}

fn wrong(message: &str) -> TemplateFault {
    let in_the_first_line = message.lines().next().unwrap_or_default();
    let after_the_word = in_the_first_line
        .strip_prefix("Parse error on line ")
        .and_then(|rest| rest.split(':').next());
    let at_the_end = in_the_first_line
        .rsplit_once(" - ")
        .and_then(|(_, place)| place.split_once(':'))
        .filter(|(_, column)| column.parse::<u32>().is_ok())
        .map(|(line, _)| line);
    TemplateFault::Wrong {
        message: message.to_owned(),
        template_line: after_the_word
            .or(at_the_end)
            .and_then(|line| line.parse().ok()),
    }
}

struct Opened<'a> {
    name: &'a str,
    tag: &'a str,
    start: usize,
    end: usize,
}

fn unclosed(template: &str) -> Option<TemplateFault> {
    let mut open: Vec<Opened<'_>> = Vec::new();
    let mut from = 0;
    let mut stops_at = template.len();
    while let Some(start) = template[from..].find("{{").map(|at| from + at) {
        let rest = &template[start..];
        let closing = if rest.starts_with("{{!--") {
            "--}}"
        } else {
            "}}"
        };
        let end = start + rest.find(closing)? + closing.len();
        let tag = &template[start..end];
        from = end;
        let inside = tag.trim_start_matches('{').trim_start_matches('~');
        let word = |text: &'static str| {
            let rest = inside
                .strip_prefix(text)?
                .trim_start_matches(['>', '*', ' ']);
            let name = rest.split(|letter: char| letter.is_whitespace() || "}~".contains(letter));
            name.into_iter().next().filter(|name| !name.is_empty())
        };
        if let Some(name) = word("#").or_else(|| word("^")) {
            open.push(Opened {
                name,
                tag,
                start,
                end,
            });
        } else if let Some(name) = word("/") {
            if open.last()?.name != name {
                stops_at = start;
                break;
            }
            open.pop();
        }
    }
    let last = open.pop()?;
    let after = end_of_the_element(template, last.end, stops_at);
    Some(TemplateFault::Unclosed {
        opened: last.tag.to_owned(),
        missing: format!("{{{{/{}}}}}", last.name),
        template_line: line_at(template, last.start),
        after_line: line_at(template, after),
    })
}

fn end_of_the_element(template: &str, from: usize, to: usize) -> usize {
    let mut depth = 0_u32;
    let mut at = from;
    let ends = template[from..to].match_indices('>');
    let mut ends = ends.map(|(found, _)| from + found + 1).peekable();
    while let Some(start) = template[at..to].find('<').map(|found| at + found) {
        let rest = &template[start + 1..to];
        let is_an_end = rest.starts_with('/');
        let name = rest.trim_start_matches('/');
        let length = name.find(|letter: char| !letter.is_ascii_alphanumeric());
        let name = name[..length.unwrap_or(name.len())].to_ascii_lowercase();
        while ends.next_if(|end| *end <= start).is_some() {}
        let end = ends.peek().copied().unwrap_or(to);
        let is_whole = template[start..end].ends_with("/>");
        at = start + 1;
        if name.is_empty() || is_whole || TAGS_WITHOUT_AN_END.contains(&name.as_str()) {
            continue;
        }
        if !is_an_end {
            depth += 1;
        } else if depth == 0 {
            return last_written(template, from, start);
        } else {
            depth -= 1;
        }
    }
    last_written(template, from, to)
}

fn last_written(template: &str, from: usize, to: usize) -> usize {
    from + template[from..to].trim_end().len()
}
