use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use sha2::{Digest, Sha256};

pub const TARBALL: &str = concat!(env!("PRODUCT_NAME"), "-linux-x86_64.tar.xz");
pub const CHECKSUM: &str = concat!(env!("PRODUCT_NAME"), "-linux-x86_64.tar.xz.sha256");
const NEW: &str = concat!(".", env!("PRODUCT_NAME"), "-new");
const OLD: &str = concat!(".", env!("PRODUCT_NAME"), "-old");
const STAGED: &str = "staged-version";
const ID: &str = env!("APP_ID");

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Install {
    pub share: PathBuf,
    pub bin: PathBuf,
}

impl Install {
    pub fn at(data_home: Option<OsString>, home: &Path) -> Install {
        let share = data_home
            .map(PathBuf::from)
            .filter(|share| share.is_absolute())
            .unwrap_or_else(|| home.join(".local/share"));
        Install {
            share,
            bin: home.join(".local/bin"),
        }
    }

    pub fn here(in_flatpak: bool) -> Option<Install> {
        let home = std::env::var_os("HOME").filter(|home| !home.is_empty())?;
        let install = Install::at(std::env::var_os("XDG_DATA_HOME"), Path::new(&home));
        let exe = std::env::current_exe().ok()?;
        install.runs(&exe, in_flatpak).then_some(install)
    }

    pub fn runs(&self, exe: &Path, in_flatpak: bool) -> bool {
        let app = self.app();
        let app = app.canonicalize().unwrap_or(app);
        !in_flatpak
            && exe.file_name().is_some_and(|name| name == "chrome")
            && exe.parent() == Some(app.as_path())
    }

    pub fn app(&self) -> PathBuf {
        self.share.join(env!("PRODUCT_NAME"))
    }

    pub fn chrome(&self) -> PathBuf {
        self.app().join("chrome")
    }

    pub fn desktop(&self) -> PathBuf {
        self.share
            .join("applications")
            .join(format!("{ID}.desktop"))
    }

    pub fn icon(&self) -> PathBuf {
        let apps = self.share.join("icons").join("hicolor/scalable/apps");
        apps.join(format!("{ID}.svg"))
    }

    fn new(&self) -> PathBuf {
        self.share.join(NEW)
    }

    fn old(&self) -> PathBuf {
        self.share.join(OLD)
    }

    pub fn staged(&self) -> Option<String> {
        let new = self.new();
        let version = std::fs::read_to_string(new.join(STAGED)).ok()?;
        (is_build(&new) && !version.trim().is_empty()).then(|| version.trim().to_string())
    }

    pub fn tidy(&self) {
        _ = std::fs::remove_dir_all(self.old());
    }
}

fn is_build(dir: &Path) -> bool {
    executable(&dir.join("chrome")) && dir.join("glibc").is_file()
}

#[cfg(unix)]
fn executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o100 != 0)
}

#[cfg(not(unix))]
fn executable(path: &Path) -> bool {
    path.is_file()
}

pub fn latest_url() -> String {
    let repository = env!("APP_ISSUES")
        .trim_end_matches("/new")
        .trim_end_matches("/issues");
    let path = repository.trim_start_matches("https://github.com/");
    format!("https://api.github.com/repos/{path}/releases/latest")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub tarball: String,
    pub checksum: String,
}

pub fn offered(json: &str, own: &str) -> Result<Option<Release>, String> {
    let release: serde_json::Value = serde_json::from_str(json)
        .map_err(|error| format!("the release list didn’t read: {error}"))?;
    let flag = |key: &str| release[key].as_bool().unwrap_or(false);
    let Some(tag) = release["tag_name"].as_str() else {
        return Err("the latest release has no tag".into());
    };
    if flag("draft") || flag("prerelease") || !newer(tag, own) {
        return Ok(None);
    }
    let asset = |name: &str| {
        release["assets"].as_array()?.iter().find_map(|asset| {
            (asset["name"].as_str() == Some(name))
                .then(|| asset["browser_download_url"].as_str().map(str::to_string))
                .flatten()
        })
    };
    let (Some(tarball), Some(checksum)) = (asset(TARBALL), asset(CHECKSUM)) else {
        return Ok(None);
    };
    Ok(Some(Release {
        version: tag.trim_start_matches('v').to_string(),
        tarball,
        checksum,
    }))
}

