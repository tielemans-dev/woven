use super::*;
use crate::woven2_settings::panels::{line, note, title};
use woven_ui::{
    button::{Weight, button},
    tokens::Theme,
};

#[derive(Clone)]
struct Choice {
    model: Model,
    task: Option<String>,
    previous: Option<ServiceTier>,
    space: u64,
}

impl Composer {
    pub(super) fn speed_menu(&self, t: &'static Theme, cx: &Context<Self>) -> AnyElement {
        let (Some(model), Some(space)) = (&self.model, self.space(cx)) else {
            return note(t, "Choose a connected model first.").into_any_element();
        };
        let choice = Choice {
            model: model.clone(),
            task: self.agent.clone(),
            previous: self.speed.clone(),
            space,
        };
        let reset = choice.clone();
        let mut body = div().w_full().flex().flex_none().flex_col().gap(px(7.))
            .child(line().justify_between().child(title("Response speed"))
                .child(button("ask-speed-back",t,"Back",Weight::Plain)
                    .on_press(cx.listener(|me,_,_,cx|me.toggle(Menu::Models,cx)))))
            .child(note(t,model.name.clone()))
            .child(note(t,"Applies to this task and its follow-ups during this connection. Helpers and routines keep their defaults."));
        if let Some(default) = model.speeds.iter().find(|speed| speed.is_default()) {
            body = body.child(note(
                t,
                format!("Default · {} · {}", default.name(), default.description()),
            ));
        }
        body = body.child(
            button(
                "ask-speed-default",
                t,
                if self.speed.is_some() {
                    "Use default"
                } else {
                    "Default selected"
                },
                Weight::Quiet,
            )
            .disabled(self.speed.is_none())
            .on_press(cx.listener(move |me, _, _, cx| me.choose_speed(&reset, None, cx))),
        );
        for (i, speed) in model
            .speeds
            .iter()
            .enumerate()
            .filter(|(_, s)| !s.is_default())
        {
            let selected = self.speed.as_ref() == Some(speed);
            body = body.child(note(
                t,
                format!("{} · {}", speed.name(), speed.description()),
            ));
            if !speed.has_usage_terms() {
                body = body.child(note(
                    t,
                    "Unavailable until Codex lists the cost or usage rate.",
                ));
                continue;
            }
            let pick = choice.clone();
            let speed = speed.clone();
            let label = if selected {
                format!("{} selected", speed.name())
            } else {
                format!("Use {} for this task", speed.name())
            };
            body = body.child(
                button(("ask-speed-choice", i), t, label, Weight::Quiet)
                    .disabled(selected)
                    .on_press(cx.listener(move |me, _, _, cx| {
                        me.choose_speed(&pick, Some(speed.clone()), cx)
                    })),
            );
        }
        body.into_any_element()
    }

    fn choose_speed(
        &mut self,
        choice: &Choice,
        speed: Option<ServiceTier>,
        cx: &mut Context<Self>,
    ) {
        if self.sending || !self.active || self.menu != Some(Menu::Speed) {
            return;
        }
        let accepted = self.space(cx) == Some(choice.space)
            && !self.private()
            && self.model.as_ref() == Some(&choice.model)
            && self.agent == choice.task
            && self.speed == choice.previous
            && speed.as_ref().is_none_or(|value| {
                !value.is_default()
                    && value.has_usage_terms()
                    && choice.model.speeds.contains(value)
            })
            && agents::global(cx).is_some_and(|entity| {
                entity.update(cx, |agents, cx| {
                    agents.threads()
                        && options(agents).contains(&choice.model)
                        && choice.task.as_ref().is_none_or(|id| {
                            agents.task_speed(id) == choice.previous.as_ref()
                                && agents.set_task_speed(
                                    id,
                                    choice.space,
                                    (&choice.model.provider, &choice.model.id),
                                    speed.clone(),
                                    cx,
                                )
                        })
                })
            });
        if accepted {
            self.speed = speed;
            self.manual = true;
            self.notice = None;
            self.invalidate();
        } else {
            self.notice =
                Some("The task or model changed. Check its speed again before sending.".into());
        }
        self.menu = None;
        self.focus = true;
        cx.notify();
    }
}
