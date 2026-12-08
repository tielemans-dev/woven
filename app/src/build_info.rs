use std::sync::LazyLock;

use gpui::App;

use crate::updates::{self, Updater};

pub const NEW_ISSUE: &str = env!("APP_ISSUES");
pub const HELP_CENTER: &str = concat!(env!("APP_SITE"), "/help");
pub const WHATS_NEW: &str = concat!(env!("APP_SITE"), "/changelog");
pub const PRIVACY_POLICY: &str = concat!(env!("APP_SITE"), "/privacy");

#[derive(Clone, Debug, PartialEq)]
pub struct BuildInfo {
    pub version: String,
    pub engine: Option<String>,
    pub system: String,
    pub chip: String,
    pub setup: Option<String>,
}

impl BuildInfo {
    pub fn here(cx: &App) -> Self {
        BuildInfo {
            version: version(),
            engine: ENGINE_VERSION.clone(),
            system: system(),
            chip: chip(),
            setup: here_setup(updates::updater(cx)),
        }
    }

    pub fn text(&self) -> String {
        let mut lines = vec![format!("{} {}", env!("APP_NAME"), self.version)];
        lines.extend(
            self.engine
                .as_ref()
                .map(|engine| format!("Chromium {engine}")),
        );
        lines.push(self.system.clone());
        lines.push(self.chip.clone());
        lines.extend(self.setup.clone());
        lines.join("\n")
    }
}

#[cfg(target_os = "linux")]
fn here_setup(_: Updater) -> Option<String> {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").ok();
    Some(linux_setup(
        crate::flatpak::in_flatpak(),
        gpui::guess_compositor(),
        desktop.as_deref(),
    ))
}

#[cfg(windows)]
fn here_setup(updater: Updater) -> Option<String> {
    Some(windows_install(updater).to_owned())
}

#[cfg(not(any(target_os = "linux", windows)))]
fn here_setup(_: Updater) -> Option<String> {
    None
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn linux_setup(flatpak: bool, session: &str, desktop: Option<&str>) -> String {
    let install = if flatpak {
        "Flatpak"
    } else {
        "built from source"
    };
    let mut words = vec![install, session];
    words.extend(desktop.filter(|desktop| !desktop.is_empty()));
    words.join(", ")
}

#[cfg_attr(not(windows), allow(dead_code))]
fn windows_install(updater: Updater) -> &'static str {
    match updater {
        Updater::Store => "the Microsoft Store",
        Updater::Own => "the installer or winget",
        Updater::None => "built from source",
    }
}

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn channel(nightly: bool) -> &'static str {
    match (option_env!("APP_REWORK").is_some(), nightly) {
        (true, _) => "rework",
        (false, true) => "nightly",
        (false, false) => "release",
    }
}

pub fn version() -> String {
    match option_env!("APP_BUILD") {
        Some(build) => format!("{VERSION} ({build})"),
        None => VERSION.to_owned(),
    }
}

pub static ENGINE_VERSION: LazyLock<Option<String>> = LazyLock::new(|| {
    let exe = std::env::current_exe().ok()?;
    if !cfg!(target_os = "macos") {
        return engine_beside(exe.parent()?);
    }
    let frameworks = exe.parent()?.parent()?.join("Frameworks");
    std::fs::read_dir(frameworks)
        .ok()?
        .flatten()
        .find_map(|entry| {
            let name = entry.file_name();
            if !name.to_str()?.ends_with(" Framework.framework") {
                return None;
            }
            let current = std::fs::read_link(entry.path().join("Versions/Current")).ok()?;
            Some(current.to_str()?.to_owned())
        })
});

fn engine_beside(dir: &std::path::Path) -> Option<String> {
    let version = |text: &str| -> Option<(Vec<u64>, String)> {
        let number = |part: &str| {
            part.bytes()
                .all(|b| b.is_ascii_digit())
                .then(|| part.parse().ok())?
        };
        let parts: Vec<u64> = text.split('.').map(number).collect::<Option<_>>()?;
        (parts.len() == 4).then(|| (parts, text.to_owned()))
    };
    if let Ok(text) = std::fs::read_to_string(dir.join("VERSION")) {
        return version(text.trim()).map(|(_, text)| text);
    }
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|entry| version(entry.file_name().to_str()?.strip_suffix(".manifest")?))
        .max()
        .map(|(_, text)| text)
}

