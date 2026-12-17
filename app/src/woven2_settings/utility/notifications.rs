use super::*;
#[cfg(target_os = "macos")]
use crate::needs_you;
use crate::needs_you::Preferences;

#[derive(Clone, Copy)]
enum Event {
    Task,
    Attention,
    Routine,
    Titles,
}

impl Event {
    fn choice(self, prefs: &mut Preferences) -> &mut bool {
        match self {
            Self::Task => &mut prefs.tasks,
            Self::Attention => &mut prefs.attention,
            Self::Routine => &mut prefs.routines,
            Self::Titles => &mut prefs.titles,
        }
    }
}

impl Utility {
    pub(super) fn notifications(&self, t: &'static Theme, cx: &mut Context<Self>) -> AnyElement {
        let Some(a) = agents::global(cx) else {
            return note(t, "Notifications are unavailable.").into_any_element();
        };
        let agent = a.read(cx);
        let mut prefs = agent.alerts().clone();
        let on = agent.sound();
        let mut rows = Vec::new();
        for (index, (id, event, label, cue)) in [
            (
                "alert-attention",
                Event::Attention,
                "A task needs you or stops with an error",
                None,
            ),
            ("alert-task", Event::Task, "A task finishes", None),
            (
                "alert-routine",
                Event::Routine,
                "A routine finishes",
                Some("On the first failure, then again after a successful run."),
            ),
            (
                "alert-titles",
                Event::Titles,
                "Show task titles",
                Some("Titles can appear on the lock screen."),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let enabled = *event.choice(&mut prefs);
            rows.push(setting(
                t,
                ("alert-row", index),
                label,
                cue,
                setting_switch(t, id, label, enabled).on_change(cx.listener(
                    move |_, _: &bool, _, cx| {
                        if let Some(a) = agents::global(cx) {
                            a.update(cx, |a, cx| {
                                let mut prefs = a.alerts().clone();
                                *event.choice(&mut prefs) = !enabled;
                                a.set_alerts(prefs, cx);
                            });
                        }
                    },
                )),
            ));
        }
        rows.push(setting(
            t,
            "alert-row-sound",
            "Play a sound",
            Some(if agent.threads() {
                "Follows the schedule under Tasks and websites."
            } else {
                "Enable tasks in Models to receive task notifications."
            }),
            setting_switch(t, "task-sound", "Play a sound", on).on_change(cx.listener(
                move |_, _: &bool, _, cx| {
                    if let Some(a) = agents::global(cx) {
                        a.update(cx, |a, cx| a.set_sound(!on, cx));
                    }
                },
            )),
        ));
        let alerts = section(t, Some("Task alerts"), rows);
        let sounds = div().flex().flex_none().flex_col().gap(px(8.));
        #[cfg(target_os = "macos")]
        let sounds = if on {
            sounds.child(self.tone_picker(t, &prefs, cx))
        } else {
            sounds
        };
        div()
            .flex()
            .flex_none()
            .flex_col()
            .child(alerts)
            .child(sounds.children(self.status.map(|s| note(t, s))))
            .child(note(t, "Private chats never send alerts.").pt(px(8.)))
            .into_any_element()
    }

    #[cfg(target_os = "macos")]
    fn tone_picker(
        &self,
        t: &'static Theme,
        prefs: &Preferences,
        cx: &Context<Self>,
    ) -> AnyElement {
        use needs_you::alert;
        let mut tones = line().flex_wrap();
        for (index, (id, name)) in alert::TONES.into_iter().enumerate() {
            tones = tones.child(
                button(
                    ("alert-tone", index),
                    t,
                    name,
                    if prefs.tone() == id {
                        Weight::Quiet
                    } else {
                        Weight::Plain
                    },
                )
                .on_press(cx.listener(move |me, _, _, cx| me.choose_tone(id.to_owned(), cx))),
            );
        }
        if alert::custom(prefs.tone()) {
            tones = tones.child(note(t, "Custom WAV selected"));
        }
        div().flex().flex_col().gap(px(8.)).child(tones)
            .child(line()
                .child(button("alert-preview",t,"Preview",Weight::Quiet).on_press(cx.listener(|me,_,_,cx|{
                    let ok=agents::global(cx).is_some_and(|a|needs_you::preview(a.read(cx).alerts(),cx));
                    me.status=if !ok{Some("Couldn’t open this sound. Choose another file.")}
                        else if agents::personal::private_test(){Some("Preview checked. Audio stays off in a test window.")}else{None};
                    cx.notify();
                })))
                .child(button("alert-wav",t,"Choose WAV…",Weight::Plain).on_press(cx.listener(|me,_,_,cx|me.import_tone(cx)))))
            .child(note(t,"Copies a PCM WAV under 30 seconds, up to 512 KB, to your Library/Sounds folder. macOS controls sound and Focus settings."))
            .into_any_element()
    }

    #[cfg(target_os = "macos")]
    fn choose_tone(&mut self, tone: String, cx: &mut Context<Self>) {
        if let Some(a) = agents::global(cx) {
            a.update(cx, |a, cx| {
                let mut prefs = a.alerts().clone();
                prefs.tone = tone;
                a.set_alerts(prefs, cx);
            });
        }
        self.status = None;
        cx.notify();
    }

    #[cfg(target_os = "macos")]
    fn import_tone(&mut self, cx: &mut Context<Self>) {
        let hidden = agents::personal::private_test();
        let test_path = (!cfg!(feature = "prod") && hidden)
            .then(|| std::env::var_os("BROWSER_ALERT_WAV").map(PathBuf::from))
            .flatten();
        let dialog = (!hidden).then(|| {
            cx.prompt_for_paths(PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some("Choose WAV".into()),
            })
        });
        cx.spawn(async move |me, cx| {
            let path = match dialog {
                Some(chosen) => chosen
                    .await
                    .ok()
                    .and_then(Result::ok)
                    .flatten()
                    .and_then(|v| v.into_iter().next()),
                None => test_path,
            };
            let Some(path) = path else {
                return;
            };
            let result = cx
                .background_executor()
                .spawn(async move { needs_you::alert::import(&path) })
                .await;
            _ = me.update(cx, |me, cx| {
                match result {
                    Ok(tone) => me.choose_tone(tone, cx),
                    Err(message) => me.status = Some(message),
                }
                cx.notify();
            });
        })
        .detach();
    }
}
