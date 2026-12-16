use std::collections::BTreeSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use url::Url;
use zeroize::Zeroizing;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Vault {
    OnePassword,
    Bitwarden,
}

impl Vault {
    pub const ALL: [Vault; 2] = [Vault::OnePassword, Vault::Bitwarden];

    pub fn key(self) -> &'static str {
        match self {
            Vault::OnePassword => "1password",
            Vault::Bitwarden => "bitwarden",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Vault::OnePassword => "1Password",
            Vault::Bitwarden => "Bitwarden",
        }
    }

    fn program(self) -> &'static str {
        match self {
            Vault::OnePassword => "op",
            Vault::Bitwarden => "bw",
        }
    }

    pub fn takes_unlock_password(self) -> bool {
        self == Vault::Bitwarden
    }
}

#[derive(Default)]
pub struct Vaults {
    on: BTreeSet<(Vault, String)>,
}

impl Vaults {
    pub fn read(saved: Option<&Value>) -> Self {
        let mut on = BTreeSet::new();
        for vault in Vault::ALL {
            let profiles = saved.and_then(|saved| saved.get(vault.key()));
            for profile in profiles.and_then(Value::as_array).into_iter().flatten() {
                if let Some(profile) = profile.as_str() {
                    on.insert((vault, profile.to_string()));
                }
            }
        }
        Vaults { on }
    }

    pub fn saved(&self) -> Value {
        let mut saved = serde_json::Map::new();
        for vault in Vault::ALL {
            let profiles: Vec<&str> = (self.on.iter())
                .filter(|(on, _)| *on == vault)
                .map(|(_, profile)| profile.as_str())
                .collect();
            if !profiles.is_empty() {
                saved.insert(vault.key().into(), json!(profiles));
            }
        }
        Value::Object(saved)
    }

    pub fn on(&self, profile: &str, vault: Vault) -> bool {
        self.on.contains(&(vault, profile.to_string()))
    }

    pub fn set(&mut self, profile: &str, vault: Vault, on: bool) -> bool {
        let key = (vault, profile.to_string());
        match on {
            true => self.on.insert(key),
            false => self.on.remove(&key),
        }
    }

    pub fn of(&self, profile: &str) -> Vec<Vault> {
        (Vault::ALL.into_iter())
            .filter(|vault| self.on(profile, *vault))
            .collect()
    }
}

pub struct Login {
    pub username: Zeroizing<String>,
    pub password: Zeroizing<String>,
}

impl Login {
    pub fn given(&self) -> Option<Zeroizing<String>> {
        let ok = !self.password.is_empty()
            && !self.username.contains('\n')
            && !self.password.contains('\n')
            && !self.username.contains('\0')
            && !self.password.contains('\0');
        ok.then(|| Zeroizing::new(format!("{}\n{}", *self.username, *self.password)))
    }
}

pub type Lookup = dyn Fn(&[Vault], &str, &str) -> Option<Login> + Send + Sync;

pub fn look_up(vaults: &[Vault], profile: &str, page: &str) -> Option<Login> {
    let page = Url::parse(page)
        .ok()
        .filter(|page| page.scheme() == "https")?;
    match vaults {
        [Vault::OnePassword] => one_password(&page),
        [Vault::Bitwarden] => bitwarden(profile, &page),
        _ => None,
    }
}

fn one_password(page: &Url) -> Option<Login> {
    let op = program(Vault::OnePassword)?;
    let listed = run(
        &op,
        &["item", "list", "--categories", "Login", "--format", "json"],
        &[],
    )?;
    let id = one_password_item(&Wiped::parse(&listed)?.0, page)?;
    let fields = "label=username,label=password";
    let item = run(
        &op,
        &[
            "item", "get", &id, "--fields", fields, "--reveal", "--format", "json",
        ],
        &[],
    )?;
    one_password_login(&Wiped::parse(&item)?.0)
}

fn bitwarden(profile: &str, page: &Url) -> Option<Login> {
    let bw = program(Vault::Bitwarden)?;
    let password = crate::vault_unlock::read(Vault::Bitwarden, profile)?;
    let unlocked = run(
        &bw,
        &["unlock", "--passwordenv", "WOVEN_BW_PASSWORD", "--raw"],
        &[("WOVEN_BW_PASSWORD", &password)],
    );
    drop(password);
    let session = unlocked.filter(|session| !session.trim().is_empty())?;
    let session = Zeroizing::new(session.trim().to_string());
    let origin = page.origin().ascii_serialization();
    let listed = run(
        &bw,
        &["list", "items", "--url", &origin],
        &[("BW_SESSION", &session)],
    );
    _ = run(&bw, &["lock"], &[("BW_SESSION", &session)]);
    bitwarden_login(&Wiped::parse(&listed?)?.0, page)
}

