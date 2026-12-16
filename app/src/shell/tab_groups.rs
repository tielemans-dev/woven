use super::{Edit, Shell, What};
use crate::dialog::{Field, Question, Return, Tone};
use gpui::{App, Context, SharedString};
use std::{io::Read, path::Path, time::Duration};
use woven_ui::view::TabOperation::{self, *};

const STALE: &str = "The tabs changed. Review them again.";
const BAD: &str =
    "Use up to 300 characters. Each rule needs a group name, = and comma-separated terms.";
const FILE: &str = "WovenTabRules";
const IO: &str = "Couldn’t open the local grouping rules.";
type Group = (String, Vec<u64>);

fn question(
    message: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    action: &'static str,
) -> Question {
    Question {
        choice: None,
        icon: None,
        message: message.into(),
        detail: detail.into(),
        list: Vec::new(),
        action: action.into(),
        cancel: "Cancel".into(),
        tone: Tone::Accent,
        also: None,
        fields: Vec::new(),
        check: None,
        on_return: Return::Action,
    }
}

fn choose(rows: &[u64], active: u64, selected: &mut Vec<u64>, to: u64, range: bool, add: bool) {
    let Some(end) = rows.iter().position(|&id| id == to) else {
        return;
    };
    let anchor = rows.iter().position(|&id| id == active);
    if range {
        let start = anchor.unwrap_or(end);
        if !add {
            selected.clear();
        }
        for &id in &rows[start.min(end)..=start.max(end)] {
            if !selected.contains(&id) {
                selected.push(id);
            }
        }
    } else {
        if selected.is_empty() && anchor.is_some() {
            selected.push(active);
        }
        if let Some(at) = selected.iter().position(|&id| id == to) {
            selected.remove(at);
        } else {
            selected.push(to);
        }
    }
    if selected == &[active] {
        selected.clear();
    }
}

struct Rule {
    label: String,
    terms: Vec<String>,
}
fn parse(rules: &str) -> Result<Vec<Rule>, &'static str> {
    if rules.chars().count() > 300 {
        return Err(BAD);
    }
    rules
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|line| {
            if line.chars().any(char::is_control) {
                return Err(BAD);
            }
            let (label, words) = line.split_once('=').ok_or(BAD)?;
            let label = label.trim();
            let terms: Vec<_> = words
                .split(',')
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .map(str::to_lowercase)
                .collect();
            if label.is_empty() || label.chars().count() > 48 || terms.is_empty() {
                return Err(BAD);
            }
            Ok(Rule {
                label: label.into(),
                terms,
            })
        })
        .collect()
}

fn read(path: &Path) -> Result<String, &'static str> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW);
    }
    let file = match options.open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(String::new()),
        Err(_) => return Err(IO),
    };
    if !file
        .metadata()
        .is_ok_and(|m| m.is_file() && m.len() <= 1200)
    {
        return Err(IO);
    }
    let mut s = String::new();
    file.take(1201).read_to_string(&mut s).map_err(|_| IO)?;
    parse(&s)?;
    Ok(s)
}

fn propose(rules: &[Rule], tabs: impl Iterator<Item = (u64, String, String)>) -> Vec<Group> {
    let mut groups = Vec::<Group>::new();
    let mut index = std::collections::HashMap::new();
    for (tab, host, title) in tabs {
        let title = title.to_lowercase();
        let label = rules
            .iter()
            .find(|r| {
                r.terms
                    .iter()
                    .any(|term| host.contains(term) || title.contains(term))
            })
            .map_or_else(
                || host.strip_prefix("www.").unwrap_or(&host).to_owned(),
                |r| r.label.clone(),
            );
        let at = *index.entry(label.to_lowercase()).or_insert_with(|| {
            let i = groups.len();
            groups.push((label, Vec::new()));
            i
        });
        groups[at].1.push(tab);
    }
    groups.retain(|(_, tabs)| tabs.len() > 1);
    groups.truncate(8);
    groups
}

pub(crate) struct TidyRules {
    path: std::path::PathBuf,
    pub text: String,
}

