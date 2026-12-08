use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    Mac,
    Windows,
    Linux,
}

impl Os {
    pub fn current() -> Os {
        if cfg!(target_os = "macos") {
            Os::Mac
        } else if cfg!(target_os = "windows") {
            Os::Windows
        } else {
            Os::Linux
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Chromium,
    Firefox,
    Safari,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Base {
    Support,
    Local,
    Roaming,
    Config,
    Home,
    Store,
    Flatpak,
    Snap,
}

impl Base {
    fn install(self) -> Option<&'static str> {
        match self {
            Store => Some("Microsoft Store"),
            Flatpak => Some("Flatpak"),
            Snap => Some("Snap"),
            Support | Local | Roaming | Config | Home => None,
        }
    }
}

pub struct Browser {
    pub name: &'static str,
    pub family: Family,
    paths: &'static [(Os, Base, &'static str)],
}

use Base::*;
use Family::*;
use Os::*;

pub const BROWSERS: &[Browser] = &[
    Browser {
        name: "Arc",
        family: Chromium,
        paths: &[
            (Mac, Support, "Arc/User Data"),
            (
                Windows,
                Store,
                "TheBrowserCompany.Arc*/LocalCache/Local/Arc/User Data",
            ),
        ],
    },
    Browser {
        name: "Chrome",
        family: Chromium,
        paths: &[
            (Mac, Support, "Google/Chrome"),
            (Windows, Local, "Google/Chrome/User Data"),
            (Linux, Config, "google-chrome"),
            (Linux, Flatpak, "com.google.Chrome/config/google-chrome"),
        ],
    },
    Browser {
        name: "Dia",
        family: Chromium,
        paths: &[(Mac, Support, "Dia/User Data")],
    },
    Browser {
        name: "Ardia",
        family: Chromium,
        paths: &[
            (Mac, Support, "com.ardia.browser/Chromium"),
            (Windows, Local, "Ardia/User Data"),
            (Linux, Config, "ardia"),
        ],
    },
    Browser {
        name: "Edge",
        family: Chromium,
        paths: &[
            (Mac, Support, "Microsoft Edge"),
            (Windows, Local, "Microsoft/Edge/User Data"),
            (Linux, Config, "microsoft-edge"),
            (Linux, Flatpak, "com.microsoft.Edge/config/microsoft-edge"),
        ],
    },
    Browser {
        name: "Brave",
        family: Chromium,
        paths: &[
            (Mac, Support, "BraveSoftware/Brave-Browser"),
            (Windows, Local, "BraveSoftware/Brave-Browser/User Data"),
            (Linux, Config, "BraveSoftware/Brave-Browser"),
            (
                Linux,
                Flatpak,
                "com.brave.Browser/config/BraveSoftware/Brave-Browser",
            ),
            (
                Linux,
                Snap,
                "brave/current/.config/BraveSoftware/Brave-Browser",
            ),
        ],
    },
    Browser {
        name: "Vivaldi",
        family: Chromium,
        paths: &[
            (Mac, Support, "Vivaldi"),
            (Windows, Local, "Vivaldi/User Data"),
            (Linux, Config, "vivaldi"),
            (Linux, Flatpak, "com.vivaldi.Vivaldi/config/vivaldi"),
            (Linux, Snap, "vivaldi/current/.config/vivaldi"),
        ],
    },
    Browser {
        name: "Opera",
        family: Chromium,
        paths: &[
            (Mac, Support, "com.operasoftware.Opera"),
            (Windows, Roaming, "Opera Software/Opera Stable"),
            (Linux, Config, "opera"),
            (Linux, Flatpak, "com.opera.Opera/config/opera"),
            (Linux, Snap, "opera/current/.config/opera"),
        ],
    },
    Browser {
        name: "Chromium",
        family: Chromium,
        paths: &[
            (Mac, Support, "Chromium"),
            (Windows, Local, "Chromium/User Data"),
            (Linux, Config, "chromium"),
            (Linux, Flatpak, "org.chromium.Chromium/config/chromium"),
            (
                Linux,
                Flatpak,
                "io.github.ungoogled_software.ungoogled_chromium/config/chromium",
            ),
            (Linux, Snap, "chromium/common/chromium"),
        ],
    },
    Browser {
        name: "Helium",
        family: Chromium,
        paths: &[
            (Mac, Support, "net.imput.helium"),
            (Windows, Local, "imput/Helium/User Data"),
            (Linux, Config, "net.imput.helium"),
        ],
    },
    Browser {
        name: "ilo",
        family: Chromium,
        paths: &[
            (Mac, Support, "ilo"),
            (Windows, Local, "ilo/User Data"),
            (Linux, Config, "ilo"),
        ],
    },
    Browser {
        name: "Firefox",
        family: Firefox,
        paths: &[
            (Mac, Support, "Firefox"),
            (Windows, Roaming, "Mozilla/Firefox"),
            (
                Windows,
                Store,
                "Mozilla.Firefox*/LocalCache/Roaming/Mozilla/Firefox",
            ),
            (Linux, Home, ".mozilla/firefox"),
            (Linux, Config, "mozilla/firefox"),
            (Linux, Flatpak, "org.mozilla.firefox/.mozilla/firefox"),
            (Linux, Flatpak, "org.mozilla.firefox/config/mozilla/firefox"),
            (Linux, Snap, "firefox/common/.mozilla/firefox"),
        ],
    },
    Browser {
        name: "Zen",
        family: Firefox,
        paths: &[
            (Mac, Support, "zen"),
            (Windows, Roaming, "zen"),
            (Linux, Home, ".zen"),
            (Linux, Config, "zen"),
            (Linux, Flatpak, "app.zen_browser.zen/.zen"),
            (Linux, Flatpak, "app.zen_browser.zen/config/zen"),
        ],
    },
    Browser {
        name: "LibreWolf",
        family: Firefox,
        paths: &[
            (Mac, Support, "librewolf"),
            (Windows, Roaming, "librewolf"),
            (Linux, Home, ".librewolf"),
            (Linux, Config, "librewolf/librewolf"),
            (Linux, Flatpak, "io.gitlab.librewolf-community/.librewolf"),
        ],
    },
    Browser {
        name: "Safari",
        family: Safari,
        paths: &[(Mac, Home, "Library/Safari")],
    },
];

