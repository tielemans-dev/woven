use super::{Agents, Cli, Context, Ready};
use crate::agents::ready::{Candidate, Trust};
use crate::agents::wall::Runs;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RunnerAccess {
    Sandboxed,
    Unavailable,
    NeedsTrust,
    Trusted,
}

impl RunnerAccess {
    pub fn detail(self) -> &'static str {
        match self {
            Self::Sandboxed => {
                concat!(
                    env!("PRODUCT_TITLE"),
                    " uses the macOS sandbox for this command. Changing a task’s access keeps the sandbox in place."
                )
            }
            Self::Unavailable => {
                concat!(
                    "The sandbox helper is unavailable. ",
                    env!("PRODUCT_TITLE"),
                    " won’t run this command or check its sign-in."
                )
            }
            Self::NeedsTrust => {
                concat!(
                    "No OS sandbox. ",
                    env!("PRODUCT_TITLE"),
                    " needs your trust before running this command, even to check its sign-in."
                )
            }
            Self::Trusted => {
                concat!(
                    "Trusted for this session. No OS sandbox. Task permissions only limit ",
                    env!("PRODUCT_TITLE"),
                    "’s tools."
                )
            }
        }
    }

    pub fn enabled(self) -> bool {
        matches!(self, Self::Sandboxed | Self::Trusted)
    }
}

impl Agents {
    pub fn runner_access(&self, cli: Cli) -> RunnerAccess {
        match self.listed_runs(cli) {
            Runs::Not => RunnerAccess::Unavailable,
            Runs::Boxed => RunnerAccess::Sandboxed,
            Runs::Unboxed => {
                #[cfg(test)]
                if self.tasks.trust_fixture {
                    return RunnerAccess::Trusted;
                }
                match self.tasks.trust.get(&cli).is_some_and(Trust::active) {
                    true => RunnerAccess::Trusted,
                    false => RunnerAccess::NeedsTrust,
                }
            }
        }
    }

    pub fn runner_candidate(&self, cli: Cli) -> Option<Candidate> {
        if self.runner_access(cli) != RunnerAccess::NeedsTrust {
            return None;
        }
        let program = self.tasks.found.get(&cli)?.program.as_deref()?;
        Candidate::inspect(cli, program)
    }

    pub fn runner_located(&self, cli: Cli) -> bool {
        self.tasks
            .found
            .get(&cli)
            .is_some_and(|found| found.program.is_some())
    }

    pub fn trust_runner(
        &mut self,
        cli: Cli,
        candidate: &Candidate,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.threads() || self.runner_access(cli) != RunnerAccess::NeedsTrust {
            return false;
        }
        let Some(found) = self.tasks.found.get_mut(&cli) else {
            return false;
        };
        let Some(program) = found.program.as_deref() else {
            return false;
        };
        let Some(trust) = candidate.approve(cli, program) else {
            self.look_up_assistant(cli, cx);
            return false;
        };
        found.ready = Ready::Unknown;
        found.models = None;
        self.tasks.trust.insert(cli, trust);
        log!(
            "browser: local command {} trusted for this session",
            cli.id()
        );
        self.look_up_assistant(cli, cx);
        cx.notify();
        true
    }

    pub(in crate::agents) fn command_allowed(&self, cli: Cli) -> bool {
        match self.runs(cli) {
            Runs::Not => false,
            Runs::Boxed => true,
            Runs::Unboxed => {
                #[cfg(test)]
                if self.tasks.trust_fixture {
                    return true;
                }
                self.tasks
                    .found
                    .get(&cli)
                    .and_then(|found| found.program.as_deref())
                    .is_some_and(|program| {
                        self.tasks
                            .trust
                            .get(&cli)
                            .is_some_and(|trust| trust.allows(cli, program))
                    })
            }
        }
    }

    pub fn revoke_runners(&mut self, cx: &mut Context<Self>) {
        for cli in Cli::ALL {
            self.revoke_runner(cli, cx);
        }
    }

    pub fn revoke_runner(&mut self, cli: Cli, cx: &mut Context<Self>) {
        let Some(trust) = self.tasks.trust.remove(&cli) else {
            return;
        };
        trust.revoke();
        if let Some(found) = self.tasks.found.get_mut(&cli) {
            found.ready = Ready::Unknown;
            found.models = None;
        }
        self.drop_command_sign_in(cli);
        self.tasks.limits.remove(&cli);
        self.disconnect_program(cli, cx);
        self.save();
        log!("browser: local command {} trust revoked", cli.id());
        cx.notify();
    }

    pub(super) fn check_command(&mut self, cli: Cli, cx: &mut Context<Self>) -> bool {
        if self.command_allowed(cli) {
            return true;
        }
        self.revoke_runner(cli, cx);
        false
    }
}
