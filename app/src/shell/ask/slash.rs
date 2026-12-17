use super::*;
use gpui::{Window, rgba};
use woven_ui::button::{Weight, button};
use woven_ui::tokens::Theme;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Shortcut {
    New,
    Clear,
    Compact,
    Feedback,
}

const SHORTCUTS: [Shortcut; 4] = [
    Shortcut::New,
    Shortcut::Clear,
    Shortcut::Compact,
    Shortcut::Feedback,
];

impl Shortcut {
    fn name(self) -> &'static str {
        match self {
            Self::New => "/new",
            Self::Clear => "/clear",
            Self::Compact => "/compact",
            Self::Feedback => "/feedback",
        }
    }

    fn detail(self) -> &'static str {
        match self {
            Self::New => "Start a new task",
            Self::Clear => "Review clearing the current context",
            Self::Compact => "Summarize earlier turns with an optional focus",
            Self::Feedback => "Review a problem report",
        }
    }

    pub(super) fn read(text: &str) -> Option<(Self, &str)> {
        let prompt = text.trim();
        let name = prompt.split_whitespace().next()?;
        let command = SHORTCUTS.into_iter().find(|action| action.name() == name)?;
        Some((command, prompt[name.len()..].trim()))
    }
}

impl Composer {
    pub(super) fn shortcuts(&self, kind: Material, cx: &App) -> Vec<Shortcut> {
        if kind != Material::Skill || self.mention != Some(0) || self.private() {
            return vec![];
        }
        let input = self.input.read(cx);
        let text = input.text();
        if input.selection().end != text.len() || !text.starts_with('/') {
            return vec![];
        }
        SHORTCUTS
            .into_iter()
            .filter(|action| action.name().starts_with(text))
            .collect()
    }

    pub(super) fn shortcut_row(
        &self,
        command: Shortcut,
        index: usize,
        t: &'static Theme,
        cx: &Context<Self>,
    ) -> AnyElement {
        let label = format!("{}   {}", command.name(), command.detail());
        let weight = if self.highlighted == index {
            Weight::Quiet
        } else {
            Weight::Plain
        };
        button(("ask-command", index), t, label, weight)
            .on_press(cx.listener(move |me, _, window, cx| me.choose_shortcut(command, window, cx)))
            .into_any_element()
    }

    pub(super) fn choose_shortcut(
        &mut self,
        command: Shortcut,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.menu != Some(Menu::Library(Material::Skill))
            || self.input.read(cx).composing()
            || self.sending
            || !self.shortcuts(Material::Skill, cx).contains(&command)
        {
            return;
        }
        let name = command.name();
        self.mention = None;
        self.menu = None;
        self.focus = true;
        self.input.update(cx, |input, cx| {
            input.set_text(name.into(), name.len(), window, cx)
        });
        self.previous = name.to_owned();
        self.invalidate();
        self.run_shortcut(cx);
    }

    pub(super) fn run_shortcut(&mut self, cx: &mut Context<Self>) -> bool {
        let input = self.input.read(cx);
        let Some((command, focus)) = Shortcut::read(input.text()) else {
            return false;
        };
        if self.sending || input.composing() || self.draft_owner(cx).is_err() || self.private() {
            return true;
        }
        self.menu = None;
        self.mention = None;
        self.focus = true;
        self.notice = None;
        if command != Shortcut::Compact && !focus.is_empty() {
            self.notice =
                Some(format!("Use {} on its own. Nothing was sent.", command.name()).into());
        } else {
            match command {
                Shortcut::New | Shortcut::Clear => {
                    self.menu = Some(Menu::Discard);
                }
                Shortcut::Feedback => {
                    self.clear = Some(input.text().to_owned());
                    let owner = self.owner.clone();
                    let profile = self.scope.profile;
                    self.close(cx);
                    cx.defer(move |cx| {
                        _ = owner.update(cx, |shell, cx| {
                            if shell.ask_profile() == Some(profile) {
                                shell.run(crate::shell::Command::ReportProblem, "conversation", cx);
                            }
                        })
                    });
                }
                Shortcut::Compact => match self.compact_plan(cx) {
                    Ok(_) => self.menu = Some(Menu::Compact),
                    Err(why) => self.notice = Some(why.into()),
                },
            }
        }
        cx.notify();
        true
    }