#[derive(Clone, Debug, PartialEq)]
pub struct Roots {
    pub os: Os,
    home: PathBuf,
    local: PathBuf,
    roaming: PathBuf,
    config: PathBuf,
}

impl Roots {
    pub fn system() -> Roots {
        let var = |name: &str| std::env::var_os(name).map(PathBuf::from);
        let home = var("HOME")
            .or_else(|| var("USERPROFILE"))
            .unwrap_or_default();
        Roots {
            os: Os::current(),
            local: var("LOCALAPPDATA").unwrap_or_else(|| home.join("AppData/Local")),
            roaming: var("APPDATA").unwrap_or_else(|| home.join("AppData/Roaming")),
            config: config_home(var, &home),
            home,
        }
    }

    pub fn under(home: &Path, os: Os) -> Roots {
        Roots {
            os,
            home: home.into(),
            local: home.join("AppData/Local"),
            roaming: home.join("AppData/Roaming"),
            config: home.join(".config"),
        }
    }

    fn base(&self, base: Base) -> PathBuf {
        match base {
            Support => self.home.join("Library/Application Support"),
            Local => self.local.clone(),
            Roaming => self.roaming.clone(),
            Config => self.config.clone(),
            Home => self.home.clone(),
            Store => self.local.join("Packages"),
            Flatpak => self.home.join(".var/app"),
            Snap => self.home.join("snap"),
        }
    }
}

pub fn config_home(var: impl Fn(&str) -> Option<PathBuf>, home: &Path) -> PathBuf {
    let name = match var("FLATPAK_ID") {
        Some(_) => "HOST_XDG_CONFIG_HOME",
        None => "XDG_CONFIG_HOME",
    };
    var(name).unwrap_or_else(|| home.join(".config"))
}

#[derive(Clone, Debug)]
pub struct Source {
    pub browser: &'static Browser,
    pub dir: PathBuf,
    pub install: Option<&'static str>,
    pub profiles: Vec<Profile>,
    pub used: Option<SystemTime>,
}

impl std::fmt::Debug for Browser {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name)
    }
}

impl Source {
    pub fn name(&self) -> String {
        match self.install {
            Some(install) => format!("{} ({install})", self.browser.name),
            None => self.browser.name.into(),
        }
    }