pub fn newer(tag: &str, own: &str) -> bool {
    fn numbers(version: &str) -> Option<[u64; 3]> {
        let mut parts = version.split('.');
        let mut number = || parts.next()?.parse::<u64>().ok();
        let numbers = [number()?, number()?, number()?];
        parts.next().is_none().then_some(numbers)
    }
    let tag = tag.strip_prefix('v').unwrap_or(tag);
    let own = own.split(['-', '+']).next().unwrap_or(own);
    matches!((numbers(tag), numbers(own)), (Some(tag), Some(own)) if tag > own)
}

pub fn glibc_runs(need: &str, have: &str) -> bool {
    fn numbers(version: &str) -> Option<(u64, u64)> {
        let mut parts = version.trim().split('.');
        Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
    }
    matches!((numbers(need), numbers(have)), (Some(need), Some(have)) if have >= need)
}

pub fn host_glibc() -> Option<String> {
    let output = |program: &str, args: &[&str]| {
        let output = crate::child::command(program).args(args).output().ok()?;
        output
            .status
            .success()
            .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
    };
    let getconf = output("getconf", &["GNU_LIBC_VERSION"])
        .and_then(|text| text.split_whitespace().nth(1).map(str::to_string));
    getconf.or_else(|| {
        output("ldd", &["--version"])?
            .lines()
            .next()?
            .split_whitespace()
            .last()
            .map(str::to_string)
    })
}

pub fn checksum_matches(file: &Path, checksum: &str) -> io::Result<bool> {
    let Some(want) = checksum.split_whitespace().next() else {
        return Ok(false);
    };
    let mut hasher = Sha256::new();
    let mut file = std::fs::File::open(file)?;
    let mut buffer = vec![0; 1 << 16];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    let have: String = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    Ok(want.eq_ignore_ascii_case(&have))
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(30)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_per_read(Some(Duration::from_secs(60)))
        .build()
        .into()
}

fn fetch(url: &str, to: &mut dyn Write) -> Result<(), String> {
    let failed = |error: &dyn std::fmt::Display| format!("the download of {url} failed: {error}");
    let response = agent().get(url).call().map_err(|error| failed(&error))?;
    let mut body = response.into_body().into_reader();
    io::copy(&mut body, to).map_err(|error| failed(&error))?;
    Ok(())
}

pub fn check(url: &str, own: &str) -> Result<Option<Release>, String> {
    let mut json = Vec::new();
    fetch(url, &mut json)?;
    offered(&String::from_utf8_lossy(&json), own)
}

pub fn stage(
    install: &Install,
    release: &Release,
    glibc: Option<&str>,
    temp: &Path,
) -> Result<(), String> {
    if install.staged().as_deref() == Some(release.version.as_str()) {
        return Ok(());
    }
    let new = install.new();
    _ = std::fs::remove_dir_all(&new);
    _ = std::fs::remove_dir_all(temp);
    let staged = std::fs::create_dir_all(temp)
        .map_err(|error| format!("no folder for the download: {error}"))
        .and_then(|()| unpacked(install, release, glibc, temp));
    _ = std::fs::remove_dir_all(temp);
    if staged.is_err() {
        _ = std::fs::remove_dir_all(&new);
    }
    staged
}

