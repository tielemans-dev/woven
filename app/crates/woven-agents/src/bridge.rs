use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

pub const TOKEN: &str = "BROWSER_AGENT_TOKEN";

pub const NAME: &str = if cfg!(windows) {
    "mcp-bridge.exe"
} else {
    "mcp-bridge"
};

pub fn store_alias(local_app_data: &str) -> PathBuf {
    format!(
        r"{}\{}-mcp-bridge.exe",
        store_aliases(local_app_data),
        env!("APP_NAME")
    )
    .into()
}

pub fn store_aliases(local_app_data: &str) -> String {
    format!(r"{local_app_data}\Microsoft\WindowsApps")
}

pub fn launch(bridge: &Path, flatpak: Option<&str>) -> Vec<String> {
    let bridge = bridge.to_string_lossy().into_owned();
    match flatpak {
        Some(id) => vec![
            "flatpak".into(),
            "run".into(),
            format!("--command={bridge}"),
            id.into(),
        ],
        None => vec![bridge],
    }
}

pub fn flatpak_id() -> Option<String> {
    let info = std::fs::read_to_string("/.flatpak-info").ok()?;
    std::env::var("FLATPAK_ID")
        .ok()
        .or_else(|| flatpak_name(&info))
        .filter(|id| !id.is_empty())
}

fn flatpak_name(info: &str) -> Option<String> {
    let application = info.split("[Application]").nth(1)?;
    let group = application.split("\n[").next()?;
    group
        .lines()
        .find_map(|line| line.trim().strip_prefix("name="))
        .map(|name| name.trim().into())
}

pub fn off() -> String {
    format!(
        "{0} isn't running, or access for other apps is off. Open {0} and turn it on in Settings › \
         Other apps.",
        crate::PRODUCT
    )
}

pub fn conversation() -> Option<String> {
    super::command::conversation_from_env(|name| std::env::var(name).ok())
}

pub(crate) fn with_conversation(line: &[u8], key: &str) -> Vec<u8> {
    let Ok(mut message) = serde_json::from_slice::<Value>(line) else {
        return line.to_vec();
    };
    if message.get("method").and_then(Value::as_str) != Some("initialize") {
        return line.to_vec();
    }
    let Some(object) = message.as_object_mut() else {
        return line.to_vec();
    };
    let params = object.entry("params").or_insert_with(|| json!({}));
    let Some(params) = params.as_object_mut() else {
        return line.to_vec();
    };
    params.insert("conversation".into(), key.into());
    let mut sent = message.to_string().into_bytes();
    sent.push(b'\n');
    sent
}

fn relay(input: impl Read, mut writer: impl Write, conversation: Option<&str>) -> io::Result<()> {
    let mut input = BufReader::new(input);
    let mut line = Vec::new();
    loop {
        line.clear();
        if input.read_until(b'\n', &mut line)? == 0 {
            return Ok(());
        }
        match conversation {
            Some(key) => writer.write_all(&with_conversation(&line, key))?,
            None => writer.write_all(&line)?,
        }
        writer.flush()?;
    }
}

pub fn run(
    socket: &Path,
    token: &str,
    conversation: Option<String>,
    input: impl Read + Send + 'static,
    mut output: impl Write,
) -> Result<(), String> {
    use super::server;
    let stream = server::connect(socket).map_err(|_| off())?;
    let failed = |error: io::Error| format!("The browser closed the connection: {error}");
    let mut writer = stream.try_clone().map_err(failed)?;
    let wrote = writeln!(writer, "{}", json!({ "token": token }));
    let mut reader = BufReader::new(stream);
    let answer = super::server::read_line(&mut reader).unwrap_or_default();
    let answer: Value = serde_json::from_str(&answer).unwrap_or_default();
    if let Some(refused) = answer.get("error").and_then(Value::as_str) {
        return Err(refused.into());
    }
    wrote.map_err(failed)?;
    if answer.get("ok").is_none() {
        return Err("The browser didn't answer.".into());
    }
    std::thread::spawn(move || {
        _ = relay(input, &mut writer, conversation.as_deref());
        eprintln!("{NAME}: the client closed its end");
        _ = server::close_write(&mut writer);
    });
    let mut line = Vec::new();
    loop {
        line.clear();
        match reader.read_until(b'\n', &mut line) {
            Ok(0) => return Ok(()),
            Ok(_) => output
                .write_all(&line)
                .and_then(|()| output.flush())
                .map_err(failed)?,
            Err(error) => return Err(failed(error)),
        }
    }
}

#[cfg(test)]
mod launch_tests {
    use super::*;

    #[test]
    fn a_client_runs_the_bridge_or_flatpak_runs_it() {
        let bridge = Path::new("/opt/ilo/mcp-bridge");
        assert_eq!(launch(bridge, None), ["/opt/ilo/mcp-bridge"]);
        assert_eq!(
            launch(Path::new("/app/ilo/mcp-bridge"), Some("app.ilo.browser")),
            [
                "flatpak",
                "run",
                "--command=/app/ilo/mcp-bridge",
                "app.ilo.browser"
            ]
        );
        let info = "[Application]\nname=app.ilo.browser\nruntime=runtime/org.freedesktop.Platform/x86_64/25.08\n\n[Instance]\nname=other\n";
        assert_eq!(flatpak_name(info).as_deref(), Some("app.ilo.browser"));
        assert_eq!(flatpak_name("[Instance]\nname=other\n"), None);
    }

    #[test]
    fn a_store_copy_names_the_alias_its_manifest_declares() {
        let manifest = include_str!("../../../platform/windows/package/AppxManifest.xml");
        let declared = manifest
            .split("<uap5:ExecutionAlias Alias=\"")
            .nth(1)
            .and_then(|rest| rest.split('"').next())
            .expect("the manifest declares an alias for the bridge")
            .replace("@NAME@", env!("APP_NAME"));
        assert!(manifest.contains(r#"Executable="mcp-bridge.exe""#));
        assert_eq!(
            store_alias(r"C:\Users\someone\AppData\Local"),
            PathBuf::from(format!(
                r"C:\Users\someone\AppData\Local\Microsoft\WindowsApps\{declared}"
            ))
        );
    }
}
