use super::*;
use crate::agents::{
    ready::{Candidate, Ready},
    runner::Cli,
    sign_in::Offer,
    task::local::RunnerAccess,
};

#[derive(Default)]
pub(super) struct Commands {
    review: Option<(Cli, Candidate)>,
    changed: Option<Cli>,
}

fn command_state(a: &agents::Agents, cli: Cli) -> String {
    use RunnerAccess::*;
    let access = a.runner_access(cli);
    if access == Unavailable {
        return "Unavailable".into();
    }
    if !a.threads() {
        return "Tasks off".into();
    }
    if a.looking() {
        return "Checking…".into();
    }
    match (access, a.found(cli)) {
        (_, Ready::NotFound) => "Not installed".into(),
        (NeedsTrust, _) if a.runner_located(cli) => "Needs trust".into(),
        (_, Ready::Unknown) if !a.runner_located(cli) => "Unchecked".into(),
        (_, Ready::Unknown) => "Check failed".into(),
        _ => a.assistant_row(cli).line,
    }
}

impl Models {
    pub(in crate::woven2_settings) fn reset_commands(&mut self, cx: &mut Context<Self>) {
        self.commands = Commands::default();
        cx.notify();
    }

    pub(super) fn commands(
        &self,
        t: &'static Theme,
        a: &agents::Agents,
        query: &str,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let mut rows = Vec::new();
        for cli in Cli::ALL {
            if !format!(
                "local commands terminal cli sandbox trust {} {}",
                cli.name(),
                cli.program()
            )
            .to_lowercase()
            .contains(query)
            {
                continue;
            }
            let name = cli.name();
            let id = |suffix: &str| SharedString::from(format!("command-{}-{suffix}", cli.id()));
            let access = a.runner_access(cli);
            let enabled = a.threads();
            let checking = a.looking();
            let status = command_state(a, cli);
            let detail = match access {
                RunnerAccess::Sandboxed => "macOS sandbox",
                _ => access.detail(),
            };
            let mut header = line()
                .relative()
                .children(woven_ui::probe::track(id("state"), status.clone()))
                .child(icon(Icon::Keyboard, 16., t.ink2))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(title(name))
                        .child(note(t, format!("{} · {detail}", cli.program()))),
                )
                .child(note(t, status));
            let mut item = div().flex().flex_none().flex_col().min_w_0().gap(px(6.));
            if enabled
                && access == RunnerAccess::NeedsTrust
                && let Some((_, candidate)) = self
                    .commands
                    .review
                    .as_ref()
                    .filter(|(which, _)| *which == cli)
            {
                let candidate = candidate.clone();
                item = item
                    .child(title(format!("Allow {name} to run on this device?")))
                    .child(note(t, candidate.path().display().to_string()).whitespace_normal())
                    .child(note(t,concat!("This program can access your files, network and environment and may save task history, even with Look access. Trust applies across ", env!("PRODUCT_TITLE"), " profiles. It ends on lock, when you turn tasks off or when you quit.")))
                    .child(note(t,concat!(env!("PRODUCT_TITLE"), " will run the command now to check sign-in and available models.")))
                    .child(line().justify_end()
                        .child(button(id("cancel"),t,"Cancel",Weight::Plain)
                            .on_press(cx.listener(|me,_,_,cx|me.reset_commands(cx))))
                        .child(button(id("trust"),t,"Trust for this session",Weight::Quiet).disabled(checking)
                            .on_press(cx.listener(move|me,_,_,cx|{
                                if me.commands.review.as_ref().is_none_or(|(which, shown)| *which != cli || *shown != candidate) {return;}
                                let granted=agents::global(cx).is_some_and(|a|a.update(cx,|a,cx|a.trust_runner(cli,&candidate,cx)));
                                me.commands.review=None;
                                me.commands.changed=(!granted).then_some(cli);
                                cx.notify();
                            }))));
            } else if enabled && access != RunnerAccess::Unavailable {
                let mut controls = line().flex_wrap();
                let locate = access == RunnerAccess::NeedsTrust;
                controls = controls.child(
                    button(
                        id("check"),
                        t,
                        if locate {
                            "Locate command"
                        } else {
                            "Check sign-in"
                        },
                        Weight::Quiet,
                    )
                    .disabled(checking)
                    .on_press(cx.listener(move |me, _, _, cx| {
                        me.reset_commands(cx);
                        if let Some(a) = agents::global(cx)
                            && a.read(cx).threads()
                            && a.read(cx).runner_access(cli) == access
                        {
                            a.update(cx, |a, cx| a.look_up_assistant(cli, cx));
                        }
                    })),
                );
                if locate && a.runner_located(cli) {
                    controls = controls.child(
                        button(id("review"), t, "Review access…", Weight::Quiet)
                            .disabled(checking)
                            .on_press(cx.listener(move |me, _, _, cx| {
                                me.commands.review = agents::global(cx)
                                    .and_then(|a| a.read(cx).runner_candidate(cli))
                                    .map(|candidate| (cli, candidate));
                                me.commands.changed = me.commands.review.is_none().then_some(cli);
                                cx.notify();
                            })),
                    );
                }
                if access == RunnerAccess::Trusted {
                    controls = controls.child(
                        button(id("revoke"), t, "Revoke trust", Weight::Plain).on_press(
                            cx.listener(move |me, _, _, cx| {
                                if let Some(a) = agents::global(cx) {
                                    a.update(cx, |a, cx| a.revoke_runner(cli, cx));
                                }
                                me.reset_commands(cx);
                            }),
                        ),
                    );
                    item = item.child(note(
                        t,
                        concat!(
                            "Revoking trust stops this command’s ",
                            env!("PRODUCT_TITLE"),
                            " tasks. It can’t remove data the command already received."
                        ),
                    ));
                }
                if access.enabled() && cli == Cli::Claude {
                    let offer = a.assistant_row(cli).offer;
                    let action = match offer {
                        Offer::Install | Offer::TryInstall if a.found(cli) == Ready::NotFound => {
                            Some("Install and sign in")
                        }
                        Offer::SignIn | Offer::TryAgain if a.runner_located(cli) => Some("Sign in"),
                        Offer::Cancel => Some("Cancel sign-in"),
                        Offer::SignedIn if a.signs_in_boxed(cli) => Some("Disconnect"),
                        _ => None,
                    };
                    if let Some(label) = action {
                        controls = controls.child(
                            button(id("login"), t, label, Weight::Quiet)
                                .disabled(checking)
                                .on_press(cx.listener(move |_, _, _, cx| {
                                    if let Some(a) = agents::global(cx)
                                        && a.read(cx).threads()
                                        && a.read(cx).runner_access(cli) == access
                                        && a.read(cx).assistant_row(cli).offer == offer
                                    {
                                        super::super::connect(cli.name(), cx);
                                    }
                                })),
                        );
                    }
                }
                if access == RunnerAccess::Trusted
                    && cli == Cli::Agy
                    && a.found(cli) == Ready::SignedOut
                {
                    item = item.child(note(
                        t,
                        "Sign in with Antigravity, then check sign-in again.",
                    ));
                }
                if self.commands.changed == Some(cli) {
                    item=item.child(note(t,"The command changed or is unavailable. Locate it again before trusting it."));
                }
                header = header.child(controls);
            }
            rows.push(
                div()
                    .py(px(9.))
                    .child(header)
                    .child(item)
                    .into_any_element(),
            );
        }
        (!rows.is_empty()).then(|| section(t, Some("Local commands"), rows))
    }
}