pub(crate) fn escape(text: &str) -> String {
    let mut escaped = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                escaped.push(byte as char)
            }
            _ => escaped.push_str(&format!("%{byte:02X}")),
        }
    }
    escaped
}

#[cfg(target_os = "macos")]
fn system() -> String {
    let version = (plist::Value::from_file("/System/Library/CoreServices/SystemVersion.plist")
        .ok())
    .and_then(|plist| {
        Some(
            plist
                .as_dictionary()?
                .get("ProductVersion")?
                .as_string()?
                .to_owned(),
        )
    });
    format!("macOS {}", version.as_deref().unwrap_or("(unknown)"))
}

#[cfg(target_os = "linux")]
fn system() -> String {
    let release = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    (release.lines())
        .find_map(|line| line.strip_prefix("PRETTY_NAME="))
        .map(|name| name.trim_matches('"').to_owned())
        .unwrap_or_else(|| "Linux".to_owned())
}

#[cfg(windows)]
fn system() -> String {
    let read = |name| windows_current_version(name);
    windows_system(
        read("ProductName").as_deref(),
        read("DisplayVersion").as_deref(),
        read("CurrentBuildNumber").as_deref(),
    )
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn system() -> String {
    std::env::consts::OS.to_owned()
}

#[cfg_attr(not(windows), allow(dead_code))]
fn windows_system(product: Option<&str>, release: Option<&str>, build: Option<&str>) -> String {
    fn given(text: Option<&str>) -> Option<&str> {
        text.map(str::trim).filter(|text| !text.is_empty())
    }
    let build: Option<u32> = given(build).and_then(|build| build.parse().ok());
    let mut words = vec![given(product).unwrap_or("Windows").to_owned()];
    if build.is_some_and(|build| build >= WINDOWS_11) {
        words[0] = words[0].replacen("Windows 10", "Windows 11", 1);
    }
    words.extend(given(release).map(str::to_owned));
    words.extend(build.map(|build| format!("(build {build})")));
    words.join(" ")
}

const WINDOWS_11: u32 = 22000;

#[cfg(windows)]
fn windows_current_version(name: &str) -> Option<String> {
    windows_machine_text(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", name)
}

#[cfg(windows)]
fn windows_machine_text(folder: &str, name: &str) -> Option<String> {
    use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (folder, name) = (wide(folder), wide(name));
    let mut text = [0u16; 256];
    let mut size = std::mem::size_of_val(&text) as u32;
    // SAFETY: both names end in a nul, and `size` is `text`'s size in bytes, which the call
    // writes no further than, and sets to what it wrote.
    let read = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            folder.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            text.as_mut_ptr().cast(),
            &mut size,
        )
    };
    (read == 0).then(|| {
        let text = &text[..(size as usize / 2).min(text.len())];
        String::from_utf16_lossy(text)
            .trim_end_matches('\0')
            .to_owned()
    })
}