pub fn one_password_item(items: &Value, page: &Url) -> Option<String> {
    let mut found = (items.as_array()?.iter()).filter(|item| {
        let urls = item
            .get("urls")
            .and_then(Value::as_array)
            .into_iter()
            .flatten();
        (urls.filter_map(|url| url.get("href")?.as_str())).any(|href| same_origin(href, page))
    });
    let one = found.next()?;
    found
        .next()
        .is_none()
        .then(|| one.get("id")?.as_str().map(str::to_string))?
}

pub fn one_password_login(fields: &Value) -> Option<Login> {
    let field = |label: &str| {
        (fields.as_array()?.iter())
            .find(|field| field.get("label").and_then(Value::as_str) == Some(label))
            .and_then(|field| field.get("value")?.as_str())
            .map(|value| Zeroizing::new(value.to_string()))
    };
    let password = field("password").filter(|password| !password.is_empty())?;
    let username = field("username").unwrap_or_default();
    Some(Login { username, password })
}

pub fn bitwarden_login(items: &Value, page: &Url) -> Option<Login> {
    let mut found = (items.as_array()?.iter()).filter_map(|item| {
        let login = item.get("login")?;
        let uris = login
            .get("uris")
            .and_then(Value::as_array)
            .into_iter()
            .flatten();
        let exact =
            (uris.filter_map(|uri| uri.get("uri")?.as_str())).any(|uri| same_origin(uri, page));
        let password = login
            .get("password")?
            .as_str()
            .filter(|it| !it.is_empty())?;
        let username = login.get("username").and_then(Value::as_str).unwrap_or("");
        exact.then(|| Login {
            username: Zeroizing::new(username.to_string()),
            password: Zeroizing::new(password.to_string()),
        })
    });
    let one = found.next()?;
    found.next().is_none().then_some(one)
}

struct Wiped(Value);

impl Wiped {
    fn parse(text: &str) -> Option<Wiped> {
        serde_json::from_str(text).ok().map(Wiped)
    }
}

impl Drop for Wiped {
    fn drop(&mut self) {
        wipe(&mut self.0);
    }
}

fn wipe(value: &mut Value) {
    use zeroize::Zeroize;
    match value {
        Value::String(text) => text.zeroize(),
        Value::Array(items) => items.iter_mut().for_each(wipe),
        Value::Object(fields) => fields.values_mut().for_each(wipe),
        _ => {}
    }
}

fn same_origin(saved: &str, page: &Url) -> bool {
    Url::parse(saved)
        .is_ok_and(|saved| saved.scheme() == "https" && saved.origin() == page.origin())
}

const PLACES: &[&str] = &["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"];

fn program(vault: Vault) -> Option<PathBuf> {
    let name = vault.program();
    let path = std::env::var_os("PATH").unwrap_or_default();
    (std::env::split_paths(&path).chain(PLACES.iter().map(PathBuf::from)))
        .map(|dir| dir.join(name))
        .find(|file| file.is_file())
}

const WAIT: Duration = Duration::from_secs(60);

