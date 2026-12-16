//! Resolve the native OpenAI binary. No environment path, node wrapper, user
//! script or shell is run. Verify the developer signature off the UI thread.
use std::{path::PathBuf, process::Stdio};
pub(super) fn program() -> Option<PathBuf> {
    let home = super::super::clients::home();
    let arch = if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "x64"
    };
    let target = if arch == "arm64" { "aarch64" } else { "x86_64" };
    let installed = format!(
        "lib/node_modules/@openai/codex/node_modules/@openai/codex-darwin-{arch}/vendor/{target}-apple-darwin/bin/codex"
    );
    let mut seen = Vec::new();
    for prefix in [
        home.join(".local"),
        PathBuf::from("/opt/homebrew"),
        PathBuf::from("/usr/local"),
    ] {
        for entry in [prefix.join("bin/codex"), prefix.join(&installed)] {
            let Ok(path) = entry.canonicalize() else {
                continue;
            };
            if !path.is_file()
                || path.extension().is_some_and(|s| s == "js")
                || seen.contains(&path)
            {
                continue;
            }
            if crate::child::command("/usr/bin/codesign").env_clear().current_dir("/")
                .args(["--verify","--strict",r#"-R=anchor apple generic and identifier "codex" and certificate leaf[subject.OU] = "2DC432GLL2""#])
                .arg(&path).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s|s.success()){
                return Some(path);
            }
            seen.push(path);
        }
    }
    None
}
