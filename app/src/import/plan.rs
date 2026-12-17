use super::found::{Address, Destination, Found, FromProfile, Node, Page, Split, Tab};
use crate::link_rules::{Condition, FRONT, LITTLE, Rule};
use crate::theme::Theme;

#[derive(Clone, Debug, PartialEq)]
pub struct Existing {
    pub profiles: Vec<(u64, String)>,
    pub spaces: Vec<ExistingSpace>,
    pub favorites: Vec<(u64, String)>,
    pub link_rules: Vec<Rule>,
    pub link_otherwise: u64,
}

impl Default for Existing {
    fn default() -> Existing {
        Existing {
            profiles: Vec::new(),
            spaces: Vec::new(),
            favorites: Vec::new(),
            link_rules: Vec::new(),
            link_otherwise: LITTLE,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExistingSpace {
    pub id: u64,
    pub name: String,
    pub profile: u64,
    pub pinned: Vec<Row>,
    pub today: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Row {
    Tab(String),
    Folder {
        id: u64,
        name: String,
        rows: Vec<Row>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ProfileRef {
    Existing(u64),
    New(usize),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub new_profiles: Vec<String>,
    pub spaces: Vec<SpacePlan>,
    pub favorites: Vec<(ProfileRef, Tab)>,
    pub history: Vec<(ProfileRef, Vec<Page>)>,
    pub addresses: Vec<(ProfileRef, Vec<Address>)>,
    pub link_rules: Vec<PlannedRule>,
    pub link_otherwise: Option<SpaceRef>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlannedRule {
    pub condition: Condition,
    pub text: String,
    pub space: SpaceRef,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SpaceRef {
    Existing(u64),
    Planned(usize),
    Little,
    Front,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Counts {
    pub spaces: usize,
    pub pinned: usize,
    pub folders: usize,
    pub today: usize,
    pub favorites: usize,
    pub pages: usize,
    pub addresses: usize,
    pub link_rules: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SpacePlan {
    pub into: Target,
    pub pinned: Vec<Add>,
    pub today: Vec<Tab>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Existing(u64),
    New {
        name: String,
        profile: ProfileRef,
        icon: String,
        theme: Option<Theme>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Add {
    Tab(Tab),
    Split(Split),
    Folder {
        existing: Option<u64>,
        name: String,
        adds: Vec<Add>,
    },
}

impl Plan {
    pub fn is_empty(&self) -> bool {
        self.new_profiles.is_empty()
            && self.spaces.is_empty()
            && self.favorites.is_empty()
            && self.history.is_empty()
            && self.addresses.is_empty()
            && self.link_rules.is_empty()
            && self.link_otherwise.is_none()
    }

    pub fn counts(&self) -> Counts {
        fn tabs(adds: &[Add]) -> usize {
            adds.iter()
                .map(|add| match add {
                    Add::Tab(_) => 1,
                    Add::Split(split) => split.tabs.len(),
                    Add::Folder { adds, .. } => tabs(adds),
                })
                .sum()
        }
        let made = self
            .spaces
            .iter()
            .filter(|space| matches!(space.into, Target::New { .. }));
        fn folders(adds: &[Add]) -> usize {
            adds.iter()
                .map(|add| match add {
                    Add::Folder { existing, adds, .. } => {
                        usize::from(existing.is_none()) + folders(adds)
                    }
                    _ => 0,
                })
                .sum()
        }
        let pinned = self.spaces.iter().map(|space| tabs(&space.pinned)).sum();
        Counts {
            spaces: made.count(),
            pinned,
            folders: (self.spaces.iter())
                .map(|space| folders(&space.pinned))
                .sum(),
            today: self.spaces.iter().map(|space| space.today.len()).sum(),
            favorites: self.favorites.len(),
            pages: self.history.iter().map(|(_, pages)| pages.len()).sum(),
            addresses: (self.addresses.iter()).map(|(_, each)| each.len()).sum(),
            link_rules: self.link_rules.len() + usize::from(self.link_otherwise.is_some()),
        }
    }
}

pub fn plan(found: &Found, names: &[(String, String)], existing: &Existing) -> Plan {
    let mut plan = Plan::default();
    let start = existing.profiles.first().map_or(0, |(id, _)| *id);
    let resolve = |profile: &FromProfile, plan: &mut Plan| -> ProfileRef {
        let FromProfile::Custom(dir) = profile else {
            return ProfileRef::Existing(start);
        };
        let name = names
            .iter()
            .find(|(each, _)| each == dir)
            .map_or(dir.as_str(), |(_, name)| name);
        if let Some((id, _)) = existing.profiles.iter().find(|(_, each)| each == name) {
            return ProfileRef::Existing(*id);
        }
        let at = plan
            .new_profiles
            .iter()
            .position(|each| each == name)
            .unwrap_or_else(|| {
                plan.new_profiles.push(name.into());
                plan.new_profiles.len() - 1
            });
        ProfileRef::New(at)
    };
    let mut went = Vec::new();
    for space in &found.spaces {
        let profile = resolve(&space.profile, &mut plan);
        let here = existing
            .spaces
            .iter()
            .find(|each| each.name == space.name && profile == ProfileRef::Existing(each.profile));
        let planned = plan.spaces.iter().position(|each| match &each.into {
            Target::New {
                name,
                profile: each,
                ..
            } => *name == space.name && *each == profile,
            Target::Existing(id) => here.is_some_and(|here| here.id == *id),
        });
        let rows = here.map_or(&[][..], |here| &here.pinned[..]);
        let mut adds = Vec::new();
        add(&space.pinned, rows, &mut adds);
        let mut today: Vec<Tab> = Vec::new();
        for tab in &space.today {
            let url = tab.url.as_str();
            let here = here.is_some_and(|here| here.today.iter().any(|each| each == url))
                || has(rows, url);
            let planned = planned.is_some_and(|at| {
                let planned = &plan.spaces[at];
                planned.today.iter().any(|each| each.url == url) || planning(&planned.pinned, url)
            });
            let twice = planning(&adds, url) || today.iter().any(|each| each.url == url);
            if !here && !planned && !twice {
                today.push(tab.clone());
            }
        }
        went.push(match (planned, here) {
            (Some(at), _) => SpaceRef::Planned(at),
            (None, Some(here)) if adds.is_empty() && today.is_empty() => {
                SpaceRef::Existing(here.id)
            }
            (None, _) => SpaceRef::Planned(plan.spaces.len()),
        });
        match planned {
            Some(at) => {
                merge(&mut plan.spaces[at].pinned, adds);
                plan.spaces[at].today.extend(today);
            }
            None if here.is_some() && adds.is_empty() && today.is_empty() => {}
            None => plan.spaces.push(SpacePlan {
                into: match here {
                    Some(here) => Target::Existing(here.id),
                    None => Target::New {
                        name: space.name.clone(),
                        profile,
                        icon: space.icon.clone(),
                        theme: space.theme,
                    },
                },
                pinned: adds,
                today,
            }),
        }
    }
    for (profile, tabs) in &found.favorites {
        let profile = resolve(profile, &mut plan);
        for tab in tabs {
            let here = existing
                .favorites
                .iter()
                .any(|(each, url)| ProfileRef::Existing(*each) == profile && *url == tab.url);
            let planned = plan
                .favorites
                .iter()
                .any(|(each, planned)| *each == profile && planned.url == tab.url);
            if !here && !planned {
                plan.favorites.push((profile, tab.clone()));
            }
        }
    }
    for (profile, pages) in &found.history {
        let profile = resolve(profile, &mut plan);
        plan.history.push((profile, pages.clone()));
    }
    for (profile, addresses) in &found.addresses {
        let profile = resolve(profile, &mut plan);
        plan.addresses.push((profile, addresses.clone()));
    }
    for rule in &found.link_rules {
        let Some(space) = place(rule.to, &went, &plan.spaces) else {
            continue;
        };
        let same =
            |condition: Condition, text: &str| condition == rule.condition && text == rule.text;
        let here = (existing.link_rules.iter())
            .any(|each| Some(each.space) == id(space) && same(each.condition, &each.text));
        let planned = (plan.link_rules.iter())
            .any(|each| each.space == space && same(each.condition, &each.text));
        if !here && !planned {
            plan.link_rules.push(PlannedRule {
                condition: rule.condition,
                text: rule.text.clone(),
                space,
            });
        }
    }
    if existing.link_otherwise == LITTLE {
        plan.link_otherwise = (found.link_otherwise)
            .and_then(|to| place(to, &went, &plan.spaces))
            .filter(|place| *place != SpaceRef::Little);
    }
    plan
}

fn place(to: Destination, went: &[SpaceRef], spaces: &[SpacePlan]) -> Option<SpaceRef> {
    Some(match to {
        Destination::Little => SpaceRef::Little,
        Destination::Front => SpaceRef::Front,
        Destination::Space(at) => match *went.get(at)? {
            SpaceRef::Planned(at) => match spaces[at].into {
                Target::Existing(id) => SpaceRef::Existing(id),
                Target::New { .. } => SpaceRef::Planned(at),
            },
            here => here,
        },
    })
}

fn id(place: SpaceRef) -> Option<u64> {
    match place {
        SpaceRef::Existing(id) => Some(id),
        SpaceRef::Planned(_) => None,
        SpaceRef::Little => Some(LITTLE),
        SpaceRef::Front => Some(FRONT),
    }
}

fn add(nodes: &[Node], rows: &[Row], adds: &mut Vec<Add>) {
    let mut occurrences = std::collections::HashMap::new();
    for node in nodes {
        match node {
            Node::Tab(tab) => {
                let here = rows
                    .iter()
                    .any(|row| matches!(row, Row::Tab(url) if *url == tab.url));
                if !here && !lists(adds, &tab.url) {
                    adds.push(Add::Tab(tab.clone()));
                }
            }
            Node::Split(split) => {
                let new = |tab: &&Tab| {
                    !rows
                        .iter()
                        .any(|row| matches!(row, Row::Tab(url) if *url == tab.url))
                        && !lists(adds, &tab.url)
                };
                let tabs: Vec<Tab> = split.tabs.iter().filter(new).cloned().collect();
                match &tabs[..] {
                    [] => {}
                    [tab] => adds.push(Add::Tab(tab.clone())),
                    _ => adds.push(Add::Split(Split {
                        tabs,
                        ..split.clone()
                    })),
                }
            }
            Node::Folder { name, children } => {
                let at = occurrences.entry(name).or_insert(0);
                let here = rows
                    .iter()
                    .filter_map(|row| match row {
                        Row::Folder {
                            id,
                            name: each,
                            rows,
                        } if each == name => Some((*id, &rows[..])),
                        _ => None,
                    })
                    .nth(*at);
                *at += 1;
                let mut inner = Vec::new();
                add(children, here.map_or(&[], |(_, rows)| rows), &mut inner);
                if here.is_none() || !inner.is_empty() {
                    adds.push(Add::Folder {
                        existing: here.map(|(id, _)| id),
                        name: name.clone(),
                        adds: inner,
                    });
                }
            }
        }
    }
}

fn has(rows: &[Row], url: &str) -> bool {
    rows.iter().any(|row| match row {
        Row::Tab(each) => each == url,
        Row::Folder { rows, .. } => has(rows, url),
    })
}

fn planning(adds: &[Add], url: &str) -> bool {
    adds.iter().any(|add| match add {
        Add::Tab(tab) => tab.url == url,
        Add::Split(split) => split.tabs.iter().any(|tab| tab.url == url),
        Add::Folder { adds, .. } => planning(adds, url),
    })
}

fn lists(adds: &[Add], url: &str) -> bool {
    adds.iter().any(|add| match add {
        Add::Tab(tab) => tab.url == url,
        Add::Split(split) => split.tabs.iter().any(|tab| tab.url == url),
        Add::Folder { .. } => false,
    })
}

fn merge(adds: &mut Vec<Add>, more: Vec<Add>) {
    for each in more {
        match each {
            Add::Tab(tab) => {
                if !lists(adds, &tab.url) {
                    adds.push(Add::Tab(tab));
                }
            }
            Add::Split(split) => {
                if !split.tabs.iter().any(|tab| lists(adds, &tab.url)) {
                    adds.push(Add::Split(split));
                }
            }
            Add::Folder {
                existing,
                name,
                adds: inner,
            } => {
                let same = adds.iter_mut().find_map(|add| match add {
                    Add::Folder {
                        name: each, adds, ..
                    } if *each == name => Some(adds),
                    _ => None,
                });
                match same {
                    Some(same) => merge(same, inner),
                    None => adds.push(Add::Folder {
                        existing,
                        name,
                        adds: inner,
                    }),
                }
            }
        }
    }
}
