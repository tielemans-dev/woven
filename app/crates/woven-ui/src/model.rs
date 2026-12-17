use std::collections::HashMap;
use std::sync::Arc;

pub use woven_agents::TabInfo;
pub use woven_agents::tier::Tier;
pub use woven_state::archive::Archived;

pub use crate::edge_sense::{Edge, Slimming};
pub use crate::tokens::SurfaceStyle;

pub const PINNED_GRID: usize = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum AgentState {
    #[default]
    Idle,
    Working,
    Waiting,
    Handoff,
}

impl AgentState {
    pub fn needs_you(self) -> bool {
        matches!(self, AgentState::Waiting | AgentState::Handoff)
    }

    pub fn amber(self) -> bool {
        self == AgentState::Handoff
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    pub line: Arc<str>,
    pub lift: Tier,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Handover {
    pub tab: u64,
    pub line: Arc<str>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ActivityEntry {
    pub agent: Arc<str>,
    pub action: Arc<str>,
    pub site: Arc<str>,
    pub refused: Arc<str>,
    pub when: Arc<str>,
}

impl ActivityEntry {
    pub fn refused(&self) -> bool {
        !self.refused.is_empty()
    }

    pub fn line(&self) -> String {
        let said = match self.site.is_empty() {
            true => self.action.to_string(),
            false => format!("{} · {}", self.action, self.site),
        };
        match self.refused() {
            true => format!("{said} — refused"),
            false => said,
        }
    }

    pub fn matches(&self, query: &str) -> bool {
        let haystack = format!(
            "{} {} {} {}",
            self.agent, self.action, self.site, self.refused
        )
        .to_lowercase();
        let query = query.to_lowercase();
        query.split_whitespace().all(|word| haystack.contains(word))
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AgentSummary {
    pub created: Option<std::time::SystemTime>,
    pub updated: Option<std::time::SystemTime>,
    pub origin: Arc<str>,
    pub unread: bool,
    pub pinned: bool,
    pub editable: bool,
    pub id: Arc<str>,
    pub name: Arc<str>,
    pub title: Arc<str>,
    pub running: Option<u64>,
    pub state: AgentState,
    pub doing: Arc<str>,
    pub tab: Option<u64>,
    pub site: Arc<str>,
    pub ask: Option<Ask>,
    pub awaiting_reply: bool,
    pub handover: Option<Handover>,
    pub log: Vec<ActivityEntry>,
}

impl AgentSummary {
    pub fn new(id: &str, name: &str, state: AgentState) -> Self {
        AgentSummary {
            id: id.into(),
            name: name.into(),
            state,
            ..Default::default()
        }
    }

    pub fn shown_tab(&self) -> Option<u64> {
        (self.handover.as_ref().map(|handover| handover.tab)).or(self.tab)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WindowSummary {
    pub id: u64,
    pub space: Arc<str>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpaceSummary {
    pub id: u64,
    pub name: Arc<str>,
    pub profile: Arc<str>,
    pub tab_count: usize,
}

impl SpaceSummary {
    pub fn named(id: u64, name: &str) -> Self {
        SpaceSummary {
            id,
            name: name.into(),
            ..Default::default()
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SiteGrant {
    pub site: Arc<str>,
    pub agent: Arc<str>,
    pub name: Arc<str>,
    pub never: bool,
}

impl SiteGrant {
    pub fn cue(&self) -> String {
        match self.never {
            true => format!("{} · Never", self.name),
            false => format!("{} · Always allowed", self.name),
        }
    }

    pub fn action(&self) -> &'static str {
        match self.never {
            true => "Remove",
            false => "Revoke",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SecurityVerdict {
    #[default]
    Internal,
    Secure,
    NotSecure,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Call {
    pub microphone: bool,
    pub camera: bool,
    pub muted: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Matches {
    pub at: usize,
    pub of: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SiteValue {
    #[default]
    Ask,
    Allowed,
    Blocked,
}

impl SiteValue {
    pub fn label(self) -> &'static str {
        match self {
            SiteValue::Ask => "Ask",
            SiteValue::Allowed => "Allowed",
            SiteValue::Blocked => "Blocked",
        }
    }

    pub fn toggled(self) -> SiteValue {
        match self {
            SiteValue::Ask => SiteValue::Allowed,
            SiteValue::Allowed => SiteValue::Blocked,
            SiteValue::Blocked => SiteValue::Ask,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PageState {
    pub host: Arc<str>,
    pub path: Arc<str>,
    pub full_url: bool,
    pub security: SecurityVerdict,
    pub can_back: bool,
    pub can_forward: bool,
    pub zoom: u16,
    pub call: Option<Call>,
    pub matches: Option<Matches>,
    pub agents_blocked: bool,
    pub agents_sensitive: bool,
    pub extensions: Vec<Arc<str>>,
    pub pinned_extensions: Vec<Arc<str>>,
    pub cookies: Option<u32>,
    pub blocking: Option<(bool, Arc<str>)>,
    pub camera: SiteValue,
    pub notifications: SiteValue,
    pub popups: SiteValue,
    pub auto_picture_in_picture: Option<SiteValue>,
    pub picture_in_picture: Option<bool>,
    pub system_engine: Option<bool>,
    pub asking_quietly: bool,
    pub blocked_popups: usize,
    pub camera_embargoed: bool,
    pub notifications_embargoed: bool,
    pub edge: Option<Edge>,
}

impl PageState {
    pub fn address(&self) -> Arc<str> {
        match self.full_url && !self.path.is_empty() {
            true => format!("{}{}", self.host, self.path).into(),
            false => self.host.clone(),
        }
    }
}

impl Default for PageState {
    fn default() -> Self {
        PageState {
            host: "".into(),
            path: "".into(),
            full_url: false,
            security: SecurityVerdict::Internal,
            can_back: true,
            can_forward: true,
            zoom: 100,
            call: None,
            matches: None,
            agents_blocked: false,
            agents_sensitive: false,
            extensions: Vec::new(),
            pinned_extensions: Vec::new(),
            cookies: None,
            blocking: None,
            camera: SiteValue::Ask,
            notifications: SiteValue::Ask,
            popups: SiteValue::Ask,
            auto_picture_in_picture: None,
            picture_in_picture: None,
            system_engine: None,
            asking_quietly: false,
            blocked_popups: 0,
            camera_embargoed: false,
            notifications_embargoed: false,
            edge: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    Pdf,
    Image,
    Archive,
    Audio,
    Video,
    Document,
    App,
    Other,
}

impl FileKind {
    pub fn of(name: &str) -> FileKind {
        let extension = (name.rsplit_once('.'))
            .map(|(_, extension)| extension.to_ascii_lowercase())
            .unwrap_or_default();
        match extension.as_str() {
            "pdf" => FileKind::Pdf,
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "heic" | "svg" => FileKind::Image,
            "zip" | "gz" | "tgz" | "tar" | "7z" | "rar" | "xz" => FileKind::Archive,
            "mp3" | "wav" | "flac" | "m4a" | "ogg" => FileKind::Audio,
            "mp4" | "mov" | "mkv" | "webm" => FileKind::Video,
            "doc" | "docx" | "txt" | "md" | "csv" | "xlsx" | "pages" | "key" => FileKind::Document,
            "dmg" | "pkg" | "exe" | "msi" | "deb" | "appimage" => FileKind::App,
            _ => FileKind::Other,
        }
    }

    pub fn badge(self) -> &'static str {
        match self {
            FileKind::Pdf => "PDF",
            FileKind::Image => "IMG",
            FileKind::Archive => "ZIP",
            FileKind::Audio => "AUD",
            FileKind::Video => "VID",
            FileKind::Document => "DOC",
            FileKind::App => "APP",
            FileKind::Other => "FILE",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Download {
    pub id: u64,
    pub name: Arc<str>,
    pub progress: Option<f32>,
    pub received: u64,
    pub total: u64,
    pub removed: bool,
}

impl Download {
    pub fn kind(&self) -> FileKind {
        FileKind::of(&self.name)
    }

    pub fn active(&self) -> bool {
        self.progress.is_some()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MediaNotice {
    pub tab: u64,
    pub source: u64,
    pub message: &'static str,
    pub offer: Option<(&'static str, &'static str)>,
    pub close: &'static str,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Media {
    pub tab: u64,
    pub title: Arc<str>,
    pub playing: bool,
    pub controllable: bool,
    pub previous: bool,
    pub next: bool,
    pub float: bool,
    pub muted: bool,
    pub volume: Option<u8>,
    pub video: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Folder {
    pub id: u64,
    pub name: Arc<str>,
    pub tabs: Vec<u64>,
    pub open: bool,
}

#[derive(Clone, Debug)]
pub enum Favicon {
    Encoded(Arc<gpui::Image>),
    Decoded(Arc<gpui::RenderImage>),
}

impl Favicon {
    pub fn img(&self) -> gpui::Img {
        match self {
            Favicon::Encoded(image) => gpui::img(image.clone()),
            Favicon::Decoded(image) => gpui::img(image.clone()),
        }
    }
}

impl PartialEq for Favicon {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Favicon::Encoded(a), Favicon::Encoded(b)) => Arc::ptr_eq(a, b) || a.id == b.id,
            (Favicon::Decoded(a), Favicon::Decoded(b)) => Arc::ptr_eq(a, b) || a.id == b.id,
            _ => false,
        }
    }
}

pub const NEW_TAB: u64 = 0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub private: bool,
    pub horizontal: bool,
    pub sections: crate::settings::SectionOrder,
    pub hide_favorites: bool,
    pub hide_pins: bool,
    pub pins_closed: bool,
    pub personal_profile: u64,
    pub tab_groups: Vec<u64>,
    pub chosen: Vec<u64>,
    pub home_visible: bool,
    pub away_from_saved: Vec<u64>,
    pub new_tab_last: bool,
    pub hide_tasks: bool,
    pub task_order: crate::settings::TaskOrder,
    pub task_density: crate::settings::TaskDensity,
    pub space: Arc<str>,
    pub tabs: Vec<TabInfo>,
    pub favorites: Vec<u64>,
    pub splits: Vec<Vec<u64>>,
    pub mixed_splits: bool,
    pub favicons: HashMap<u64, Favicon>,
    pub selected: u64,
    pub keyed: Option<u64>,
    pub agents: Vec<AgentSummary>,
    pub space_id: u64,
    pub spaces: Vec<SpaceSummary>,
    pub windows: Vec<WindowSummary>,
    pub calling: Vec<u64>,
    pub folders: Vec<Folder>,
    pub page: PageState,
    pub downloads: Vec<Download>,
    pub media: Vec<Media>,
    pub media_notice: Option<MediaNotice>,
    pub tab_sound: HashMap<u64, bool>,
    pub archive: Vec<Archived>,
    pub surface: SurfaceStyle,
    pub tab_bar_color: Option<u32>,
    pub space_color: Option<u32>,
    pub window_corner: f32,
    pub slimming: Slimming,
    pub window_width: f32,
    pub window_buttons: bool,
}

impl Snapshot {
    pub fn highlighted(&self, tab: u64) -> bool {
        !self.home_visible && tab == self.selected && tab != NEW_TAB
    }

    pub fn pinned(&self) -> impl Iterator<Item = &TabInfo> {
        self.tabs.iter().filter(|tab| tab.pinned)
    }

    pub fn open(&self) -> impl Iterator<Item = &TabInfo> {
        self.tabs.iter().filter(|tab| !tab.pinned)
    }

    pub fn today(&self) -> impl Iterator<Item = &TabInfo> {
        let filed: Vec<u64> = (self.folders.iter())
            .flat_map(|folder| folder.tabs.iter().copied())
            .collect();
        self.open().filter(move |tab| !filed.contains(&tab.id))
    }

    pub fn in_folder<'a>(&'a self, folder: &'a Folder) -> impl Iterator<Item = &'a TabInfo> {
        (folder.tabs.iter()).filter_map(|id| self.tabs.iter().find(|tab| tab.id == *id))
    }

    pub fn is_favorite(&self, tab: u64) -> bool {
        self.favorites.contains(&tab)
    }

    pub fn anchors(&self) -> impl Iterator<Item = &TabInfo> {
        (self.favorites.iter()).filter_map(|id| self.tabs.iter().find(|tab| tab.id == *id))
    }

    pub fn space_pinned(&self) -> impl Iterator<Item = &TabInfo> {
        let filed: Vec<u64> = (self.folders.iter())
            .flat_map(|folder| folder.tabs.iter().copied())
            .collect();
        self.pinned()
            .filter(move |tab| !self.is_favorite(tab.id) && !filed.contains(&tab.id))
    }

    pub fn on_call(&self, tab: u64) -> bool {
        self.calling.contains(&tab)
    }

    pub fn can_split(&self, tab: u64) -> bool {
        self.selected != 0
            && self.selected != tab
            && tab != 0
            && self.split_of(tab).is_none()
            && !self.is_favorite(tab)
            && !self.is_favorite(self.selected)
            && self
                .split_of(self.selected)
                .is_none_or(|split| split.len() < woven_state::panes::capacity(self.mixed_splits))
    }

    pub fn split_of(&self, tab: u64) -> Option<&[u64]> {
        (self.splits.iter())
            .find(|split| split.len() > 1 && split.contains(&tab))
            .map(Vec::as_slice)
    }

    pub fn selected_tab(&self) -> Option<&TabInfo> {
        self.tabs.iter().find(|tab| tab.id == self.selected)
    }

    pub fn favicon(&self, tab: u64) -> Option<Favicon> {
        self.favicons.get(&tab).cloned()
    }

    pub fn page_shown(&self) -> bool {
        self.selected_tab().is_some_and(|tab| !tab.url.is_empty())
    }

    pub fn agent(&self, id: &str) -> Option<&AgentSummary> {
        self.agents.iter().find(|agent| agent.id.as_ref() == id)
    }

    pub fn monogram(&self) -> String {
        space_monogram(&self.space)
    }

    pub fn neighbours(&self) -> (Option<&SpaceSummary>, Option<&SpaceSummary>) {
        let Some(at) = self
            .spaces
            .iter()
            .position(|space| space.id == self.space_id)
        else {
            return (None, None);
        };
        let before = at.checked_sub(1).and_then(|at| self.spaces.get(at));
        (before, self.spaces.get(at + 1))
    }

    pub fn active_download(&self) -> Option<&Download> {
        self.downloads.iter().find(|download| download.active())
    }

    pub fn edge(&self) -> Edge {
        self.slimming.resolve(self.page.edge)
    }
}

pub fn monogram(title: &str) -> String {
    title
        .chars()
        .find(|c| c.is_alphanumeric())
        .map_or_else(|| "·".into(), |c| c.to_uppercase().collect())
}

pub fn space_monogram(name: &str) -> String {
    let mut words = name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty());
    let first = words.next();
    let second = words.next();
    let upper = |c: char| c.to_uppercase().collect::<String>();
    match (first, second) {
        (Some(first), Some(second)) => {
            (first.chars().next().map(upper).unwrap_or_default())
                + &(second.chars().next().map(upper).unwrap_or_default())
        }
        (Some(word), None) => {
            let mut chars = word.chars();
            let head = chars.next().map(upper).unwrap_or_default();
            let tail = chars.next().map(|c| c.to_lowercase().collect::<String>());
            head + &tail.unwrap_or_default()
        }
        _ => "·".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(id: u64, title: &str, url: &str, pinned: bool) -> TabInfo {
        TabInfo {
            id,
            title: title.into(),
            url: url.into(),
            pinned,
        }
    }

    #[test]
    fn pinned_tabs_and_today_tabs_split_by_pin_and_folder_and_keep_their_order() {
        let snapshot = Snapshot {
            tabs: vec![
                tab(1, "Mail", "https://mail.example", true),
                tab(2, "Docs", "https://docs.example", false),
                tab(3, "Chat", "https://chat.example", true),
                tab(4, "News", "https://news.example", false),
                tab(5, "Spec", "https://spec.example", false),
            ],
            folders: vec![Folder {
                id: 9,
                name: "Launch".into(),
                tabs: vec![5],
                open: true,
            }],
            ..Default::default()
        };
        let ids = |tabs: Vec<&TabInfo>| tabs.iter().map(|tab| tab.id).collect::<Vec<_>>();
        assert_eq!(ids(snapshot.pinned().collect()), [1, 3]);
        assert_eq!(ids(snapshot.open().collect()), [2, 4, 5]);
        assert_eq!(ids(snapshot.today().collect()), [2, 4]);
        assert_eq!(ids(snapshot.in_folder(&snapshot.folders[0]).collect()), [5]);
    }

    #[test]
    fn favorites_hold_the_grid_and_space_pins_stay_out_of_it() {
        let snapshot = Snapshot {
            tabs: (1..=9)
                .map(|id| tab(id, "Pinned", "https://example.com", true))
                .collect(),
            favorites: vec![3, 1, 5, 7, 9],
            ..Default::default()
        };
        let ids = |tabs: Vec<&TabInfo>| tabs.iter().map(|tab| tab.id).collect::<Vec<_>>();
        assert_eq!(
            ids(snapshot.anchors().collect()),
            [3, 1, 5, 7, 9],
            "a fifth Favorite stays a Favorite"
        );
        assert_eq!(ids(snapshot.space_pinned().collect()), [2, 4, 6, 8]);
        assert_eq!(snapshot.pinned().count(), 9);
        assert!(snapshot.is_favorite(9) && !snapshot.is_favorite(2));
        let plain = Snapshot {
            favorites: Vec::new(),
            ..snapshot
        };
        assert_eq!(plain.anchors().count(), 0, "pins alone never fill the grid");
        assert_eq!(plain.space_pinned().count(), 9);
    }

    #[test]
    fn a_split_tab_finds_its_partners_and_a_lone_pane_has_none() {
        let snapshot = Snapshot {
            splits: vec![vec![4, 6], vec![8]],
            ..Default::default()
        };
        assert_eq!(snapshot.split_of(6), Some(&[4, 6][..]));
        assert_eq!(snapshot.split_of(4), Some(&[4, 6][..]));
        assert_eq!(snapshot.split_of(8), None);
        assert_eq!(snapshot.split_of(5), None);
    }

    #[test]
    fn a_fourth_pane_is_offered_only_when_the_engine_can_place_it() {
        let mut snapshot = Snapshot {
            selected: 4,
            splits: vec![vec![4, 6, 8]],
            ..Default::default()
        };
        assert!(!snapshot.can_split(10));
        snapshot.mixed_splits = true;
        assert!(snapshot.can_split(10));
        assert!(!snapshot.can_split(6));
        snapshot.splits[0].push(10);
        assert!(!snapshot.can_split(12));
    }

    #[test]
    fn a_page_is_shown_only_when_the_selected_tab_has_a_url() {
        let mut snapshot = Snapshot {
            tabs: vec![
                tab(1, "New Tab", "", false),
                tab(2, "Docs", "https://d.example", false),
            ],
            selected: 1,
            ..Default::default()
        };
        assert!(!snapshot.page_shown());
        snapshot.selected = 2;
        assert!(snapshot.page_shown());
        snapshot.selected = 7;
        assert!(!snapshot.page_shown());
    }

    #[test]
    fn an_agent_is_found_by_its_id_and_only_a_handoff_is_amber() {
        let snapshot = Snapshot {
            agents: vec![
                AgentSummary::new("task-1", "Claude", AgentState::Working),
                AgentSummary::new("task-2", "Codex", AgentState::Handoff),
            ],
            ..Default::default()
        };
        assert_eq!(
            snapshot.agent("task-2").map(|agent| agent.name.as_ref()),
            Some("Codex")
        );
        assert_eq!(snapshot.agent("task-3"), None);
        let states = [
            AgentState::Idle,
            AgentState::Working,
            AgentState::Waiting,
            AgentState::Handoff,
        ];
        assert_eq!(
            states.map(AgentState::needs_you),
            [false, false, true, true]
        );
        assert_eq!(states.map(AgentState::amber), [false, false, false, true]);
    }

    #[test]
    fn a_monogram_is_the_first_letter_or_digit_uppercased() {
        assert_eq!(monogram("  github — pulls"), "G");
        assert_eq!(monogram("ßtraße"), "SS");
        assert_eq!(monogram("9to5"), "9");
        assert_eq!(monogram("—"), "·");
    }

    #[test]
    fn a_space_monogram_takes_two_letters_from_its_name() {
        assert_eq!(space_monogram("Nordic Bank"), "NB");
        assert_eq!(space_monogram("acme corp & co"), "AC");
        assert_eq!(space_monogram("Work"), "Wo");
        assert_eq!(space_monogram("x"), "X");
        assert_eq!(space_monogram("  — "), "·");
    }

    #[test]
    fn the_neighbours_are_the_spaces_on_either_side_without_wrapping() {
        let mut snapshot = Snapshot {
            spaces: vec![
                SpaceSummary::named(1, "Acme"),
                SpaceSummary::named(2, "Nordic Bank"),
                SpaceSummary::named(3, "Meridian"),
            ],
            space_id: 2,
            ..Default::default()
        };
        let names = |snapshot: &Snapshot| {
            let (before, after) = snapshot.neighbours();
            (
                before.map(|space| space.name.to_string()),
                after.map(|space| space.name.to_string()),
            )
        };
        assert_eq!(
            names(&snapshot),
            (Some("Acme".into()), Some("Meridian".into()))
        );
        snapshot.space_id = 1;
        assert_eq!(names(&snapshot), (None, Some("Nordic Bank".into())));
        snapshot.space_id = 3;
        assert_eq!(names(&snapshot), (Some("Nordic Bank".into()), None));
        snapshot.space_id = 8;
        assert_eq!(names(&snapshot), (None, None));
    }

    #[test]
    fn a_download_wears_the_badge_of_its_file_type() {
        let badge = |name: &str| FileKind::of(name).badge();
        assert_eq!(badge("Statement.PDF"), "PDF");
        assert_eq!(badge("photo.heic"), "IMG");
        assert_eq!(badge("source.tar.gz"), "ZIP");
        assert_eq!(badge("Woven.dmg"), "APP");
        assert_eq!(badge("README"), "FILE");
        let snapshot = Snapshot {
            downloads: vec![
                Download {
                    id: 1,
                    name: "a.pdf".into(),
                    progress: None,
                    ..Default::default()
                },
                Download {
                    id: 2,
                    name: "b.zip".into(),
                    progress: Some(0.4),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        assert_eq!(snapshot.active_download().map(|it| it.id), Some(2));
    }

    #[test]
    fn an_activity_entry_reads_as_one_line_and_filters_by_words() {
        let entry = ActivityEntry {
            agent: "Claude".into(),
            action: "click".into(),
            site: "shop.example".into(),
            refused: "".into(),
            when: "now".into(),
        };
        assert_eq!(entry.line(), "click · shop.example");
        assert!(entry.matches("CLAUDE shop"));
        assert!(!entry.matches("codex"));
        let refused = ActivityEntry {
            refused: "Look only".into(),
            ..entry
        };
        assert_eq!(refused.line(), "click · shop.example — refused");
    }

    #[test]
    fn the_edge_follows_the_page_unless_the_user_overrides_it() {
        let mut snapshot = Snapshot::default();
        assert_eq!(snapshot.edge(), Edge::Busy, "an unsensed page yields");
        snapshot.page.edge = Some(Edge::Clear);
        assert_eq!(snapshot.edge(), Edge::Clear);
        snapshot.slimming = Slimming::AlwaysBezel;
        assert_eq!(snapshot.edge(), Edge::Busy);
    }

    #[test]
    fn space_pinned_skips_favorites_and_folder_tabs() {
        let snapshot = Snapshot {
            tabs: vec![
                TabInfo {
                    id: 1,
                    title: "Fav".into(),
                    url: "https://fav.example".into(),
                    pinned: true,
                },
                TabInfo {
                    id: 2,
                    title: "Loose pin".into(),
                    url: "https://pin.example".into(),
                    pinned: true,
                },
                TabInfo {
                    id: 3,
                    title: "Folder pin".into(),
                    url: "https://folder.example".into(),
                    pinned: true,
                },
            ],
            favorites: vec![1],
            folders: vec![Folder {
                id: 10,
                name: "Reading".into(),
                tabs: vec![3],
                open: true,
            }],
            ..Default::default()
        };
        let ids: Vec<u64> = snapshot.space_pinned().map(|tab| tab.id).collect();
        assert_eq!(ids, vec![2]);
    }
}
