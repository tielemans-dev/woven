use super::{Agents, Book, CHANGED, Entry, Error, Kind, Pick, notes};
use gpui::Context;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Activation {
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub words: Vec<String>,
    #[serde(default)]
    pub sites: Vec<String>,
    #[serde(default)]
    pub disabled: bool,
}

fn normal(s: &str) -> bool {
    !s.chars()
        .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}
fn parts(s: &str) -> Result<Vec<String>, Error> {
    let mut list = Vec::new();
    for entry in s.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        if entry.len() > 128 || !normal(entry) {
            return Err("Use shorter words or site names, separated by commas.");
        }
        let entry = entry.to_lowercase();
        if !list.contains(&entry) {
            list.push(entry);
        }
    }
    if list.len() > 16 {
        return Err("Use up to 16 phrases or sites.");
    }
    Ok(list)
}

fn domain(s: &str) -> bool {
    let domain = s.strip_prefix("*.").unwrap_or(s);
    !domain.is_empty()
        && (!s.starts_with("*.") || domain.contains('.'))
        && domain.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

impl Activation {
    pub(super) fn is_default(&self) -> bool {
        self == &Self::default()
    }
    pub fn parse(
        description: &str,
        words: &str,
        sites: &str,
        disabled: bool,
    ) -> Result<Self, Error> {
        let description = description.trim();
        if !normal(description) || description.chars().count() > 500 {
            return Err("Use a single-line description up to 500 characters.");
        }
        let words = parts(words)?;
        let sites = parts(sites)?;
        if !sites.iter().all(|s| domain(s)) {
            return Err(
                "Enter host names like example.org or *.example.org, without a scheme, port or path.",
            );
        }
        Ok(Self {
            description: description.into(),
            words,
            sites,
            disabled,
        })
    }
    pub(super) fn valid(&self) -> bool {
        Self::parse(
            &self.description,
            &self.words.join(","),
            &self.sites.join(","),
            self.disabled,
        )
        .is_ok_and(|v| v == *self)
    }
    fn matches(&self, text: &str, hosts: &[&str]) -> bool {
        let inside = |c: char| c.is_alphanumeric() || c == '_';
        if self.disabled {
            return false;
        }
        self.words.iter().any(|word| {
            text.match_indices(word).any(|(i, _)| {
                text[..i].chars().next_back().is_none_or(|c| !inside(c))
                    && text[i + word.len()..]
                        .chars()
                        .next()
                        .is_none_or(|c| !inside(c))
            })
        }) || self.sites.iter().any(|pattern| {
            hosts.iter().any(|host| {
                let host = host.trim_end_matches('.');
                if let Some(suffix) = pattern.strip_prefix('*') {
                    host.len() > suffix.len() && host.ends_with(suffix)
                } else {
                    host == pattern
                }
            })
        })
    }
}

#[derive(PartialEq, Eq)]
pub(crate) struct DraftSource {
    space: u64,
    profile: String,
    task: Option<crate::agents::snapshots::Origin>,
}

impl Agents {
    pub(crate) fn skill_draft_source(
        &self,
        space: u64,
        agent: Option<&str>,
        cx: &gpui::App,
    ) -> Result<DraftSource, Error> {
        let profile = self.library_profile(space)?;
        if self.browser.front_space() != space
            || !self.browser.user_spaces(&profile).contains(&space)
        {
            return Err(CHANGED);
        }
        let task = agent
            .map(|id| self.snapshot_origin(space, id, cx))
            .transpose()?;
        Ok(DraftSource {
            space,
            profile,
            task,
        })
    }

    pub(crate) fn save_skill_draft(
        &mut self,
        source: &DraftSource,
        agent: Option<&str>,
        name: &str,
        description: &str,
        body: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), Error> {
        if &self.skill_draft_source(source.space, agent, cx)? != source {
            return Err(CHANGED);
        }
        super::validate(Kind::Skill, name, body)?;
        let skill = Activation::parse(description, "", "", true)?;
        if [name, description, body].iter().any(|text| {
            text.chars().any(crate::agents::snapshots::hidden)
                || super::knowledge::sensitive_note(text)
        }) {
            return Err("Remove hidden characters or private details before saving this skill.");
        }
        let edit = super::Edit::SaveSkill {
            original: None,
            name: name.into(),
            body: body.into(),
            skill,
        };
        self.edit_library(source.space, &source.profile, edit, cx)?;
        Ok(())
    }
}

impl Book {
    pub(super) fn includes_builtin(&self, name: &str) -> bool {
        !self.hidden_skills.iter().any(|s| s == name)
            && !self.items.iter().any(|e| {
                e.kind == Kind::Skill
                    && !e.current.archived
                    && !e.current.skill.disabled
                    && e.current.name.eq_ignore_ascii_case(name)
            })
    }
}
impl Agents {
    pub fn builtin_enabled(&self, space: u64, name: &str) -> bool {
        self.library_profile(space).is_ok_and(|owner| {
            self.library.data().is_ok_and(|d| {
                d.profiles
                    .get(&owner)
                    .is_none_or(|b| !b.hidden_skills.iter().any(|s| s == name))
            })
        })
    }
    pub(in crate::agents) fn builtin_for_profile(&self, profile: &str, name: &str) -> bool {
        self.library.data().is_ok_and(|d| {
            d.profiles
                .get(profile)
                .is_none_or(|b| b.includes_builtin(name))
        })
    }
    pub fn set_builtin(
        &mut self,
        space: u64,
        owner: &str,
        name: &str,
        on: bool,
        cx: &mut Context<Self>,
    ) -> Result<(), Error> {
        if self.library_profile(space)? != owner || !notes::NOTES.iter().any(|n| n.name == name) {
            return Err(CHANGED);
        }
        self.library.apply(|data| {
            let book = data.profiles.entry(owner.into()).or_default();
            if on {
                book.hidden_skills.remove(name);
            } else {
                book.hidden_skills.insert(name.to_string());
            }
            Ok(())
        })?;
        cx.notify();
        Ok(())
    }
    pub fn suggested_skill(&self, space: u64, text: &str, hosts: &[&str]) -> Option<Pick> {
        let entries = self.library(space).ok()?;
        let lower = text[..text.floor_char_boundary(2048)].to_lowercase();
        entries
            .iter()
            .find(|e| {
                e.kind == Kind::Skill
                    && !e.current.archived
                    && e.current.skill.matches(&lower, hosts)
            })
            .map(Entry::pick)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn site_suggestions_require_exact_boundaries_and_whole_words() {
        let a = Activation::parse(
            "Notes",
            "forecast, next step",
            "*.example.org, local.demo",
            false,
        )
        .unwrap();
        assert!(a.matches("a forecast?", &[]));
        assert!(a.matches("the next step!", &[]));
        assert!(!a.matches(
            "forecasts",
            &["otherexample.org", "example.org", "local.demo.site"]
        ));
        assert!(a.matches("", &["local.demo"]));
        assert!(a.matches("", &["work.example.org"]));
        assert!(
            !Activation {
                disabled: true,
                ..a
            }
            .matches("forecast", &["local.demo"])
        );
        assert!(!Activation::default().matches("anything", &["local.demo"]));
        for s in [
            "https://example.com",
            "login.example:443",
            "*.com",
            "x../foo",
            "a@b.c",
        ] {
            assert!(Activation::parse("", "", s, false).is_err());
        }
    }
    #[test]
    fn disabled_and_personal_skills_return_to_the_right_fallback() {
        let name = notes::NOTES[0].name;
        let mut b = Book::default();
        let create = super::super::Edit::SaveSkill {
            original: None,
            name: name.to_string(),
            body: "One".into(),
            skill: Activation::default(),
        };
        let first = b.edit(create).unwrap().unwrap();
        assert!(!b.includes_builtin(name));
        let next = b
            .edit(super::super::Edit::UseSkill(first, false))
            .unwrap()
            .unwrap();
        assert!(b.includes_builtin(name));
        b.hidden_skills.insert(name.into());
        assert!(!b.includes_builtin(name));
        b.edit(super::super::Edit::Archive(next, true)).unwrap();
        assert!(!b.includes_builtin(name));
    }
}