impl TidyRules {
    pub fn load(directory: &Path) -> Result<Self, &'static str> {
        if directory.as_os_str().is_empty() {
            return Err(IO);
        }
        let path = directory.join(FILE);
        let text = read(&path)?;
        Ok(Self { path, text })
    }

    pub fn save(&mut self, text: &str) -> Result<(), &'static str> {
        parse(text)?;
        if read(&self.path)? != self.text {
            return Err("Rules changed. Reopen the editor.");
        }
        let clean = text.trim();
        crate::agents::clients::write_private(&self.path, clean.as_bytes())
            .map_err(|_| "Couldn’t save the rules.")?;
        self.text = clean.into();
        Ok(())
    }
}

impl Shell {
    pub fn picked_tabs(&self) -> Vec<u64> {
        if self.chosen.is_empty() {
            return vec![];
        }
        self.chosen_tabs()
    }

    pub fn choose_tab(&mut self, tab: u64, range: bool, add: bool, cx: &mut Context<Self>) {
        let Some(space) = self.shown_space() else {
            return;
        };
        let rows: Vec<u64> = if self.desktop.horizontal && space.today.contains(&tab) {
            space
                .today
                .iter()
                .copied()
                .filter(|&t| !space.later(t))
                .collect()
        } else {
            self.choosable_rows()
                .into_iter()
                .filter(|&t| !space.is_folder(t))
                .collect()
        };
        let row = self.row_of(tab);
        if !rows.contains(&row) {
            self.select(tab, cx);
            return;
        }
        choose(
            &rows,
            self.row_of(self.selected),
            &mut self.chosen,
            row,
            range,
            add,
        );
        self.chosen_changed(cx);
    }

    pub(super) fn can_group(&self, rows: &[u64]) -> bool {
        rows.len() > 1
            && self.personal_profile().is_some()
            && self.shown_space().is_some_and(|s| {
                rows.iter()
                    .all(|t| s.today.contains(t) && s.folder_of(*t) == 0)
            })
    }

    pub(super) fn notice(&self, text: &str, cx: &mut App) {
        self.browser.toast(text, None, Duration::from_secs(4), cx)
    }

    fn apply_groups(&mut self, groups: &[Group], cx: &mut Context<Self>) {
        let space = self.space;
        let rows = self
            .today_rows(space)
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        let Some(made) = self.browser.make_today_folders(space, groups, &[], cx) else {
            return self.notice(STALE, cx);
        };
        self.unchoose(cx);
        self.keep(
            What::SORT_TABS,
            Some(Edit::Unsort {
                space,
                made,
                joined: vec![],
                rows,
            }),
            cx,
        );
        self.browser.focus_ui(cx);
    }

    fn group_selected(&mut self, cx: &mut Context<Self>) {
        let picked = self.picked_tabs();
        if !self.can_group(&picked) {
            return self.notice("Choose at least two ungrouped tabs.", cx);
        }
        let mut q = question(
            "New Tab Group",
            format!("Keep {} tabs together in this Space.", picked.len()),
            "Group",
        );
        q.fields.push(Field {
            placeholder: "Group name".into(),
            text: self.folder_name_for(&picked),
            secure: false,
            rows: None,
        });
        let owner = cx.weak_entity();
        let space = self.space;
        self.browser.tell(
            q,
            Box::new(move |fields, cx| {
                let Some(name) = fields.first().map(|s| s.trim()) else {
                    return;
                };
                _ = owner.update(cx, |me, cx| {
                    if name.is_empty()
                        || name.chars().count() > 100
                        || name.chars().any(char::is_control)
                    {
                        return me.notice("Choose a name of 1–100 characters.", cx);
                    }
                    if me.space != space || me.picked_tabs() != picked || !me.can_group(&picked) {
                        return me.notice(STALE, cx);
                    }
                    let tabs = picked.into_iter().flat_map(|id| me.panes(id)).collect();
                    me.apply_groups(&[(name.into(), tabs)], cx);
                });
            }),
            cx,
        );
    }

