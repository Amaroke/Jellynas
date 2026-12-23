pub const POSTED: &str = "posted-";
pub const APPROVED: &str = "approved-";
pub const DECLINED: &str = "declined-";
const APPROVE: &str = "trash-approve:";
const DECLINE: &str = "trash-decline:";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Answer {
    Approve,
    Decline,
}

impl Answer {
    pub fn button(self, target: &str) -> String {
        let action = match self {
            Answer::Approve => APPROVE,
            Answer::Decline => DECLINE,
        };
        format!("{action}{target}")
    }

    pub fn of(button: &str) -> Option<(Answer, &str)> {
        let (answer, target) = match button.strip_prefix(APPROVE) {
            Some(target) => (Answer::Approve, target),
            None => (Answer::Decline, button.strip_prefix(DECLINE)?),
        };
        is_item_id(target).then_some((answer, target))
    }

    pub fn mark(self) -> &'static str {
        match self {
            Answer::Approve => APPROVED,
            Answer::Decline => DECLINED,
        }
    }

    pub fn opposite(self) -> Answer {
        match self {
            Answer::Approve => Answer::Decline,
            Answer::Decline => Answer::Approve,
        }
    }
}

pub fn is_item_id(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub fn preferences(user: &str) -> String {
    format!("/DisplayPreferences/jellynas-trash?userId={user}&client=jellynas")
}

#[cfg(test)]
mod tests {
    use super::*;

    const MOVIE: &str = "0123456789abcdef0123456789abcdef";

    #[test]
    fn a_button_tells_its_answer_and_its_title() {
        for answer in [Answer::Approve, Answer::Decline] {
            let button = answer.button(MOVIE);
            assert_eq!(Some((answer, MOVIE)), Answer::of(&button));
            assert!(button.len() <= 100);
        }
    }

    #[test]
    fn a_button_of_something_else_answers_nothing() {
        for button in ["refuse", "mask", "trash-approve:", "trash-approve:../Users"] {
            assert_eq!(None, Answer::of(button));
        }
    }
}
