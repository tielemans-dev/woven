use super::*;

pub(super) const GONE: &str = "The question is no longer waiting for an answer.";
const PRIVATE: &str =
    "Use the website directly for passwords, verification codes or payment information.";
pub(super) const PENDING: &str = "Reply in the question card first. Your draft will stay here.";

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Clarification {
    pub number: u64,
    pub question: SharedString,
    pub answers: Vec<SharedString>,
}

pub(super) fn protected(text: &str) -> bool {
    if crate::agents::library::knowledge::sensitive_note(text) {
        return true;
    }
    let words: String = text
        .chars()
        .filter(|&c| !crate::agents::request::invisible(c))
        .map(|c| {
            if c.is_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                ' '
            }
        })
        .collect();
    let tokens = words.split_whitespace().collect::<Vec<_>>();
    tokens
        .iter()
        .any(|word| matches!(*word, "otp" | "cvv" | "cvc" | "passcode"))
        || tokens.windows(2).any(|pair| {
            matches!(
                pair,
                [
                    "your" | "enter" | "paste" | "send" | "provide" | "type" | "share",
                    "password" | "passphrase" | "pin"
                ] | [
                    "security"
                        | "verification"
                        | "2fa"
                        | "mfa"
                        | "recovery"
                        | "login"
                        | "authentication"
                        | "authenticator"
                        | "sms",
                    "code"
                ]
            )
        })
        || tokens.windows(3).any(|trio| {
            matches!(
                trio,
                ["the", "password", "for"]
                    | ["your" | "credit" | "debit", "card", "number"]
                    | ["one", "time", "code" | "password"]
                    | ["sign", "in", "code"]
                    | ["your", "recovery" | "api" | "private", "key"]
            )
        })
}
pub(super) fn check(text: &str) -> Result<&str, &'static str> {
    let text = text.trim();
    if text.is_empty() || text.len() > 4096 || text.contains('\0') {
        return Err("Use a short reply up to 4 KB.");
    }
    let digits = text
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-' && !crate::agents::request::invisible(*c))
        .collect::<String>();
    if (matches!(digits.chars().count(),6..=8|13..=19) && digits.chars().all(char::is_numeric))
        || crate::agents::request::hide_said(text).1 > 0
        || crate::agents::library::knowledge::sensitive_note(text)
    {
        return Err(PRIVATE);
    }
    Ok(text)
}

impl Agents {
    pub(crate) fn clarification(&self, agent: &str, home: u64) -> Option<Clarification> {
        let task = self.task(agent)?;
        if task.session.is_some()
            || task.private
            || task.dismissed
            || task.deleted
            || !self.task_in_profile(agent, home)
            || !self.ask_shown(task)
        {
            return None;
        }
        let State::Asking { question, answers } = &task.state else {
            return None;
        };
        Some(Clarification {
            number: task.asking.as_ref()?.0,
            question: question.clone(),
            answers: answers.clone(),
        })
    }
    pub(crate) fn reply_to_question(
        &mut self,
        agent: &str,
        home: u64,
        number: u64,
        text: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        if self
            .clarification(agent, home)
            .is_none_or(|q| q.number != number)
        {
            return Err(GONE);
        }
        if let Some(text) = text {
            self.answer_ask(agent, text, Default::default(), Vec::new(), cx)?;
        } else {
            let task = self.task_mut(agent).ok_or(GONE)?;
            let (_, reply) = task.asking.take().ok_or(GONE)?;
            task.state = State::Working;
            task.writing = None;
            _=reply.send(ToolResult::error("The user skipped this question. Continue without that answer or stop if it is required."));
            self.note(agent, 0, "skipped question", "", "");
            self.wait_for_answer(agent, cx);
            cx.notify();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn private_details_stay_off_the_question_card() {
        for secret in [
            "Enter your password",
            "What is your ONE-TIME code?",
            "Tell me the verification code.",
            "Your API key?",
            "Enter passphrase",
            "OTP?",
            "Paste the SMS code",
            "Security code",
            "Enter your p\u{200b}assword",
            "CVC",
        ] {
            assert!(protected(secret));
        }
        assert!(!protected(
            "Which version of the password manager should I compare?"
        ));
        assert!(!protected(
            "Which of your pinned tabs has the hotpot recipe?"
        ));
        assert!(!protected("Should I paste code into a new document?"));
        for code in [
            "184 230",
            "272983",
            "１８４２３０",
            "１８４\u{200b}２３０",
            "4111-1111-1111-1111",
            "use 4111 1111 1111 1111 here",
            "password: lettuce29",
        ] {
            assert!(check(code).is_err());
        }
        assert_eq!(check("  Early Saturday  "), Ok("Early Saturday"));
    }
}