    fn grouping_rules(&self) -> Result<TidyRules, &'static str> {
        let folder = self
            .browser
            .profile_folder(self.personal_profile().ok_or(IO)?)
            .ok_or(IO)?;
        TidyRules::load(&folder)
    }

    pub fn edit_tidy_rules(&mut self, cx: &mut Context<Self>) {
        let profile = self.personal_profile();
        let Ok(mut original) = self.grouping_rules() else {
            return self.notice(IO, cx);
        };
        let mut q = question(
            "Tidy Rules",
            "Match a title or site on this device. First matching rule wins. Use one rule per line, up to 300 characters. Clear to group by site.",
            "Save",
        );
        q.fields.push(Field {
            placeholder: "Design = figma.com, typography".into(),
            text: original.text.clone().into(),
            secure: false,
            rows: Some(4),
        });
        let owner = cx.weak_entity();
        self.browser.tell(
            q,
            Box::new(move |fields, cx| {
                if let Some(text) = fields.first() {
                    _ = owner.update(cx, |me, cx| {
                        if me.personal_profile() != profile {
                            return me.notice("Return to the original profile.", cx);
                        }
                        if let Err(e) = original.save(text) {
                            return me.notice(e, cx);
                        }
                        me.notice(
                            if text.trim().is_empty() {
                                "Grouping by site"
                            } else {
                                "Saved Tidy rules"
                            },
                            cx,
                        );
                    });
                }
            }),
            cx,
        );
    }

    fn proposal(&self, rules: &[Rule], cx: &App) -> Vec<Group> {
        let Some(space) = self.shown_space() else {
            return vec![];
        };
        propose(
            rules,
            space.today.iter().copied().filter_map(|tab| {
                if space.folder_of(tab) != 0
                    || self.panes(tab).len() != 1
                    || self.in_agent_use(tab, cx)
                {
                    return None;
                }
                let url = url::Url::parse(&self.page(tab).url).ok()?;
                if !matches!(url.scheme(), "http" | "https")
                    || !url.username().is_empty()
                    || url.password().is_some()
                {
                    return None;
                }
                Some((tab, url.host_str()?.to_owned(), self.title(tab).to_string()))
            }),
        )
    }

    pub(super) fn tidy_tabs(&mut self, cx: &mut Context<Self>) {
        let Ok(source) = self.grouping_rules() else {
            return self.notice(IO, cx);
        };
        let Ok(rules) = parse(&source.text) else {
            return self.notice(BAD, cx);
        };
        let proposal = self.proposal(&rules, cx);
        if proposal.is_empty() {
            return self.notice("No matching ungrouped tabs. Try editing Tidy rules.", cx);
        }
        let n: usize = proposal.iter().map(|p| p.1.len()).sum();
        let mut q = question(
            format!("Group {n} tabs?"),
            "Grouped on this device. Pins, split views, existing groups and tabs in use by agents stay as they are.",
            "Group Tabs",
        );
        for (name, tabs) in &proposal {
            let label = if name.chars().count() > 45 {
                format!("{}…", name.chars().take(42).collect::<String>())
            } else {
                name.clone()
            };
            q.list
                .push((format!("{label}  ·  {} tabs", tabs.len()).into(), vec![]));
        }
        let owner = cx.weak_entity();
        let space = self.space;
        self.browser.tell(
            q,
            Box::new(move |_, cx| {
                _ = owner.update(cx, |me, cx| {
                    if me.space != space
                        || me.proposal(&rules, cx) != proposal
                        || !me.grouping_rules().is_ok_and(|current| {
                            current.path == source.path && current.text == source.text
                        })
                    {
                        return me.notice(STALE, cx);
                    }
                    me.apply_groups(&proposal, cx);
                });
            }),
            cx,
        );
    }

    pub(super) fn in_agent_use(&self, tab: u64, cx: &App) -> bool {
        crate::agents::global(cx).is_some_and(|a| a.read(cx).protects_tab(tab))
    }

    pub(super) fn safe_for_bulk_close(&self, tab: u64, cx: &App) -> bool {
        let page = self.page(tab);
        !page.camera
            && !page.microphone
            && !page.audible
            && self.panes(tab).len() == 1
            && !self.in_agent_use(tab, cx)
    }

    fn closing_set(&self, target: u64, op: TabOperation, cx: &App) -> Vec<u64> {
        let Some(space) = self.shown_space().filter(|s| s.agent.is_empty()) else {
            return Vec::new();
        };
        let pivot = space.today.iter().position(|&t| t == target);
        space
            .today
            .iter()
            .copied()
            .enumerate()
            .filter_map(|(i, id)| {
                let matches = match op {
                    CloseBefore => pivot.is_some_and(|at| i < at),
                    CloseAfter => pivot.is_some_and(|at| i > at),
                    CloseOthers => pivot.is_some_and(|at| i != at),
                    Clear => id != self.selected,
                    CloseGroup => target != 0 && space.folder_of(id) == target,
                    _ => false,
                };
                (matches && self.safe_for_bulk_close(id, cx)).then_some(id)
            })
            .collect()
    }

    pub(super) fn confirm_cleanup(&mut self, tab: u64, op: TabOperation, cx: &mut Context<Self>) {
        let tabs = self.closing_set(tab, op, cx);
        if tabs.is_empty() {
            return self.notice("No other idle tabs to close.", cx);
        }
        if op == CloseGroup
            && self.shown_space().is_some_and(|s| {
                s.today.iter().filter(|&&id| s.folder_of(id) == tab).count() != tabs.len()
            })
        {
            return self.notice("This group has a split view or a tab in use.", cx);
        }
        let space = self.space;
        let owner = cx.weak_entity();
        let message = if op == CloseGroup {
            format!("Close this group of {} tabs?", tabs.len())
        } else if tabs.len() == 1 {
            "Close this tab?".into()
        } else {
            format!("Close {} tabs?", tabs.len())
        };
        let detail = if op == Clear {
            "Your current tab, pins, splits, calls, audio and agent work stay open."
        } else {
            "You can reopen the tabs with Undo."
        };
        self.browser.confirm(
            message,
            detail.into(),
            "Close",
            Box::new(move |cx| {
                _ = owner.update(cx, |me, cx| {
                    if me.space != space || me.closing_set(tab, op, cx) != tabs {
                        return me.notice(STALE, cx);
                    }
                    me.close_regular_batch(tabs, cx);
                });
            }),
            cx,
        );
    }

    pub fn tab_operation(&mut self, id: u64, operation: TabOperation, cx: &mut Context<Self>) {
        match operation {
            CloseBefore | CloseAfter | CloseOthers | CloseGroup | Clear => {
                self.confirm_cleanup(id, operation, cx)
            }
            CopySelection if !self.chosen.is_empty() => self.copy_chosen(cx),
            CloseSelection if !self.chosen.is_empty() => {
                let rows = self.picked_tabs();
                if rows
                    .iter()
                    .any(|&r| self.panes(r).iter().any(|&t| self.in_agent_use(t, cx)))
                {
                    return self.notice("Return the agent tabs before closing this selection.", cx);
                }
                if rows
                    .iter()
                    .all(|&id| self.today().contains(&id) && self.panes(id).len() == 1)
                {
                    self.close_regular_batch(rows, cx);
                } else {
                    self.close_chosen(cx);
                }
            }
            Mute(on) if self.user_media_tab(id) => {
                let page = self.page(id);
                if page.muted != on && (page.muted || page.audible) {
                    self.browser.set_muted(id, on, cx);
                }
            }
            _ if self.personal_profile().is_none() => {}
            RestoreAddress | SaveAddress => {
                let page = self.page(id);
                if !(self.favorites().contains(&id) || self.pinned().contains(&id))
                    || !page.away_from_pinned_url
                    || page.loading
                    || page.unloaded
                    || self.in_agent_use(id, cx)
                    || self.browser.pinned_url(id).is_empty()
                {
                    return;
                }
                if operation == RestoreAddress {
                    return self.back_to_pinned_url(vec![id], cx);
                }
                if let Ok(url) = url::Url::parse(&page.url)
                    && matches!(url.scheme(), "http" | "https")
                    && url.username().is_empty()
                    && url.password().is_none()
                {
                    self.change(
                        super::undo::Prop::SavedAddress(id),
                        super::undo::Value::Text(url.into()),
                        cx,
                    );
                }
            }
            NewGroup => self.group_selected(cx),
            PinSelection if !self.chosen.is_empty() => {
                self.pin_chosen(cx);
                self.unchoose(cx);
            }
            FolderSelection if !self.chosen.is_empty() => self.folder_chosen(cx),
            Tidy => self.tidy_tabs(cx),
            Rules => self.edit_tidy_rules(cx),
            ToggleGroup | RenameGroup | Ungroup => {
                let Some(space) = self.shown_space() else {
                    return;
                };
                let Some((name, open)) = space.folders.folders.get(&id) else {
                    return;
                };
                if operation == ToggleGroup {
                    return self.browser.set_folder_open(id, !open, cx);
                }
                if operation == RenameGroup {
                    return self.name_folder(id, name.clone(), cx);
                }
                if let Some(edit) = self.folder_snapshot(id) {
                    self.browser.delete_folder(id, cx);
                    self.keep(What::UNGROUP, Some(edit), cx);
                    self.browser.focus_ui(cx);
                }
            }
            Detach => {
                let Some(space) = self.shown_space() else {
                    return;
                };
                let group = space.folder_of(id);
                if group == 0 || !space.today.contains(&id) {
                    return;
                }
                let Some(at) = space
                    .today
                    .iter()
                    .rposition(|&tab| space.folder_of(tab) == group)
                else {
                    return;
                };
                if let Some(edit) = self.put_back(id) {
                    let len = self.panes(id).len();
                    self.browser
                        .move_tab(id, false, 0, (at + 1).saturating_sub(len), cx);
                    self.keep(What::MOVE_TAB, Some(edit), cx);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ranges_follow_the_visual_order_and_command_click_toggles() {
        let mut selection = Vec::new();
        let rows = [9, 7, 5, 3, 1];
        choose(&rows, 5, &mut selection, 9, false, true);
        assert_eq!(selection, [5, 9]);
        choose(&rows, 5, &mut selection, 9, false, true);
        assert!(selection.is_empty());
        choose(&rows, 5, &mut selection, 9, true, false);
        assert_eq!(selection, [9, 7, 5]);
        choose(&rows, 5, &mut selection, 1, true, true);
        assert_eq!(selection, [9, 7, 5, 3, 1]);
        choose(&rows, 5, &mut selection, 7, true, false);
        assert_eq!(selection, [7, 5]);
        choose(&rows, 5, &mut selection, 11, true, false);
        assert_eq!(selection, [7, 5]);
    }
    #[test]
    fn rules_match_titles_or_hosts_in_order_and_skip_singletons() {
        let tabs = [
            (1, "a.com", "Download"),
            (2, "b.com", "Drawing"),
            (3, "www.c.com", "Archive"),
            (4, "c.com", "Pending"),
            (5, "b.com", "Other"),
        ];
        let propose_with = |s| {
            propose(
                &parse(s).unwrap(),
                tabs.iter().map(|&(i, h, t)| (i, h.into(), t.into())),
            )
        };
        assert_eq!(
            propose_with("Design = A.COM, drawing\nBackup = drawing"),
            [("Design".into(), vec![1, 2]), ("c.com".into(), vec![3, 4])]
        );
        assert_eq!(
            propose_with(""),
            [("b.com".into(), vec![2, 5]), ("c.com".into(), vec![3, 4])]
        );
        for bad in ["=", "Good = ,", "Missing", " = b", "a = b\tc"] {
            assert!(parse(bad).is_err());
        }
        assert!(parse(&format!("a={}", "文".repeat(298))).is_ok());
        assert!(parse(&format!("a={}", "文".repeat(299))).is_err());
    }
}
