use gpui::{App, Context};

use super::Shell;
use crate::build_info::NEW_ISSUE;
use crate::dialog::{Field, Question, Return, Tone};
use crate::report_problem::{Diagnostics, issue_url};

impl Shell {
    pub(super) fn report_problem(&mut self, cx: &mut Context<Self>) {
        let details = Diagnostics::here(cx).text();
        let question = Question {
            choice: None,
            icon: None,
            message: "Report a Problem".into(),
            detail:
                "Continue opens a new issue in a tab with this filled in. Nothing is sent from \
                     here, and you can edit the details first."
                    .into(),
            list: Vec::new(),
            action: "Continue".into(),
            cancel: "Cancel".into(),
            tone: Tone::Accent,
            also: None,
            fields: vec![
                Field {
                    placeholder: "What happened?".into(),
                    text: "".into(),
                    secure: false,
                    rows: Some(6),
                },
                Field {
                    placeholder: "".into(),
                    text: details.into(),
                    secure: false,
                    rows: Some(8),
                },
            ],
            check: None,
            on_return: Return::Nothing,
        };
        let shell = cx.weak_entity();
        let continued = Box::new(move |texts: Vec<String>, cx: &mut App| {
            let [description, details] = &texts[..] else {
                return;
            };
            let url = issue_url(NEW_ISSUE, description, details);
            shell
                .update(cx, |shell, cx| shell.browser.open_page(&url, cx))
                .ok();
        });
        self.browser.tell(question, continued, cx);
    }
}

#[cfg(test)]
mod tests;
