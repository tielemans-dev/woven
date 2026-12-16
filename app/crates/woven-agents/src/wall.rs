use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::runner::Cli;

pub mod launch;
pub mod leftovers;
pub mod listener;
pub mod rules;
#[cfg(target_os = "macos")]
#[path = "../../../platform/mac/wall_walk.rs"]
pub mod walk_mac;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unavailable {
    NotBuilt,
    NoSandbox,
}

pub fn available() -> Result<(), Unavailable> {
    if cfg!(windows) {
        return Err(Unavailable::NoSandbox);
    }
    match launch::launcher().is_some_and(|launcher| {
        std::fs::symlink_metadata(launcher).is_ok_and(|meta| {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                meta.is_file() && meta.permissions().mode() & 0o111 != 0
            }
            #[cfg(not(unix))]
            meta.is_file()
        })
    }) {
        true => Ok(()),
        false => Err(Unavailable::NotBuilt),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Runs {
    Boxed,
    Unboxed,
    Not,
}

pub fn runs(cli: Cli, available: Result<(), Unavailable>) -> Runs {
    match (cli, available) {
        (Cli::Agy, _) => Runs::Unboxed,
        (Cli::Claude, Ok(())) => Runs::Boxed,
        (Cli::Claude, Err(Unavailable::NoSandbox)) => Runs::Unboxed,
        (Cli::Claude, Err(Unavailable::NotBuilt)) => Runs::Not,
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct Granted {
    root: PathBuf,
    identity: Identity,
}

impl std::fmt::Debug for Granted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Granted").finish_non_exhaustive()
    }
}

impl Granted {
    pub fn picked(resolved: PathBuf) -> Result<Granted, Refusal> {
        let identity = Identity::of(&resolved).ok_or(Refusal::Gone)?;
        Ok(Granted {
            root: resolved,
            identity,
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn file_id(&self) -> [u64; 2] {
        [self.identity.device, self.identity.inode]
    }

    pub fn still_picked(&self) -> bool {
        Identity::of(&self.root) == Some(self.identity)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Identity {
    device: u64,
    inode: u64,
}

impl Identity {
    pub fn of(path: &Path) -> Option<Identity> {
        let found = std::fs::symlink_metadata(path).ok()?;
        if !found.file_type().is_dir() {
            return None;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            Some(Identity {
                device: found.dev(),
                inode: found.ino(),
            })
        }
        #[cfg(not(unix))]
        Some(Identity {
            device: 0,
            inode: 0,
        })
    }
}

pub struct WallFor<'a> {
    pub cli: Cli,
    pub task_dir: &'a Path,
    pub config: &'a Path,
    pub program: &'a Path,
    pub data: &'a Path,
    pub home: &'a Path,
    pub socket: &'a Path,
    pub bridge: Option<&'a Path>,
    pub places: &'a Path,
    pub cli_home: &'a Path,
    pub claude_config: Option<&'a Path>,
    pub keeps: bool,
    pub sign_in: bool,
}

pub fn cli_home(cli: Cli) -> (PathBuf, Option<PathBuf>) {
    match cli {
        Cli::Agy => (super::clients::home().join(".gemini"), None),
        Cli::Claude => {
            let home = claude_home();
            (home.clone(), Some(home.join(".claude.json")))
        }
    }
}

pub fn claude_home() -> PathBuf {
    #[cfg(any(test, feature = "test-support"))]
    return std::env::temp_dir().join(format!("ilo-claude-home-{}", std::process::id()));
    #[cfg(not(any(test, feature = "test-support")))]
    claude_home_in(std::path::Path::new(&crate::profile_dir()))
}

fn claude_home_in(profile: &std::path::Path) -> PathBuf {
    profile.join("Assistants").join("Claude")
}

pub fn claude_sets() -> Vec<(&'static str, PathBuf)> {
    vec![(super::runner::CLAUDE_CONFIG_DIR, claude_home())]
}

pub fn bridge() -> Option<PathBuf> {
    let program = std::env::current_exe().ok()?;
    Some(program.with_file_name(super::bridge::NAME))
}

pub fn ilo_reads(task: &WallFor) -> [PathBuf; 3] {
    [
        task.task_dir.to_path_buf(),
        task.config.to_path_buf(),
        task.config.with_extension("md"),
    ]
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WallRefused {
    Unavailable(Unavailable),
    Failed(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    Gone,
}

pub struct Wall {
    started: SystemTime,
    launcher: Option<launch::Launcher>,
    program: Option<PathBuf>,
    tmp: Option<PathBuf>,
    place: Option<std::sync::Arc<leftovers::Place>>,
    listener: Option<listener::Listener>,
    project: Option<PathBuf>,
}

impl std::fmt::Debug for Wall {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Wall").finish_non_exhaustive()
    }
}

impl Wall {
    pub fn started(&self) -> SystemTime {
        self.started
    }

    pub fn tmp(&self) -> Option<&Path> {
        self.tmp.as_deref()
    }

    pub fn port(&self) -> Option<u16> {
        self.listener.as_ref().map(listener::Listener::port)
    }

    pub fn project(&self) -> Option<&Path> {
        self.project.as_deref()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn for_test(tmp: Option<PathBuf>) -> Wall {
        Wall {
            started: SystemTime::now(),
            launcher: None,
            program: None,
            tmp,
            place: None,
            listener: None,
            project: None,
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn for_test_keeping(project: PathBuf) -> Wall {
        Wall {
            project: Some(project),
            ..Wall::for_test(None)
        }
    }

    #[cfg(all(any(test, feature = "test-support"), unix, not(target_os = "macos")))]
    pub fn for_test_launching(launcher: PathBuf) -> Wall {
        Wall {
            launcher: Some(launch::Launcher::for_test(launcher)),
            ..Wall::for_test(None)
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn for_test_listening(cli: crate::runner::Cli) -> Wall {
        let mut wall = Wall::for_test(None);
        wall.listener = Some(listener::Listener::start(cli).unwrap());
        wall
    }
}

impl Granted {
    #[cfg(any(test, feature = "test-support"))]
    pub fn for_test() -> Granted {
        Granted {
            root: PathBuf::from("/nonexistent/folder"),
            identity: Identity::of(Path::new("/")).expect("the root is a folder"),
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn at_for_test(root: PathBuf) -> Granted {
        Granted {
            identity: Identity::of(&root).expect("a folder"),
            root,
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn named_for_test(name: &str) -> Granted {
        Granted {
            root: Path::new("/nonexistent").join(name),
            ..Granted::for_test()
        }
    }
}

pub fn put_up(task: &WallFor) -> Result<Wall, WallRefused> {
    available().map_err(WallRefused::Unavailable)?;
    build(task)
}

const NO_TOOLS: &str = "no-tools";

pub fn without_tools(cli: Cli, program: &Path, folder: &Path) -> Result<Wall, WallRefused> {
    let (cli_home, claude_config) = cli_home(cli);
    let none = folder.join(NO_TOOLS);
    put_up(&WallFor {
        cli,
        task_dir: folder,
        config: &none,
        program,
        data: folder,
        home: &super::clients::home(),
        socket: &none,
        bridge: None,
        places: folder,
        cli_home: &cli_home,
        claude_config: claude_config.as_deref(),
        keeps: false,
        sign_in: false,
    })
}

pub const OPENER: &str = "BROWSER";

pub fn for_sign_in(cli: Cli, program: &Path, folder: &Path) -> Result<Wall, WallRefused> {
    let (cli_home, claude_config) = cli_home(cli);
    let none = folder.join(NO_TOOLS);
    put_up(&WallFor {
        cli,
        task_dir: folder,
        config: &none,
        program,
        data: folder,
        home: &super::clients::home(),
        socket: &none,
        bridge: None,
        places: folder,
        cli_home: &cli_home,
        claude_config: claude_config.as_deref(),
        keeps: false,
        sign_in: true,
    })
}

const SIGN_IN_LINK: &str = "the assistant's sign-in is a link";
const NO_HOME: &str = "the assistant's home couldn't be made";
const NO_PROGRAM: &str = "the assistant's program couldn't be resolved";
const NO_BRIDGE: &str = "ilo's bridge isn't beside its program";
const NO_PLACE: &str = "the task's place couldn't be made";
const NO_LISTENER: &str = "the task's listener couldn't be started";
const NOT_RESOLVED: &str = "a path the rules name couldn't be resolved";
const NO_PROJECT: &str = "the run's folder has no name its assistant keeps conversations by";
const NO_RULES: &str = "the assistant has no box";

fn build(task: &WallFor) -> Result<Wall, WallRefused> {
    let failed = |sentence: &str| WallRefused::Failed(sentence.into());
    if !rules::WALLED.contains(&task.cli) {
        return Err(failed(NO_RULES));
    }
    if task.cli == Cli::Claude {
        let mut folder = std::fs::DirBuilder::new();
        folder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut folder, 0o700);
        folder.create(task.cli_home).map_err(|_| failed(NO_HOME))?;
    }
    for name in rules::sign_in(task.cli) {
        let meta = std::fs::symlink_metadata(task.cli_home.join(name));
        if meta.is_ok_and(|meta| meta.file_type().is_symlink()) {
            return Err(failed(SIGN_IN_LINK));
        }
    }
    let program = std::fs::canonicalize(task.program).map_err(|_| failed(NO_PROGRAM))?;
    let program_dir = program.parent().ok_or_else(|| failed(NO_PROGRAM))?;
    let resolve = |path: &Path| rules::resolved(path).map_err(|_| failed(NOT_RESOLVED));
    let (cli_home, data, home) = (
        resolve(task.cli_home)?,
        resolve(task.data)?,
        resolve(task.home)?,
    );
    let kept_out = [cli_home.as_path(), data.as_path()];
    let program_named = match program_folder_whole(program_dir, &home, &kept_out) {
        true => rules::Program::Folder(program_dir),
        false => rules::Program::File(&program),
    };
    let bridge = match task.bridge {
        Some(bridge) => (bridge.is_absolute())
            .then(|| std::fs::canonicalize(bridge).ok())
            .flatten()
            .filter(|bridge| bridge.is_file())
            .ok_or_else(|| failed(NO_BRIDGE))?,
        None => task.task_dir.join(NO_TOOLS),
    };
    let project = match (task.keeps, task.cli) {
        (false, _) => None,
        (true, Cli::Agy) => return Err(failed(NO_RULES)),
        (true, Cli::Claude) => {
            let dir = resolve(task.task_dir)?;
            let name = super::kept::project_name(&dir).ok_or_else(|| failed(NO_PROJECT))?;
            Some(resolve(&cli_home.join(rules::PROJECTS_NAME))?.join(name))
        }
    };
    #[cfg(target_os = "macos")]
    let developer = rules::developer::developer(Path::new("/"), 0, &home);
    #[cfg(not(target_os = "macos"))]
    let developer: Option<PathBuf> = None;
    let place = leftovers::Place::make(task.places).map_err(|_| failed(NO_PLACE))?;
    let walled: Result<(Wall, listener::Listener), WallRefused> = (|| {
        let listener = listener::Listener::start(task.cli).map_err(|_| failed(NO_LISTENER))?;
        let paths = rules::Paths {
            task_dir: task.task_dir,
            config: task.config,
            tmp: place.tmp(),
            socket: task.socket,
            program: program_named,
            bridge: &bridge,
            cli_home: task.cli_home,
            claude_config: task.claude_config,
            project: project.as_deref(),
            developer: developer.as_deref(),
        };
        let rules = rules::rules(
            task.cli,
            listener.port(),
            &paths,
            place.mark(),
            task.sign_in,
        )
        .map_err(|why| match rules::says_why(&why.to_string()) {
            true => failed(&why.to_string()),
            false => failed(NOT_RESOLVED),
        })?;
        let mut kept = super::runner::kept(task.cli);
        if task.sign_in {
            kept.push(OPENER);
        }
        let wall = Wall::inside(&rules, &kept)?.starting(program.clone());
        Ok((wall, listener))
    })();
    match walled {
        Ok((mut wall, listener)) => {
            wall.listener = Some(listener);
            wall.project = project;
            Ok(wall.in_place(std::sync::Arc::new(place)))
        }
        Err(refused) => {
            place.discard();
            Err(refused)
        }
    }
}

pub fn program_folder_whole(dir: &Path, home: &Path, kept_out: &[&Path]) -> bool {
    if (kept_out.iter())
        .chain([&home])
        .any(|kept| kept.starts_with(dir))
    {
        return false;
    }
    let Ok(inside) = dir.strip_prefix(home) else {
        return true;
    };
    let mut names = inside
        .components()
        .map(|name| name.as_os_str().to_string_lossy());
    match (names.next(), names.next()) {
        (Some(first), _) if first == "bin" => true,
        (Some(first), Some(_)) => first.starts_with('.'),
        _ => false,
    }
}

#[cfg(test)]
mod tests;
