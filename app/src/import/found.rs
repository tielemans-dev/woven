use super::extensions::Extension;
use super::read::Kind;
use crate::link_rules::Condition;
use crate::theme::Theme;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum FromProfile {
    Default,
    Custom(String),
}

impl FromProfile {
    pub fn of(dir: &str) -> FromProfile {
        match dir {
            "Default" | "" => FromProfile::Default,
            dir => FromProfile::Custom(dir.into()),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tab {
    pub url: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Tab(Tab),
    Folder { name: String, children: Vec<Node> },
    Split(Split),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Split {
    pub tabs: Vec<Tab>,
    pub name: String,
    pub icon: String,
    pub stacked: bool,
}

pub const SPLIT_TABS: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpaceFrom {
    Sidebar,
    Bookmarks,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Space {
    pub from: SpaceFrom,
    pub name: String,
    pub profile: FromProfile,
    pub icon: String,
    pub theme: Option<Theme>,
    pub pinned: Vec<Node>,
    pub today: Vec<Tab>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    pub url: String,
    pub title: String,
    pub last_visit: i64,
    pub visits: u32,
    pub typed: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Address {
    pub fields: Vec<Field>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub kind: i32,
    pub value: String,
    pub status: i32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub spaces: Vec<Space>,
    pub favorites: Vec<(FromProfile, Vec<Tab>)>,
    pub history: Vec<(FromProfile, Vec<Page>)>,
    pub extensions: Vec<Extension>,
    pub addresses: Vec<(FromProfile, Vec<Address>)>,
    pub link_rules: Vec<LinkRule>,
    pub link_otherwise: Option<Destination>,
    pub profiles: Vec<(String, String)>,
    pub left_out: Vec<LeftOut>,
    pub note: Option<Note>,
    pub failed: Vec<Failed>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Failed {
    pub profile: Option<String>,
    pub kind: Kind,
    pub error: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub said: &'static str,
    pub action: Option<Action>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    ChooseFile,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LeftOut {
    pub item: Item,
    pub count: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Item {
    pub one: &'static str,
    pub many: &'static str,
}

pub const LIVE_FOLDER: Item = Item {
    one: "a live folder",
    many: "live folders",
};
pub const FOUR_TAB_SPLIT: Item = Item {
    one: "a four-tab split",
    many: "four-tab splits",
};
pub const SEPARATE_CONTAINER: Item = Item {
    one: "a tab in a separate container",
    many: "tabs in separate containers",
};
pub const SPACE_ICON: Item = Item {
    one: "a Space icon",
    many: "Space icons",
};
pub const TAB_GROUP: Item = Item {
    one: "a tab group",
    many: "tab groups",
};
pub const NOT_WEB_PAGE: Item = Item {
    one: "a tab that isn't a web page",
    many: "tabs that aren't web pages",
};

impl Found {
    pub fn leave_out(&mut self, item: Item, count: usize) {
        if count == 0 {
            return;
        }
        match self.left_out.iter_mut().find(|each| each.item == item) {
            Some(each) => each.count += count,
            None => self.left_out.push(LeftOut { item, count }),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LinkRule {
    pub condition: Condition,
    pub text: String,
    pub to: Destination,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Destination {
    Space(usize),
    Front,
    Little,
}

pub fn quiet(url: &str) -> bool {
    let url = url.trim().to_ascii_lowercase();
    let page = match url.split_once("://") {
        Some((_, page)) => page.trim_end_matches('/'),
        None => url.as_str(),
    };
    matches!(
        page,
        "" | "about:blank"
            | "about:newtab"
            | "about:home"
            | "about:privatebrowsing"
            | "newtab"
            | "new-tab-page"
    )
}

pub fn opens_here(url: &str) -> bool {
    !url.chars().any(char::is_control)
        && url.split_once(':').is_some_and(|(scheme, _)| {
            matches!(
                scheme.to_ascii_lowercase().as_str(),
                "http" | "https" | "file"
            )
        })
}