    pub(super) fn reset_question(&self, cx: &App) -> &'static str {
        match Shortcut::read(self.input.read(cx).text()) {
            Some((Shortcut::Clear, "")) => {
                "Clear this draft and start with no conversation context? Saved tasks will stay in History."
            }
            Some((Shortcut::New, "")) => {
                "Start a new task? Any unsent attachments here will be discarded. Saved tasks stay in History."
            }
            _ => "Discard this draft and start fresh?",
        }
    }

    fn compact_plan(&self, cx: &App) -> Result<agents::task::Compact, &'static str> {
        let Some(agent) = self.agent.as_deref() else {
            return Err("Open a saved task with earlier messages to summarize.");
        };
        if self.compacting.is_some() || self.sending {
            return Err("Already summarizing this task.");
        }
        let space = self.validate(cx)?;
        let Some((Shortcut::Compact, focus)) = Shortcut::read(self.input.read(cx).text()) else {
            return Err("The command changed. Review it again.");
        };
        if focus.len() > 512 || focus.chars().any(char::is_control) {
            return Err("Use a short, single line to describe the focus.");
        }
        agents::check_shared_text(focus)?;
        let agents = agents::global(cx).ok_or("Reopen the task and try again.")?;
        agents.read(cx).compact_target(agent, space, cx)
    }

    pub(super) fn compact_review(&self, t: &'static Theme, cx: &Context<Self>) -> AnyElement {
        let row = div()
            .flex()
            .flex_col()
            .gap(px(7.))
            .text_size(px(crate::tokens::desktop::LABEL))
            .text_color(rgba(t.ink));
        let plan = match self.compact_plan(cx) {
            Ok(plan) => plan,
            Err(why) => return row.child(why).into_any_element(),
        };
        let prompt = self.input.read(cx).text().to_owned();
        let focus = Shortcut::read(&prompt)
            .map(|(_, focus)| focus)
            .unwrap_or_default();
        row.child(format!("Summarize earlier messages with {}?", plan.model))
            .child("The model will receive earlier conversation text and your focus. This can count toward usage. It won’t open files or pages. The latest exchange and saved messages stay in place.")
            .child(if focus.is_empty(){"Focus on the task and open questions.".to_owned()}else{format!("Focus on {focus}")})
            .child(div().flex().justify_end()
                .child(button("ask-compact-cancel",t,"Cancel",Weight::Plain).on_press(cx.listener(|me,_,_,cx|me.toggle(Menu::Compact,cx))))
                .child(button("ask-compact",t,"Summarize",Weight::Quiet).on_press(cx.listener(move |me,_,_,cx|{
                    me.start_summary(&plan,&prompt,cx);
                }))))
            .into_any_element()
    }

    fn start_summary(
        &mut self,
        plan: &agents::task::Compact,
        prompt: &str,
        cx: &mut Context<Self>,
    ) {
        let input = self.input.read(cx);
        if self.menu != Some(Menu::Compact)
            || input.composing()
            || input.text() != prompt
            || self.compact_plan(cx).as_ref() != Ok(plan)
        {
            return;
        }
        let Some((Shortcut::Compact, focus)) = Shortcut::read(prompt) else {
            return;
        };
        let Some(agents) = agents::global(cx) else {
            return;
        };
        self.menu = None;
        self.focus = true;
        match agents.read(cx).compact_task(plan, focus, cx) {
            Err(why) => self.notice = Some(why.into()),
            Ok(result) => {
                self.notice = Some("Summarizing earlier turns…".into());
                let prompt = prompt.to_owned();
                self.compacting = Some(cx.spawn(async move |editor, cx| {
                    let answer = result.await.unwrap_or(Err(
                        "Summarization stopped. The previous context is unchanged.",
                    ));
                    _ = editor.update(cx, |me, cx| {
                        me.compacting = None;
                        if me.input.read(cx).text() == prompt && !me.input.read(cx).composing() {
                            if answer.is_ok() {
                                me.clear = Some(prompt);
                            }
                            me.notice = Some(
                                answer
                                    .err()
                                    .unwrap_or("Earlier turns summarized for this task.")
                                    .into(),
                            );
                        }
                        cx.notify();
                    });
                }));
            }
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_task_commands_need_the_whole_name_in_the_first_position() {
        for action in SHORTCUTS {
            assert_eq!(Shortcut::read(action.name()), Some((action, "")));
        }
        assert_eq!(
            Shortcut::read(" /compact  日本語 and dates  "),
            Some((Shortcut::Compact, "日本語 and dates"))
        );
        for text in [
            "",
            "/",
            "/newer",
            "/clear/path",
            "Try /new",
            "https://example.test/feedback",
            "$compact",
        ] {
            assert_eq!(Shortcut::read(text), None);
        }
    }
}