fn run(program: &Path, args: &[&str], env: &[(&str, &str)]) -> Option<Zeroizing<String>> {
    let mut command = crate::child::command(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    for (name, value) in env {
        command.env(name, value);
    }
    let mut child = command.spawn().ok()?;
    let mut stdout = child.stdout.take()?;
    let reading = std::thread::spawn(move || {
        let mut out = Zeroizing::new(Vec::new());
        _ = stdout.read_to_end(&mut out);
        out
    });
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if start.elapsed() < WAIT => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                _ = child.kill();
                _ = child.wait();
                break None;
            }
        }
    };
    let mut out = reading.join().ok()?;
    status.filter(|status| status.success())?;
    String::from_utf8(std::mem::take(&mut *out))
        .ok()
        .map(Zeroizing::new)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page() -> Url {
        Url::parse("https://app.example.com/login?next=%2F").unwrap()
    }

    fn bitwarden_item(uri: &str, username: &str, password: &str) -> Value {
        json!({ "type": 1, "name": "Example", "login": {
            "username": username, "password": password, "uris": [{ "match": null, "uri": uri }] } })
    }

    #[test]
    fn bitwarden_gives_the_one_login_for_the_exact_origin() {
        let items = json!([
            bitwarden_item("https://app.example.com/", "ada", "made-up-1"),
            bitwarden_item("https://example.com/", "bob", "made-up-2"),
            bitwarden_item("http://app.example.com/", "eve", "made-up-3"),
            bitwarden_item("https://app.example.com:8443/", "mal", "made-up-4"),
        ]);
        let login = bitwarden_login(&items, &page()).unwrap();
        assert_eq!(
            (login.username.as_str(), login.password.as_str()),
            ("ada", "made-up-1")
        );
    }

    #[test]
    fn bitwarden_with_several_logins_for_the_page_gives_none() {
        let items = json!([
            bitwarden_item("https://app.example.com/a", "ada", "made-up-1"),
            bitwarden_item("https://app.example.com/b", "bob", "made-up-2"),
        ]);
        assert!(bitwarden_login(&items, &page()).is_none());
    }

    #[test]
    fn bitwarden_without_a_password_gives_none() {
        let items = json!([bitwarden_item("https://app.example.com/", "ada", "")]);
        assert!(bitwarden_login(&items, &page()).is_none());
        assert!(bitwarden_login(&json!({ "not": "a list" }), &page()).is_none());
    }

    #[test]
    fn one_password_picks_the_one_item_by_origin() {
        let items = json!([
            { "id": "one", "urls": [{ "href": "https://app.example.com/sign-in", "primary": true }] },
            { "id": "two", "urls": [{ "href": "https://other.example.com/" }] },
            { "id": "three" },
        ]);
        assert_eq!(one_password_item(&items, &page()).as_deref(), Some("one"));
        let both = json!([
            { "id": "one", "urls": [{ "href": "https://app.example.com/" }] },
            { "id": "two", "urls": [{ "href": "https://app.example.com/other" }] },
        ]);
        assert_eq!(one_password_item(&both, &page()), None);
    }

    #[test]
    fn one_password_reads_the_username_and_password_fields() {
        let fields = json!([
            { "id": "username", "label": "username", "value": "ada" },
            { "id": "password", "label": "password", "value": "made-up-1" },
        ]);
        let login = one_password_login(&fields).unwrap();
        assert_eq!(
            (login.username.as_str(), login.password.as_str()),
            ("ada", "made-up-1")
        );
        let no_password = json!([{ "id": "username", "label": "username", "value": "ada" }]);
        assert!(one_password_login(&no_password).is_none());
    }

    #[test]
    fn a_login_the_core_couldnt_read_back_is_never_given() {
        let login = |username: &str, password: &str| Login {
            username: username.to_string().into(),
            password: password.to_string().into(),
        };
        assert_eq!(
            login("ada", "made-up-1").given().unwrap().as_str(),
            "ada\nmade-up-1"
        );
        assert_eq!(
            login("", "made-up-1").given().unwrap().as_str(),
            "\nmade-up-1"
        );
        assert!(login("ada", "").given().is_none());
        assert!(login("a\nda", "made-up-1").given().is_none());
        assert!(login("ada", "made\nup").given().is_none());
        assert!(login("ada", "made\0up").given().is_none());
    }

    #[test]
    fn only_https_pages_with_one_chosen_manager_are_looked_up() {
        assert!(look_up(&[Vault::Bitwarden], "Default", "http://app.example.com/").is_none());
        assert!(look_up(&[], "Default", "https://app.example.com/").is_none());
        assert!(look_up(&Vault::ALL, "Default", "https://app.example.com/").is_none());
    }

    #[test]
    fn the_password_managers_a_profile_turned_on_are_kept_and_off_by_default() {
        let mut vaults = Vaults::default();
        assert!(vaults.of("Default").is_empty());
        assert!(vaults.set("Default", Vault::Bitwarden, true));
        assert!(vaults.set("Work", Vault::OnePassword, true));
        assert!(!vaults.set("Work", Vault::OnePassword, true));
        let saved = vaults.saved();
        assert_eq!(
            saved,
            json!({ "1password": ["Work"], "bitwarden": ["Default"] })
        );
        let read = Vaults::read(Some(&saved));
        assert_eq!(read.of("Default"), [Vault::Bitwarden]);
        assert_eq!(read.of("Work"), [Vault::OnePassword]);
        assert!(Vaults::read(None).of("Default").is_empty());
    }

    #[test]
    fn a_tools_answer_is_wiped() {
        let mut answer = json!([{ "login": { "password": "made-up-1" } }]);
        wipe(&mut answer);
        let password = answer[0]["login"]["password"].as_str().unwrap();
        assert!(password.bytes().all(|byte| byte == 0) || password.is_empty());
    }
}
