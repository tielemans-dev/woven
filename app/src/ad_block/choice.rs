use std::rc::Rc;

use gpui::{App, SharedString};

pub const SWITCH: &str = "--ad-block-engine";
pub const MARK: &str = "--ad-block-engine-by-app";
pub const DEFAULT_SWITCH: &str = "--ad-block-default";
pub const FILE: &str = "Ad Blocker";
pub const DEFAULT: Engine = Engine::Native;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Engine {
    UBlockOrigin,
    Native,
}

impl Engine {
    pub fn word(self) -> &'static str {
        match self {
            Engine::UBlockOrigin => "ublock",
            Engine::Native => "native",
        }
    }

    pub fn read(text: &str) -> Option<Engine> {
        match text.trim() {
            "ublock" => Some(Engine::UBlockOrigin),
            "native" => Some(Engine::Native),
            _ => None,
        }
    }
}

fn value<'a>(given: &'a [String], switch: &str) -> Option<&'a str> {
    let prefix = format!("{switch}=");
    (given.iter().rev()).find_map(|arg| arg.strip_prefix(prefix.as_str()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Launch {
    pub engine: Engine,
    pub default: Engine,
    pub by_app: bool,
}

impl Launch {
    pub fn new(given: &[String], chosen: Option<Engine>, prod: bool) -> Launch {
        let default = (!prod)
            .then(|| value(given, DEFAULT_SWITCH).and_then(Engine::read))
            .flatten()
            .unwrap_or(DEFAULT);
        let restarted = given.iter().any(|arg| arg == MARK);
        match value(given, SWITCH).filter(|_| !restarted) {
            Some(word) => Launch {
                engine: Engine::read(word).unwrap_or(Engine::UBlockOrigin),
                default,
                by_app: false,
            },
            None => Launch {
                engine: chosen.unwrap_or(default),
                default,
                by_app: true,
            },
        }
    }

    pub fn passes(&self, arg: &str) -> bool {
        let switch = arg
            .strip_prefix(SWITCH)
            .is_some_and(|rest| rest.starts_with('='));
        arg != MARK && !(self.by_app && switch)
    }

    pub fn switches(&self) -> Vec<String> {
        match self.by_app {
            true => vec![format!("{SWITCH}={}", self.engine.word()), MARK.into()],
            false => Vec::new(),
        }
    }

    pub fn offered(&self) -> bool {
        self.default == Engine::Native
    }
}

pub trait Host {
    fn save(&self, engine: Engine);
    fn restart(&self, cx: &mut App);
}

pub const RESTART: &str = crate::widevine::RESTART;

pub struct EngineRow {
    host: Rc<dyn Host>,
    launch: Launch,
    chosen: Engine,
}

impl EngineRow {
    pub fn new(host: Rc<dyn Host>, launch: Launch) -> Self {
        let chosen = launch.engine;
        Self {
            host,
            launch,
            chosen,
        }
    }

    pub fn shown(&self) -> bool {
        self.launch.offered()
    }

    pub fn title(&self) -> SharedString {
        "Block with uBlock Origin".into()
    }

    pub fn on(&self) -> bool {
        self.chosen == Engine::UBlockOrigin
    }

    pub fn detail(&self) -> SharedString {
        let detail = match (self.chosen == self.launch.engine, self.chosen) {
            (true, Engine::Native) => concat!(
                "The extension ",
                env!("PRODUCT_NAME"),
                " used before. It gets these lists and My filters, including new ones."
            ),
            (true, Engine::UBlockOrigin) => concat!(
                "Turned off, ",
                env!("PRODUCT_NAME"),
                "'s own blocker blocks again, with these lists and My filters."
            ),
            (false, Engine::UBlockOrigin) => {
                concat!(
                    "uBlock Origin blocks once ",
                    env!("PRODUCT_NAME"),
                    " restarts."
                )
            }
            (false, Engine::Native) => {
                concat!(
                    env!("PRODUCT_NAME"),
                    "'s own blocker blocks once it restarts."
                )
            }
        };
        detail.into()
    }

    pub fn restart_offered(&self) -> bool {
        self.chosen != self.launch.engine
    }

    pub fn set(&mut self, on: bool) {
        self.chosen = match on {
            true => Engine::UBlockOrigin,
            false => Engine::Native,
        };
        self.host.save(self.chosen);
    }

    pub fn restart(&self, cx: &mut App) {
        if self.restart_offered() {
            self.host.restart(cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui::{App, TestAppContext};

    use super::{DEFAULT, Engine, EngineRow, Host, Launch, MARK};

    fn args(args: &[&str]) -> Vec<String> {
        args.iter().map(|arg| arg.to_string()).collect()
    }

    #[test]
    fn the_users_choice_decides_unless_a_switch_was_given() {
        let launch = |given: &[&str], chosen| Launch::new(&args(given), chosen, false).engine;
        assert_eq!(
            launch(&[], None),
            DEFAULT,
            "no choice runs the build's default"
        );
        assert_eq!(launch(&[], Some(Engine::Native)), Engine::Native);
        assert_eq!(
            launch(&[], Some(Engine::UBlockOrigin)),
            Engine::UBlockOrigin
        );
        let check = ["--ad-block-engine=native"];
        assert_eq!(launch(&check, Some(Engine::UBlockOrigin)), Engine::Native);
        let twice = ["--ad-block-engine=native", "--ad-block-engine=ublock"];
        assert_eq!(
            launch(&twice, None),
            Engine::UBlockOrigin,
            "the last wins, as Chromium's"
        );
        let other = ["--ad-block-engine=brave"];
        assert_eq!(
            launch(&other, Some(Engine::Native)),
            Engine::UBlockOrigin,
            "as the core reads it"
        );
        let default = ["--ad-block-default=ublock"];
        assert_eq!(
            launch(&default, None),
            Engine::UBlockOrigin,
            "a check's default"
        );
        assert_eq!(launch(&default, Some(Engine::Native)), Engine::Native);
        let prod = Launch::new(&args(&default), None, true);
        assert_eq!(
            prod.default, DEFAULT,
            "a prod build reads no check's default"
        );
    }

    #[test]
    fn a_restart_decides_afresh_but_keeps_a_switch_a_check_gave() {
        let first = Launch::new(&[], Some(Engine::Native), false);
        assert_eq!(first.switches(), args(&["--ad-block-engine=native", MARK]));
        let restarted = args(&["--ad-block-engine=native", MARK, "--restore-last-session"]);
        let launch = Launch::new(&restarted, Some(Engine::UBlockOrigin), false);
        assert_eq!(launch.engine, Engine::UBlockOrigin);
        let passed: Vec<&String> = restarted.iter().filter(|arg| launch.passes(arg)).collect();
        assert_eq!(
            passed,
            vec!["--restore-last-session"],
            "the old switch and mark go"
        );
        assert_eq!(launch.switches(), args(&["--ad-block-engine=ublock", MARK]));

        let check = args(&["--ad-block-engine=native"]);
        let launch = Launch::new(&check, Some(Engine::UBlockOrigin), false);
        assert!(
            launch.switches().is_empty(),
            "the check's switch goes on as it was given"
        );
        assert!(check.iter().all(|arg| launch.passes(arg)));
        let restarted = args(&["--ad-block-engine=native", "--restore-last-session"]);
        let launch = Launch::new(&restarted, Some(Engine::UBlockOrigin), false);
        assert_eq!(
            launch.engine,
            Engine::Native,
            "after a restart, the check's still wins"
        );
        assert!(launch.passes("--ad-block-engines=native"));
    }

    #[test]
    fn the_file_holds_one_word_and_a_word_it_doesnt_know_is_no_choice() {
        for engine in [Engine::UBlockOrigin, Engine::Native] {
            assert_eq!(Engine::read(engine.word()), Some(engine));
            assert_eq!(Engine::read(&format!("{}\n", engine.word())), Some(engine));
        }
        assert_eq!(Engine::read("brave"), None);
        assert_eq!(Engine::read(""), None);
    }

    #[derive(Default)]
    struct Recorded {
        asked: RefCell<Vec<String>>,
    }

    impl Host for Recorded {
        fn save(&self, engine: Engine) {
            self.asked
                .borrow_mut()
                .push(format!("save {}", engine.word()));
        }

        fn restart(&self, _: &mut App) {
            self.asked.borrow_mut().push("restart".into());
        }
    }

    fn row(given: &[&str]) -> (Rc<Recorded>, EngineRow) {
        let host = Rc::new(Recorded::default());
        let launch = Launch::new(&args(given), None, false);
        (host.clone(), EngineRow::new(host, launch))
    }

    #[test]
    fn the_row_shows_only_once_the_default_is_the_browsers_own() {
        assert!(
            row(&[]).1.shown(),
            "the build's default is the browser's own"
        );
        assert!(
            row(&["--ad-block-engine=ublock"]).1.shown(),
            "a check's switch changes the launch, not the default"
        );
        assert!(
            !row(&["--ad-block-default=ublock"]).1.shown(),
            "a build whose default is uBlock Origin offers no engine"
        );
    }

    #[gpui::test]
    fn the_row_goes_back_to_the_extension_and_forward_again_each_with_its_restart(
        cx: &mut TestAppContext,
    ) {
        let (host, mut row) = row(&[]);
        assert!(
            !row.on() && !row.restart_offered(),
            "the browser's own blocks, nothing to restart"
        );
        cx.update(|cx| row.restart(cx));
        assert!(
            host.asked.borrow().is_empty(),
            "no restart is offered, so none is asked"
        );

        row.set(true);
        assert!(row.on() && row.restart_offered());
        assert!(row.detail().contains("uBlock Origin blocks once"));
        cx.update(|cx| row.restart(cx));
        assert_eq!(*host.asked.borrow(), ["save ublock", "restart"]);

        row.set(false);
        assert!(
            !row.restart_offered(),
            "the next launch runs what this one does"
        );
        cx.update(|cx| row.restart(cx));
        assert_eq!(
            *host.asked.borrow(),
            ["save ublock", "restart", "save native"]
        );

        let host = Rc::new(Recorded::default());
        let given = args(&[]);
        let launch = Launch::new(&given, Some(Engine::UBlockOrigin), false);
        let mut row = EngineRow::new(host.clone(), launch);
        assert!(row.shown() && row.on() && !row.restart_offered());
        row.set(false);
        assert!(row.detail().contains("own blocker blocks once it restarts"));
        cx.update(|cx| row.restart(cx));
        assert_eq!(*host.asked.borrow(), ["save native", "restart"]);
    }
}
