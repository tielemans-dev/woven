use super::*;
use crate::agents::{cli, task::local::RunnerAccess};

fn command_setup(access: RunnerAccess, ready: Ready, cli: Cli) -> ProviderSetup {
    use ProviderSetup::{Install, SignIn, Unavailable};
    match access {
        RunnerAccess::Unavailable => {
            return Unavailable(
                "The local command needs its sandbox. Use an API key in Settings → Models.",
            );
        }
        RunnerAccess::NeedsTrust => {
            return Unavailable("Review command access in Settings → Models.");
        }
        RunnerAccess::Sandboxed | RunnerAccess::Trusted => {}
    }
    match ready {
        Ready::NotFound if cli.installs() => Install,
        Ready::NotFound => Unavailable("Install the command and check it in Settings → Models."),
        Ready::NeedsUpdate => Unavailable("Update the command and check it in Settings → Models."),
        Ready::Unknown => Unavailable("Check the local command in Settings → Models."),
        Ready::SignedIn | Ready::SignedOut => SignIn,
    }
}

pub(super) fn provider_setup(agents: &agents::Agents, provider: Provider) -> ProviderSetup {
    if account_wire(provider).is_some() {
        return ProviderSetup::SignIn;
    }
    let Some(cli) = cli_of(provider) else {
        return ProviderSetup::Unavailable(
            "Direct sign-in is unavailable in this build. See Settings → Models.",
        );
    };
    command_setup(agents.runner_access(cli), agents.found(cli), cli)
}

pub(super) struct Setup {
    providers: [ProviderSetup; Provider::ALL.len()],
    links: Vec<(Provider, Link)>,
    command: CliInstallState,
    location: String,
    hint: Option<&'static str>,
    config: McpConfig,
    access: Option<McpMode>,
}

impl Setup {
    pub fn read(a: &agents::Agents, asked: &mut HashSet<Cli>) -> Self {
        let pending = a.is_pending(Client::Command);
        let installed = a.is_connected(Client::Command);
        let command = if pending {
            CliInstallState::Installing { step: 0 }
        } else if installed {
            CliInstallState::Installed
        } else {
            CliInstallState::Ready
        };
        let hint = if pending {
            None
        } else if a.failure(Client::Command).is_some() {
            Some("Installation failed. Inspect the command in Settings → Developers.")
        } else if a.is_stale(Client::Command) {
            Some("The command changed. Review it in Settings → Developers.")
        } else if installed && a.command_state() != cli::State::On {
            Some("Check your terminal PATH in Settings → Developers.")
        } else {
            None
        };
        let location = if let Some(path) = a.command_windows_folder() {
            format!("{path}\\{}.exe", cli::LINK)
        } else if a.command_flatpak_line().is_some() {
            "Flatpak · see Settings → Developers".into()
        } else {
            format!("{}/{}", cli::FOLDER_SHOWN, cli::LINK)
        };
        let config = if a.is_pending(Client::Other) {
            McpConfig::Preparing
        } else if a.is_connected(Client::Other) {
            McpConfig::Ready
        } else if a.failure(Client::Other).is_some() {
            McpConfig::Failed
        } else {
            McpConfig::Prepare
        };
        let access = a.other_apps().then(|| match a.others_start() {
            Tier::Look => McpMode::ReadOnly,
            Tier::Work => McpMode::Guard,
            Tier::Full => McpMode::Full,
        });
        Self {
            providers: Provider::ALL.map(|provider| provider_setup(a, provider)),
            links: links(a, asked),
            command,
            location,
            hint,
            config,
            access,
        }
    }

    pub fn apply(self, state: &mut OnboardingState) {
        state.provider_setup = self.providers;
        for (provider, link) in self.links {
            if state.link(provider) != link {
                state.linked(provider, link);
            }
        }
        state.cli = self.command;
        state.cli_location = Some(self.location);
        state.cli_hint = self.hint;
        state.mcp_config = self.config;
        state.mcp = self.access.is_some();
        if let Some(mode) = self.access {
            state.mcp_mode = mode;
        }
        if !state.mcp || self.config != McpConfig::Ready {
            state.copied = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unavailable_or_untrusted_commands_never_offer_sign_in_or_install() {
        for ready in [Ready::NotFound, Ready::SignedOut, Ready::SignedIn] {
            for access in [RunnerAccess::Unavailable, RunnerAccess::NeedsTrust] {
                assert!(!command_setup(access, ready, Cli::Claude).available());
            }
        }
        let access = RunnerAccess::Sandboxed;
        assert_eq!(
            command_setup(access, Ready::NotFound, Cli::Claude),
            ProviderSetup::Install
        );
        assert_eq!(
            command_setup(access, Ready::SignedOut, Cli::Claude),
            ProviderSetup::SignIn
        );
        assert!(!command_setup(access, Ready::NeedsUpdate, Cli::Claude).available());
        assert!(!command_setup(access, Ready::Unknown, Cli::Claude).available());
    }
}
