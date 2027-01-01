use pirap_domain::Timestamp;

const A_DOUBLE_CLICK: i64 = 500;
const TO_READ: i64 = 300;

#[derive(Default)]
pub(super) struct HostQuestions {
    shown: Option<u64>,
    held_since: Option<Timestamp>,
    answered: Option<Timestamp>,
}

fn is_within(millis: i64, since: Option<Timestamp>, now: Timestamp) -> bool {
    since.is_some_and(|since| (0..millis).contains(&(now.as_millis() - since.as_millis())))
}

impl HostQuestions {
    pub fn show(&mut self, question: Option<u64>, now: Timestamp) {
        if self.shown == question {
            return;
        }
        self.shown = question;
        self.held_since = is_within(A_DOUBLE_CLICK, self.answered, now).then_some(now);
    }

    pub fn can_be_approved(&self, now: Timestamp) -> bool {
        !is_within(TO_READ, self.held_since, now)
    }

    pub fn answered(&mut self, now: Timestamp) {
        self.answered = Some(now);
    }
}
