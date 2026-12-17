use std::io::{Read, Write};

use woven_agents::command;

fn main() {
    let name = std::env::args_os().next().unwrap_or_default();
    let printed = match command::renamed(&name) {
        Some(printed) => printed,
        None if std::env::args_os()
            .skip(1)
            .eq([std::ffi::OsString::from("--mcp")]) =>
        {
            let profile = woven_core_ffi::profile_dir();
            let Some(agent) = command::added(std::path::Path::new(&profile)) else {
                std::process::exit(command::exit::DISABLED);
            };
            let result = woven_agents::bridge::run(
                &agent.address,
                &agent.token,
                None,
                std::io::stdin(),
                std::io::stdout(),
            );
            if result.is_err() {
                std::process::exit(command::exit::NOT_RUNNING);
            }
            return;
        }
        None if matches!(std::env::args().nth(1).as_deref(), Some("host" | "--host")) => {
            let root = std::path::PathBuf::from(woven_core_ffi::profile_dir());
            woven_agents::peer::run(
                &root,
                &std::env::args().skip(1).collect::<Vec<_>>(),
                std::io::stdin(),
                std::io::stdout(),
                std::io::stderr(),
            )
        }
        None if std::env::args().nth(1).as_deref() == Some("--client") => {
            let root = std::path::PathBuf::from(woven_core_ffi::profile_dir());
            woven_agents::local::run(
                &root,
                &std::env::args().skip(2).collect::<Vec<_>>(),
                std::io::stdin(),
                std::io::stdout(),
            )
        }
        None => {
            let agent = command::added(std::path::Path::new(&woven_core_ffi::profile_dir()));
            let named = std::env::var(command::NAME).ok();
            let input = || {
                let mut text = String::new();
                _ = std::io::stdin().read_to_string(&mut text);
                text
            };
            command::run(
                std::env::args().skip(1).collect(),
                named,
                command::conversation(),
                agent,
                input,
            )
        }
    };
    _ = std::io::stdout().write_all(printed.out.as_bytes());
    _ = std::io::stderr().write_all(printed.err.as_bytes());
    std::process::exit(printed.code);
}