    pub fn app_ids(&self, os: Os) -> Vec<String> {
        let mac = |id: &str| vec![id.to_string()];
        match os {
            Os::Mac => match self.browser.name {
                "Arc" => mac("company.thebrowser.Browser"),
                "Chrome" => mac("com.google.Chrome"),
                "Dia" => mac("company.thebrowser.dia"),
                "Ardia" => mac("com.ardia.browser"),
                "Edge" => mac("com.microsoft.edgemac"),
                "Brave" => mac("com.brave.Browser"),
                "Vivaldi" => mac("com.vivaldi.Vivaldi"),
                "Opera" => mac("com.operasoftware.Opera"),
                "Chromium" => mac("org.chromium.Chromium"),
                "Helium" => mac("net.imput.helium"),
                "Firefox" => mac("org.mozilla.firefox"),
                "Zen" => mac("app.zen-browser.zen"),
                "LibreWolf" => mac("org.mozilla.librewolf"),
                "Safari" => mac("com.apple.Safari"),
                _ => Vec::new(),
            },
            Os::Linux => {
                let parts: Vec<String> = (self.dir.components())
                    .map(|part| part.as_os_str().to_string_lossy().into_owned())
                    .collect();
                let after = |a: &str, b: &str| {
                    (parts.windows(3)).find_map(|w| (w[0] == a && w[1] == b).then(|| w[2].clone()))
                };
                if let Some(id) = after(".var", "app") {
                    return vec![id];
                }
                if let Some(name) =
                    (parts.windows(2)).find_map(|w| (w[0] == "snap").then(|| w[1].clone()))
                {
                    return vec![format!("{name}_{name}")];
                }
                let names: &[&str] = match self.browser.name {
                    "Chrome" => &["google-chrome"],
                    "Edge" => &["microsoft-edge"],
                    "Brave" => &["brave-browser"],
                    "Vivaldi" => &["vivaldi-stable"],
                    "Opera" => &["opera"],
                    "Chromium" => &["chromium", "chromium-browser"],
                    "Helium" => &["helium"],
                    "Firefox" => &["firefox", "firefox-esr"],
                    "Zen" => &["zen"],
                    "LibreWolf" => &["librewolf"],
                    _ => &[],
                };
                names.iter().map(|name| name.to_string()).collect()
            }
            Os::Windows => {
                let (exe, registered) = match self.browser.name {
                    "Chrome" => ("chrome.exe", true),
                    "Edge" => ("msedge.exe", true),
                    "Brave" => ("brave.exe", true),
                    "Vivaldi" => ("vivaldi.exe", true),
                    "Chromium" | "Helium" => ("chrome.exe", false),
                    "Firefox" => ("firefox.exe", true),
                    "Zen" => ("zen.exe", true),
                    "LibreWolf" => ("librewolf.exe", true),
                    _ => return Vec::new(),
                };
                let beside = (self.dir.file_name().is_some_and(|name| name == "User Data"))
                    .then(|| self.dir.parent())
                    .flatten()
                    .map(|dir| {
                        dir.join("Application")
                            .join(exe)
                            .to_string_lossy()
                            .into_owned()
                    });
                beside
                    .into_iter()
                    .chain(registered.then(|| exe.to_string()))
                    .collect()
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    pub dir: String,
    pub name: String,
    pub path: PathBuf,
    pub default: bool,
}

pub fn find(roots: &Roots) -> Vec<Source> {
    let mut seen = Vec::new();
    let mut found: Vec<Source> = Vec::new();
    for browser in BROWSERS {
        for &(_, base, path) in browser.paths.iter().filter(|(os, ..)| *os == roots.os) {
            for dir in expand(&roots.base(base), path) {
                let real = std::fs::canonicalize(&dir).unwrap_or_else(|_| dir.clone());
                if seen.contains(&real) {
                    continue;
                }
                seen.push(real);
                found.extend(source(browser, dir, base.install()));
            }
        }
    }
    for index in 0..found.len() {
        let name = found[index].browser.name;
        if found
            .iter()
            .filter(|other| other.browser.name == name)
            .count()
            == 1
        {
            found[index].install = None;
        }
    }
    found.sort_by(|a, b| b.used.cmp(&a.used));
    found
}

fn expand(base: &Path, path: &str) -> Vec<PathBuf> {
    let mut dirs = vec![base.to_path_buf()];
    for part in path.split('/') {
        dirs = match part.split_once('*') {
            None => dirs
                .into_iter()
                .map(|dir| dir.join(part))
                .filter(|dir| dir.exists())
                .collect(),
            Some((start, _)) => dirs
                .into_iter()
                .flat_map(|dir| std::fs::read_dir(dir).into_iter().flatten().flatten())
                .filter(|entry| entry.file_name().to_string_lossy().starts_with(start))
                .map(|entry| entry.path())
                .collect(),
        };
    }
    dirs.retain(|dir| dir.is_dir());
    dirs
}

fn source(
    browser: &'static Browser,
    dir: PathBuf,
    install: Option<&'static str>,
) -> Option<Source> {
    let profiles = match browser.family {
        Chromium => chromium_profiles(&dir),
        Firefox => firefox_profiles(&dir),
        Safari => vec![Profile {
            dir: String::new(),
            name: browser.name.into(),
            path: dir.clone(),
            default: true,
        }],
    };
    if profiles.is_empty() {
        return None;
    }
    let marks: &[&str] = match browser.family {
        Chromium => &["History", "Preferences"],
        Firefox => &["places.sqlite"],
        Safari => &["History.db"],
    };
    let mut files: Vec<PathBuf> = profiles
        .iter()
        .flat_map(|profile| marks.iter().map(|mark| profile.path.join(mark)))
        .collect();
    let mut source = Source {
        browser,
        dir,
        install,
        profiles,
        used: None,
    };
    files.extend(super::sidebar::files(&source));
    let modified = |file: &PathBuf| {
        let modified = file.metadata().ok()?.modified().ok()?;
        modified.duration_since(std::time::UNIX_EPOCH).ok()
    };
    source.used = files
        .iter()
        .filter_map(modified)
        .max()
        .map(|since| UNIX_EPOCH + since);
    Some(source)
}

fn chromium_profiles(dir: &Path) -> Vec<Profile> {
    let state = std::fs::read_to_string(dir.join("Local State")).unwrap_or_default();
    let mut named = profile_names(&state);
    if named.is_empty() {
        named.push(("Default".into(), "Default".into()));
    }
    let mut profiles: Vec<Profile> = named
        .into_iter()
        .map(|(folder, name)| Profile {
            path: dir.join(&folder),
            default: folder == "Default",
            dir: folder,
            name,
        })
        .filter(|profile| profile.path.join("Preferences").is_file())
        .collect();
    if profiles.is_empty() && dir.join("Preferences").is_file() {
        let name = "Default".to_string();
        profiles.push(Profile {
            dir: String::new(),
            name,
            path: dir.to_path_buf(),
            default: true,
        });
    }
    profiles
}

pub fn profile_names(local_state: &str) -> Vec<(String, String)> {
    let Ok(state) = serde_json::from_str::<serde_json::Value>(local_state) else {
        return Vec::new();
    };
    let Some(cache) = state
        .pointer("/profile/info_cache")
        .and_then(|cache| cache.as_object())
    else {
        return Vec::new();
    };
    let mut profiles: Vec<(String, String)> = cache
        .iter()
        .map(|(dir, info)| {
            let name = info
                .get("name")
                .and_then(|name| name.as_str())
                .unwrap_or(dir);
            (dir.clone(), name.to_string())
        })
        .collect();
    profiles.sort_by_key(|(dir, _)| (dir != "Default", dir.len(), dir.clone()));
    profiles
}

fn firefox_profiles(dir: &Path) -> Vec<Profile> {
    let ini = std::fs::read_to_string(dir.join("profiles.ini")).unwrap_or_default();
    let mut profiles = Vec::new();
    let mut installed = None::<String>;
    let mut marked = None::<String>;
    let mut install = false;
    let (mut name, mut path, mut relative, mut default) =
        (None::<String>, None::<String>, true, false);
    let mut done = |name: &mut Option<String>, path: &mut Option<String>, relative, default| {
        if let Some(folder) = path.take() {
            let full = if relative {
                dir.join(&folder)
            } else {
                PathBuf::from(&folder)
            };
            if default {
                marked.get_or_insert(folder.clone());
            }
            let name = name.take().unwrap_or_else(|| folder.clone());
            if full.is_dir() {
                profiles.push(Profile {
                    dir: folder,
                    name,
                    path: full,
                    default: false,
                });
            }
        }
        *name = None;
    };
    for line in ini.lines().map(str::trim) {
        if line.starts_with('[') {
            done(&mut name, &mut path, relative, default);
            install = line.starts_with("[Install");
            (relative, default) = (true, false);
        } else if let Some((key, value)) = line.split_once('=') {
            match (install, key) {
                (true, "Default") => {
                    installed.get_or_insert(value.into());
                }
                (true, _) => {}
                (false, "Name") => name = Some(value.into()),
                (false, "Path") => path = Some(value.into()),
                (false, "IsRelative") => relative = value != "0",
                (false, "Default") => default = value == "1",
                _ => {}
            }
        }
    }
    done(&mut name, &mut path, relative, default);
    let first = profiles.first().map(|profile| profile.dir.clone());
    let default = [installed, marked, first]
        .into_iter()
        .flatten()
        .find(|dir| profiles.iter().any(|profile| profile.dir == *dir));
    for profile in &mut profiles {
        profile.default = Some(&profile.dir) == default.as_ref();
    }
    profiles
}
