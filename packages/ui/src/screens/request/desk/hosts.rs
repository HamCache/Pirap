use pirap_domain::Timestamp;

const A_DOUBLE_CLICK: i64 = 500;
const TO_READ: i64 = 300;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Shown {
    #[default]
    Nothing,
    AnotherQuestion,
    TheSend(u64),
    ThePage(u64),
}

#[derive(Default)]
pub(super) struct HostQuestions {
    shown: Shown,
    held_since: Option<Timestamp>,
    answered: Option<Timestamp>,
}

fn is_within(millis: i64, since: Option<Timestamp>, now: Timestamp) -> bool {
    since.is_some_and(|since| (0..millis).contains(&(now.as_millis() - since.as_millis())))
}

impl HostQuestions {
    pub fn show(&mut self, now_shown: Shown, now: Timestamp) {
        if self.shown == now_shown {
            return;
        }
        let takes_a_place = self.shown != Shown::Nothing;
        self.shown = now_shown;
        let is_held = takes_a_place || is_within(A_DOUBLE_CLICK, self.answered, now);
        self.held_since = is_held.then_some(now);
    }

    pub fn is_about_a_page(&self) -> bool {
        matches!(self.shown, Shown::ThePage(_))
    }

    pub fn can_be_approved(&self, now: Timestamp) -> bool {
        !is_within(TO_READ, self.held_since, now)
    }

    pub fn answered(&mut self, now: Timestamp) {
        self.answered = Some(now);
    }
}
