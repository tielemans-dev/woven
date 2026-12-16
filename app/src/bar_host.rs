use super::*;

pub(crate) struct Bar;

impl Bar {
    pub(crate) fn suggest(&self, site: Option<&str>, text: &str, complete: bool) {
        _ = bc_safe::window_suggest(front().0, site, text, complete);
    }

    pub(crate) fn typed_url(&self, text: &str) -> Option<String> {
        bc_safe::typed_url(front().0, text)
    }

    pub(crate) fn search_url(&self, site: Option<&str>, text: &str) -> Option<String> {
        bc_safe::search_url_for_site(front().0, site, text)
    }

    pub(crate) fn open_tab(&self, url: &str, typed: &str, behind: bool) {
        match behind {
            true => _ = open_typed(front().0, url, typed, true),
            false => open_tab_typed(front().0, url, typed),
        }
    }

    pub(crate) fn navigate(&self, tab: u64, url: &str, typed: &str) -> bool {
        bc_safe::tab_navigate_typed(tab, url, typed).is_some()
    }

    pub(crate) fn run_task_at_rest(
        &self,
        agent: &str,
        asked: &str,
        tier: browser::agents::tier::Tier,
        model: Option<String>,
        effort: Option<&'static str>,
        files: browser::agents::files::Picked,
        tabs: browser::agents::task::handed::Picked,
        pictures: Vec<browser::agents::picture::Picture>,
        cx: &mut App,
    ) {
        let agent = agent.to_string();
        start_thread(
            &agent,
            asked,
            (tier, model, effort, files, tabs, pictures),
            cx,
        );
    }
}

pub(crate) fn front_space(cx: &App) -> u64 {
    let space = WINDOWS.with_borrow(|windows| windows.first().map(|w| w.shell.clone()));
    (space.and_then(|shell| shell.upgrade())).map_or(0, |shell| shell.read(cx).space())
}

fn start_thread(
    agent: &str,
    asked: &str,
    (tier, model, effort, files, tabs, pictures): (
        browser::agents::tier::Tier,
        Option<String>,
        Option<&'static str>,
        browser::agents::files::Picked,
        browser::agents::task::handed::Picked,
        Vec<browser::agents::picture::Picture>,
    ),
    cx: &mut App,
) {
    let home = front_space(cx);
    let (asked, agent) = (asked.to_string(), agent.to_string());
    agents_core::update(move |agents, cx| {
        let cli = browser::agents::runner::Cli::from_id(&agent);
        let road = match cli {
            Some(cli) => Some(cli.into()),
            None => agents.loop_road(&agent, model.as_deref()),
        };
        let Some(road) = road else {
            return;
        };
        let start = browser::agents::task::Start {
            tier,
            model: model.clone(),
            effort: effort.map(String::from),
            speed: None,
            pages: files.pages.clone(),
            files: browser::agents::files::Picked {
                pages: Vec::new(),
                ..files.clone()
            },
            tabs: tabs.clone(),
            pictures: pictures.clone(),
        };
        let started = agents.start_task(road, &asked, None, home, start, cx);
        if let (Some(cli), true) = (cli, started.is_some()) {
            agents.remember_start(home, cli, tier, model, effort);
        }
    });
}