fn unpacked(
    install: &Install,
    release: &Release,
    glibc: Option<&str>,
    temp: &Path,
) -> Result<(), String> {
    let tarball = temp.join(TARBALL);
    let file = |path: &Path| std::fs::File::create(path).map_err(|error| error.to_string());
    fetch(&release.tarball, &mut file(&tarball)?)?;
    let mut checksum = Vec::new();
    fetch(&release.checksum, &mut checksum)?;
    let checksum = String::from_utf8_lossy(&checksum);
    if !checksum_matches(&tarball, &checksum).map_err(|error| error.to_string())? {
        return Err("the download doesn’t match its checksum, so it was thrown away".into());
    }
    let new = install.new();
    std::fs::create_dir_all(&new).map_err(|error| error.to_string())?;
    let untarred = crate::child::command("tar")
        .arg("-xJf")
        .arg(&tarball)
        .arg("-C")
        .arg(&new)
        .args(["--strip-components", "1"])
        .status()
        .map_err(|error| format!("tar didn’t run: {error}"))?;
    if !untarred.success() || !is_build(&new) {
        return Err(format!(
            "the download isn’t a {} build",
            env!("PRODUCT_NAME")
        ));
    }
    let need = std::fs::read_to_string(new.join("glibc")).unwrap_or_default();
    let need = need.trim();
    match glibc {
        Some(have) if glibc_runs(need, have) => {}
        Some(have) => {
            return Err(format!(
                "{} {} needs the GNU C library (glibc) {need} or later; this system has {have}",
                env!("PRODUCT_NAME"),
                release.version
            ));
        }
        None => {
            return Err(format!(
                "it needs the GNU C library (glibc) {need} or later, and this system has none"
            ));
        }
    }
    std::fs::write(new.join(STAGED), &release.version).map_err(|error| error.to_string())
}

pub fn swap(install: &Install) -> Result<(), String> {
    let (app, new, old) = (install.app(), install.new(), install.old());
    if install.staged().is_none() {
        return Err("no update is staged".into());
    }
    _ = std::fs::remove_dir_all(&old);
    let moved = app.exists();
    if moved {
        std::fs::rename(&app, &old)
            .map_err(|error| format!("the install didn’t move aside: {error}"))?;
    }
    if let Err(error) = std::fs::rename(&new, &app) {
        if moved {
            _ = std::fs::rename(&old, &app);
        }
        return Err(format!("the update didn’t move in: {error}"));
    }
    _ = std::fs::remove_file(app.join(STAGED));
    refresh_launcher(install);
    Ok(())
}

fn refresh_launcher(install: &Install) {
    let app = install.app();
    let (desktop, icon) = (install.desktop(), install.icon());
    if desktop.exists()
        && let Ok(entry) = std::fs::read_to_string(app.join(format!("{ID}.desktop")))
    {
        let exec = concat!("Exec=", env!("PRODUCT_NAME"));
        let command = install.bin.join(env!("PRODUCT_NAME"));
        let entry: String = entry
            .lines()
            .map(|line| match line.strip_prefix(exec) {
                Some(rest) => format!("Exec=\"{}\"{rest}\n", command.display()),
                None => format!("{line}\n"),
            })
            .collect();
        _ = std::fs::write(&desktop, entry);
    }
    if icon.exists() {
        _ = std::fs::copy(app.join(format!("{ID}.svg")), &icon);
    }
}

const RELAUNCH: &str = r#"lock=$1; shift; i=0
while [ -L "$lock" ] && [ $i -lt 300 ]; do sleep 0.1; i=$((i + 1)); done
exec "$@""#;

#[cfg(unix)]
pub fn relaunch(install: &Install, lock: &Path) -> io::Result<()> {
    use std::os::unix::process::CommandExt;
    crate::child::command("/bin/sh")
        .args(["-c", RELAUNCH, "sh"])
        .arg(lock)
        .arg(install.chrome())
        .stdin(std::process::Stdio::null())
        .process_group(0)
        .spawn()
        .map(drop)
}

#[cfg(test)]
mod tests;
