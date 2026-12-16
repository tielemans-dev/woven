use gpui::{App, Context};

use super::Shell;
use crate::build_info::NEW_ISSUE;
use crate::dialog::{Field, Question, Return, Tone};
use crate::report_problem::{Diagnostics, issue_url};

fn reviewed(text: &str, built_in: &str) -> String {
    if built_in == text {
        return text.to_owned();
    }
    if crate::agents::check_shared_text(text).is_err() {
        return "[sensitive text hidden]".to_owned();
    }
    text.lines()
        .map(|line| {
            if built_in.lines().any(|known| known == line) {
                line.to_owned()
            } else {
                crate::agents::snapshots::redact(line).trim_end().to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

impl Shell {
    pub(super) fn report_problem(&mut self, cx: &mut Context<Self>) {
        let details = Diagnostics::here(cx).text();
        let question = Question {
            choice: None,
            icon: None,
            message: "Report a Problem".into(),
            detail:
                "Remove personal details first. Continue opens a GitHub issue draft with this text and the diagnostics below. The browser hides recognized addresses and sensitive values. You decide whether to post."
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
                    text: details.clone().into(),
                    secure: false,
                    rows: Some(8),
                },
            ],
            check: None,
            on_return: Return::Nothing,
        };
        let shell = cx.weak_entity();
        let continued = Box::new(move |texts: Vec<String>, cx: &mut App| {
            let [description, edited] = &texts[..] else {
                return;
            };
            let url = issue_url(
                NEW_ISSUE,
                &reviewed(description, ""),
                &reviewed(edited, &details),
            );
            shell
                .update(cx, |shell, cx| shell.browser.open_page(&url, cx))
                .ok();
        });
        self.browser.tell(question, continued, cx);
    }
}

#[cfg(test)]
mod tests;