fn chip() -> String {
    #[cfg(target_os = "macos")]
    let name = (crate::child::command("/usr/sbin/sysctl")
        .args(["-n", "machdep.cpu.brand_string"])
        .output()
        .ok())
    .and_then(|output| String::from_utf8(output.stdout).ok());
    #[cfg(target_os = "linux")]
    let name = (std::fs::read_to_string("/proc/cpuinfo").ok()).and_then(|info| {
        let line = info.lines().find(|line| line.starts_with("model name"))?;
        Some(line.split_once(':')?.1.to_owned())
    });
    #[cfg(windows)]
    let name = windows_machine_text(
        r"HARDWARE\DESCRIPTION\System\CentralProcessor\0",
        "ProcessorNameString",
    );
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    let name: Option<String> = None;
    (name.map(|name| name.trim().to_owned()))
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| std::env::consts::ARCH.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_build_names_the_channel_it_was_built_for() {
        assert_eq!(channel(false), "release");
        assert_eq!(channel(true), "nightly");
    }

    fn made_up() -> BuildInfo {
        BuildInfo {
            version: "0.1.0 (4321)".into(),
            engine: Some("156.0.7600.12".into()),
            system: "macOS 15.1".into(),
            chip: "Apple M2 Pro".into(),
            setup: None,
        }
    }

    #[test]
    fn copies_a_detail_a_line() {
        let text = made_up().text();
        assert_eq!(
            text,
            concat!(
                env!("APP_NAME"),
                " 0.1.0 (4321)\nChromium 156.0.7600.12\nmacOS 15.1\nApple M2 Pro"
            )
        );
    }

    #[cfg(windows)]
    #[test]
    fn reads_windows_version_and_processor() {
        let system = system();
        assert!(
            system.starts_with("Windows ") && system.contains("(build "),
            "expected the edition and build from Windows's version key, read: {system}"
        );
        let chip = chip();
        assert_ne!(
            chip,
            std::env::consts::ARCH,
            "expected the processor's name from the registry, read only the architecture"
        );
    }

    #[test]
    fn names_windows_edition_release_and_build() {
        let named = |product, release, build| windows_system(product, release, build);
        assert_eq!(
            named(Some("Windows 10 Pro"), Some("24H2"), Some("26100")),
            "Windows 11 Pro 24H2 (build 26100)"
        );
        assert_eq!(
            named(Some("Windows 10 Home"), Some("22H2"), Some("19045")),
            "Windows 10 Home 22H2 (build 19045)"
        );
        assert_eq!(
            named(
                Some("Windows Server 2022 Datacenter"),
                Some(""),
                Some("20348")
            ),
            "Windows Server 2022 Datacenter (build 20348)"
        );
        assert_eq!(named(None, None, None), "Windows");
        assert_eq!(named(Some(" "), None, Some("x")), "Windows");
    }

    #[test]
    fn copies_no_engine_line_without_one() {
        let info = BuildInfo {
            engine: None,
            ..made_up()
        };
        assert!(!info.text().contains("Chromium"));
    }

    #[test]
    fn copies_the_install_line() {
        let info = BuildInfo {
            setup: Some("Flatpak, Wayland, Hyprland".into()),
            ..made_up()
        };
        assert!(
            info.text()
                .ends_with("\nApple M2 Pro\nFlatpak, Wayland, Hyprland")
        );
    }

    #[test]
    fn names_linuxs_install_session_and_desktop() {
        assert_eq!(
            linux_setup(true, "Wayland", Some("Hyprland")),
            "Flatpak, Wayland, Hyprland"
        );
        assert_eq!(
            linux_setup(false, "X11", Some("")),
            "built from source, X11"
        );
        assert_eq!(linux_setup(false, "X11", None), "built from source, X11");
    }

    #[test]
    fn names_what_installed_a_windows_copy() {
        assert_eq!(windows_install(Updater::Store), "the Microsoft Store");
        assert_eq!(windows_install(Updater::Own), "the installer or winget");
        assert_eq!(windows_install(Updater::None), "built from source");
    }

    #[test]
    fn escapes_what_a_query_cant_hold() {
        assert_eq!(escape("a&b=c/d é"), "a%26b%3Dc%2Fd%20%C3%A9");
    }

    #[test]
    fn reads_the_engines_version_beside_chrome() {
        let dir = std::env::temp_dir().join(format!("ilo-engine-version-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = |name: &str, text: &str| std::fs::write(dir.join(name), text).unwrap();
        file("chrome.exe.manifest", "");
        assert_eq!(engine_beside(&dir), None);
        file("156.0.8078.47.manifest", "");
        assert_eq!(engine_beside(&dir).as_deref(), Some("156.0.8078.47"));
        file("156.0.8078.9.manifest", "");
        file("156.0.8078.79.manifest", "");
        file("155.0.9999.99.manifest", "");
        assert_eq!(engine_beside(&dir).as_deref(), Some("156.0.8078.79"));
        file("VERSION", "156.0.8078.48\n");
        assert_eq!(engine_beside(&dir).as_deref(), Some("156.0.8078.48"));
        file("VERSION", "MAJOR=156\n");
        assert_eq!(engine_beside(&dir), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[gpui::test]
    fn reads_this_computer(cx: &mut gpui::TestAppContext) {
        let info = cx.update(|cx| BuildInfo::here(cx));
        assert!(info.version.starts_with(env!("CARGO_PKG_VERSION")));
        assert!(!info.system.is_empty());
        assert!(!info.chip.is_empty());
    }
}
