use crate::PRODUCT;

pub const ACCESS: &str = "Access";

pub const NEVER_GETS: &str =
    "A thread never gets passwords or cookies, and sees your open tabs only as titles and sites.";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Tier {
    Look,
    #[default]
    Work,
    Full,
}

impl Tier {
    pub const ALL: [Tier; 3] = [Tier::Look, Tier::Work, Tier::Full];

    pub fn label(self) -> &'static str {
        match self {
            Tier::Look => "Look only",
            Tier::Work => "Work on pages",
            Tier::Full => "Full access",
        }
    }

    pub fn mode(self) -> &'static str {
        match self {
            Tier::Look => "Read only",
            Tier::Work => "Guard",
            Tier::Full => "Full access",
        }
    }

    pub fn cue(self) -> &'static str {
        match self {
            Tier::Look => "Inspect only",
            Tier::Work => "Default",
            Tier::Full => "Autonomous",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Tier::Look => "look",
            Tier::Work => "work",
            Tier::Full => "full",
        }
    }

    pub fn from_id(id: &str) -> Option<Tier> {
        Tier::ALL.into_iter().find(|tier| tier.id() == id)
    }

    pub fn lifting(self, why: Why) -> Option<Tier> {
        (Tier::ALL.into_iter()).find(|tier| *tier as usize > self as usize && tier.allows(why))
    }

    pub fn explained(self) -> &'static str {
        match self {
            Tier::Look => "Reads pages.",
            Tier::Work => "Also clicks, types and submits forms.",
            Tier::Full => "Also uses sensitive sites and proposes changes for your review.",
        }
    }

    pub fn up(self) -> Option<Tier> {
        match self {
            Tier::Look => Some(Tier::Work),
            Tier::Work => Some(Tier::Full),
            Tier::Full => None,
        }
    }

    pub fn allows(self, why: Why) -> bool {
        let row = ROWS.iter().find(|row| row.why == why).unwrap();
        row.allowed[self as usize]
    }

    pub fn promise(self) -> &'static str {
        match self {
            Tier::Look => "Opens pages and reads them, and does nothing on them.",
            Tier::Work => concat!(
                "Clicks, types and submits forms. ",
                env!("PRODUCT_NAME"),
                " stops at paying, ordering, sending messages as you and sensitive sites."
            ),
            Tier::Full => {
                "Includes sensitive sites. Review direct changes first. You finish recognized purchases, messages, deletions and permission changes yourself."
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Why {
    Act,
    Message,
    Permission,
    Order,
    Sensitive,
    Download,
    Discard,
    Request,
    Fenced,
    Never,
    SignIn,
    SignInSensitive,
    InUse,
    Folder,
}

impl Why {
    pub fn allows_site_grant(self) -> bool {
        matches!(self, Self::Act | Self::Download)
    }
}

struct Row {
    why: Why,
    allowed: [bool; 3],
    refused: &'static str,
}

const ROWS: [Row; 14] = [
    Row {
        why: Why::Act,
        allowed: [false, true, true],
        refused: "Changing a page isn't part of {level}.",
    },
    Row {
        why: Why::Message,
        allowed: [false, false, true],
        refused: "Sending a message as you isn't part of {level}.",
    },
    Row {
        why: Why::Permission,
        allowed: [false, false, true],
        refused: "Changing roles or permissions isn't part of {level}.",
    },
    Row {
        why: Why::Order,
        allowed: [false, false, true],
        refused: "Placing an order isn't part of {level}.",
    },
    Row {
        why: Why::Sensitive,
        allowed: [false, false, true],
        refused: "Using a sensitive site isn't part of {level}.",
    },
    Row {
        why: Why::Download,
        allowed: [false, true, true],
        refused: "Downloading a file isn't part of {level}.",
    },
    Row {
        why: Why::Discard,
        allowed: [false, false, true],
        refused: "Throwing away what you wrote isn't part of {level}.",
    },
    Row {
        why: Why::Request,
        allowed: [false, false, true],
        refused: "Sending changes to a site without its page isn't part of {level}.",
    },
    Row {
        why: Why::Fenced,
        allowed: [false, false, false],
        refused: "",
    },
    Row {
        why: Why::Never,
        allowed: [false, false, false],
        refused: "",
    },
    Row {
        why: Why::SignIn,
        allowed: [false, true, true],
        refused: "Signing in with your saved login isn't part of {level}.",
    },
    Row {
        why: Why::SignInSensitive,
        allowed: [false, false, true],
        refused: "Signing in to a sensitive site isn't part of {level}.",
    },
    Row {
        why: Why::InUse,
        allowed: [false, false, true],
        refused: "",
    },
    Row {
        why: Why::Folder,
        allowed: [false, true, true],
        refused: "Putting a tab in a folder isn't part of {level}.",
    },
];

pub const PROTECT: std::time::Duration = std::time::Duration::from_millis(500);

#[derive(Clone, Debug, PartialEq)]
pub struct Stop {
    pub agent: String,
    pub tab: u64,
    pub at: String,
    pub site: String,
    pub doing: String,
    pub kind: String,
    pub why: Why,
    pub tier: Tier,
    pub count: u32,
    pub appeared: std::time::Instant,
    pub after: usize,
    pub traced: usize,
    pub settled: bool,
    pub pays: bool,
}

impl Stop {
    pub fn same(&self, agent: &str, tab: u64, at: &str, why: Why, tier: Tier) -> bool {
        !self.settled
            && self.agent == agent
            && self.tab == tab
            && self.at == at
            && self.why == why
            && self.tier == tier
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pause {
    Order,
    Paying,
    Message,
    Download,
    Discard,
}

impl Pause {
    pub fn of(stop: &Stop) -> Option<Self> {
        match stop.why {
            Why::Order if stop.pays => Some(Self::Paying),
            Why::Order => Some(Self::Order),
            Why::Message => Some(Self::Message),
            Why::Download => Some(Self::Download),
            Why::Discard => Some(Self::Discard),
            _ => None,
        }
    }
}

pub fn why_line(why: Why, tier: Tier, site: &str) -> String {
    match why {
        Why::Fenced => format!("{site} is on your Off limits list."),
        Why::Never => format!("{site} is set to Never for this agent."),
        Why::InUse if site.is_empty() => IN_USE_NO_SITE.to_string(),
        Why::InUse => {
            format!(
                "{site} is using the camera or microphone, so this thread can only read the page."
            )
        }
        _ => {
            let row = ROWS.iter().find(|row| row.why == why).unwrap();
            row.refused.replace("{level}", tier.label())
        }
    }
}

const IN_USE_NO_SITE: &str =
    "This page is using the camera or microphone, so this thread can only read it.";

pub const IN_USE_TOLD: &str = "Not done: this page is using the camera or microphone, so at this \
     task's access you can only read it. Don't repeat the step or try another way to act on the \
     page; say what you were about to do and carry on with the rest.";

pub fn told(why: Why, tier: Tier, what: &str, site: &str) -> String {
    let what = capped(what, TOLD_MOST);
    match why {
        Why::Fenced => format!(
            "{PRODUCT} stopped this: {what}. {site} is off limits to agents, whatever a task's access. \
             Only the user can change that, in {PRODUCT}. Don't try another way to the same end."
        ),
        Why::Never => format!(
            "{PRODUCT} stopped this: {what}. The user set {site} to Never for this agent, whatever a \
             task's access. Only the user can change that, in {PRODUCT}. Don't try another way to the \
             same end."
        ),
        Why::InUse => IN_USE_TOLD.to_string(),
        _ => format!(
            "{PRODUCT} stopped this: {what}. It isn't part of this task's access ({}). Only the user can \
             change a task's access, in {PRODUCT}. Don't try another way to the same end; if they change \
             it, the same call will go through.",
            tier.label()
        ),
    }
}

pub fn changed_turn(from: Tier, to: Tier) -> String {
    let told = match to as usize > from as usize {
        true => format!(
            "The user changed this task's access to {}. You may go on.",
            to.label()
        ),
        false => format!(
            "The user changed this task's access to {}. What it doesn't allow will be refused.",
            to.label()
        ),
    };
    match (from == Tier::Full, to == Tier::Full) {
        (false, true) => format!("{told}\n\n{}", super::tools::BINDING_AT_FULL),
        (true, false) => format!("{told}\n\n{}", super::tools::BINDING),
        _ => told,
    }
}

pub fn changed_logged(from: Tier, to: Tier) -> String {
    format!("{} → {}", from.label(), to.label())
}

#[derive(Clone, Copy, Debug, Default)]
pub struct StartedWith {
    pub pages: usize,
    pub folder: bool,
    pub files: usize,
    pub left_out: bool,
}

pub fn started_logged(tier: Tier, with: StartedWith) -> String {
    let mut said = format!("Started at {}", tier.label());
    match with.pages {
        0 => {}
        1 => said.push_str(" · 1 page"),
        pages => said.push_str(&format!(" · {pages} pages")),
    }
    if with.folder {
        said.push_str(" · a folder");
    }
    match with.files {
        0 => {}
        1 => said.push_str(" · 1 file"),
        files => said.push_str(&format!(" · {files} files")),
    }
    if with.left_out {
        said.push_str(" · files left out");
    }
    said
}

pub const TEXT_MOST: usize = 80;

pub const TOLD_MOST: usize = 200;

pub fn plain(text: &str) -> String {
    capped(text, TEXT_MOST)
}

pub fn capped(text: &str, most: usize) -> String {
    let line: String = (text.chars())
        .filter(|c| !matches!(c, '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'))
        .map(|c| match c.is_control() {
            true => ' ',
            false => c,
        })
        .collect();
    let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.chars().count() > most {
        true => format!("{}…", line.chars().take(most - 1).collect::<String>()),
        false => line,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_tier_has_a_mode_name_and_a_cue() {
        let named: Vec<(&str, &str)> = Tier::ALL.map(|tier| (tier.mode(), tier.cue())).to_vec();
        assert_eq!(
            named,
            [
                ("Read only", "Inspect only"),
                ("Guard", "Default"),
                ("Full access", "Autonomous"),
            ]
        );
        assert_eq!(Tier::default().mode(), "Guard");
    }

    #[test]
    fn a_start_counts_its_pages_folder_and_files_in_that_order() {
        let with = |pages, folder, files, left_out| StartedWith {
            pages,
            folder,
            files,
            left_out,
        };
        for (with, said) in [
            (with(0, false, 0, false), "Started at Work on pages"),
            (
                with(1, true, 3, false),
                "Started at Work on pages · 1 page · a folder · 3 files",
            ),
            (
                with(2, false, 1, false),
                "Started at Work on pages · 2 pages · 1 file",
            ),
            (
                with(0, true, 2, true),
                "Started at Work on pages · a folder · 2 files · files left out",
            ),
        ] {
            assert_eq!(started_logged(Tier::Work, with), said, "{with:?}");
        }
    }

    #[test]
    fn each_tier_allows_all_the_one_below_does() {
        for row in &ROWS {
            for pair in Tier::ALL.windows(2) {
                assert!(
                    !pair[0].allows(row.why) || pair[1].allows(row.why),
                    "{:?} allowed at {:?} but not at {:?}",
                    row.why,
                    pair[0],
                    pair[1]
                );
            }
        }
    }

    #[test]
    fn the_table_is_the_briefs() {
        use Tier::*;
        use Why::*;
        let at = |why| Tier::ALL.map(|tier| tier.allows(why));
        assert_eq!(at(Act), [false, true, true]);
        assert_eq!(at(Message), [false, false, true]);
        assert_eq!(at(Permission), [false, false, true]);
        assert_eq!(at(Order), [false, false, true]);
        assert_eq!(at(Sensitive), [false, false, true]);
        assert_eq!(at(Download), [false, true, true]);
        assert_eq!(at(Discard), [false, false, true]);
        assert_eq!(at(Request), [false, false, true]);
        assert_eq!(at(Fenced), [false, false, false]);
        assert_eq!(at(Never), [false, false, false]);
        assert_eq!(at(SignIn), [false, true, true]);
        assert_eq!(at(SignInSensitive), [false, false, true]);
        assert_eq!(at(Folder), [false, true, true]);
        assert_eq!(at(InUse), [false, false, true]);
        assert_eq!(Tier::default(), Work);
        assert_eq!(Look.lifting(Act), Some(Work));
        assert_eq!(Look.lifting(Message), Some(Full));
        assert_eq!(Work.lifting(Order), Some(Full));
        assert_eq!(Full.lifting(Order), None);
        assert_eq!(Look.lifting(Fenced), None);
        assert_eq!(Look.lifting(InUse), Some(Full));
        assert_eq!(Work.lifting(InUse), Some(Full));
    }

    #[test]
    fn a_refusal_names_no_tier_to_ask_for() {
        for row in &ROWS {
            for tier in Tier::ALL {
                let told = told(row.why, tier, "click “Pay”", "shop.example");
                for other in Tier::ALL.iter().filter(|other| **other != tier) {
                    assert!(
                        !told.contains(other.label()),
                        "{told} names {}",
                        other.label()
                    );
                }
                assert!(told.contains("try another way"), "{told}");
            }
        }
    }

    #[test]
    fn each_refusal_is_a_whole_sentence_of_the_apps() {
        let mut seen = std::collections::HashSet::new();
        for row in &ROWS {
            for tier in Tier::ALL {
                let line = why_line(row.why, tier, "shop.example");
                assert!(line.ends_with('.') && !line.contains('{'), "{line}");
                match row.why {
                    Why::Fenced | Why::Never | Why::InUse => {
                        assert!(line.starts_with("shop.example "))
                    }
                    _ => assert!(
                        line.ends_with(&format!(" isn't part of {}.", tier.label())),
                        "{line}"
                    ),
                }
            }
            assert!(
                seen.insert(why_line(row.why, Tier::Look, "")),
                "{:?}",
                row.why
            );
        }
    }

    #[test]
    fn a_page_in_use_is_told_in_its_own_words() {
        for tier in [Tier::Look, Tier::Work] {
            let told = told(Why::InUse, tier, "click “Leave”", "meet.example");
            assert_eq!(told, IN_USE_TOLD);
            assert!(!told.contains("Leave") && !told.contains("meet.example"));
            assert_eq!(
                why_line(Why::InUse, tier, "meet.example"),
                "meet.example is using the camera or microphone, so this thread can only read \
                 the page."
            );
            assert_eq!(
                why_line(Why::InUse, tier, ""),
                "This page is using the camera or microphone, so this thread can only read it."
            );
        }
    }

    #[test]
    fn page_text_is_one_capped_line() {
        let long = format!("Pay\nnow\u{2028}\u{202E}{}", "x".repeat(300));
        let line = plain(&long);
        assert!(line.starts_with("Pay now x"), "{line}");
        assert_eq!(line.chars().count(), TEXT_MOST);
        let told = told(Why::Order, Tier::Work, &long, "shop.example");
        assert!(!told.contains(['\n', '\u{2028}', '\u{202E}']), "{told}");
        assert!(
            told.contains(&format!("{}…. It isn't", "x".repeat(10))),
            "{told}"
        );
    }

    #[test]
    fn the_turn_after_a_change_is_ilos_own_words() {
        assert_eq!(
            changed_turn(Tier::Work, Tier::Full),
            format!(
                "The user changed this task's access to Full access. You may go on.\n\n{}",
                crate::tools::BINDING_AT_FULL
            )
        );
        let lowered = changed_turn(Tier::Full, Tier::Look);
        assert!(lowered.contains("will be refused"));
        assert!(lowered.ends_with(crate::tools::BINDING));
        assert_eq!(
            changed_turn(Tier::Look, Tier::Work),
            "The user changed this task's access to Work on pages. You may go on."
        );
    }
}
