use super::*;
use crate::tokens::desktop as type_size;
use gpui::{FontWeight, rgba};
use woven_ui::{
    button::{Weight, button},
    tokens::Theme,
};

#[derive(PartialEq, Eq)]
struct Members {
    name: SharedString,
    ready: Vec<Reference>,
    blocked: usize,
    attached: usize,
    overflow: usize,
}

impl Composer {
    fn available_groups(&self, cx: &App) -> Vec<(u64, SharedString, usize)> {
        let Some(owner) = self.owner.upgrade() else {
            return Vec::new();
        };
        let shell = owner.read(cx);
        if shell.ask_profile() != Some(self.scope.profile) {
            return Vec::new();
        }
        let Some(space) = shell.shown_space() else {
            return Vec::new();
        };
        let mut counts = HashMap::<u64, usize>::new();
        for &tab in space.today.iter().chain(&space.pinned) {
            if !space.is_folder(tab) {
                *counts.entry(space.folder_of(tab)).or_default() += 1;
            }
        }
        let mut list = space
            .folders
            .folders
            .iter()
            .filter_map(|(&id, (name, _))| counts.get(&id).map(|&n| (id, name.clone(), n)))
            .collect::<Vec<_>>();
        list.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));
        list
    }

    fn members(&self, id: u64, cx: &App) -> Option<Members> {
        let owner = self.owner.upgrade()?;
        let shell = owner.read(cx);
        if shell.ask_profile() != Some(self.scope.profile) {
            return None;
        }
        let space = shell.shown_space()?;
        let agents = agents::global(cx)?.read(cx);
        let mut members = Members {
            name: space.folders.folders.get(&id)?.0.clone(),
            ready: Vec::new(),
            blocked: 0,
            attached: 0,
            overflow: 0,
        };
        for &tab in space.today.iter().chain(&space.pinned) {
            if space.is_folder(tab) || space.folder_of(tab) != id {
                continue;
            }
            if self.pages.iter().any(|r| r.tab == tab) {
                members.attached += 1;
                continue;
            }
            if self.pages.len() + members.ready.len() >= sources::MAX_PAGES {
                members.overflow += 1;
                continue;
            }
            let Some(reference) = shell
                .reference(tab)
                .filter(|_| agents.reference_allowed(tab, cx).is_ok())
            else {
                members.blocked += 1;
                continue;
            };
            members.ready.push(reference);
        }
        Some(members)
    }

    pub(super) fn tab_groups(&self, t: &'static Theme, cx: &Context<Self>) -> AnyElement {
        let groups = self.available_groups(cx);
        div()
            .flex()
            .flex_none()
            .flex_col()
            .items_start()
            .gap(px(6.))
            .child(
                div()
                    .text_size(px(type_size::DETAIL))
                    .text_color(rgba(t.ink3))
                    .child(if groups.is_empty() {
                        "There are no tab groups or pinned folders in this Space."
                    } else {
                        "Choose a group to review its tabs"
                    }),
            )
            .children(groups.into_iter().map(|(id, name, count)| {
                button(
                    ("ask-group", id),
                    t,
                    format!("{name} · {count}"),
                    Weight::Plain,
                )
                .on_press(cx.listener(move |me, _, _, cx| me.toggle(Menu::Group(id), cx)))
            }))
            .into_any_element()
    }

    pub(super) fn preview_group(
        &self,
        id: u64,
        t: &'static Theme,
        cx: &Context<Self>,
    ) -> AnyElement {
        let mut page = div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(5.))
            .p(px(5.))
            .child(
                div().flex().items_center().justify_between().child(
                    button("ask-groups-back", t, "All groups", Weight::Plain)
                        .on_press(cx.listener(|me, _, _, cx| me.toggle(Menu::Groups, cx))),
                ),
            );
        let Some(preview) = self.members(id, cx) else {
            return page
                .child("This group is no longer available.")
                .into_any_element();
        };
        page = page.child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .truncate()
                .child(preview.name.clone()),
        );
        let note = |s: String| {
            div()
                .text_color(rgba(t.ink3))
                .text_size(px(type_size::DETAIL))
                .line_height(px(type_size::DETAIL_LINE))
                .child(s)
        };
        for r in &preview.ready {
            page = page.child(
                div()
                    .flex_none()
                    .truncate()
                    .child(format!("{} · {}", r.site, r.title)),
            );
        }
        if preview.blocked > 0 {
            page = page.child(note(format!(
                "{} skipped. Protected, loading and suspended pages stay private.",
                preview.blocked
            )));
        }
        if preview.attached > 0 {
            page = page.child(note(format!("{} already attached.", preview.attached)));
        }
        if preview.overflow > 0 {
            page = page.child(note(format!(
                "{} skipped. A message can include up to eight tabs.",
                preview.overflow
            )));
        }
        let count = preview.ready.len();
        if count == 0 {
            return page
                .child(note("No more readable pages in this group.".into()))
                .into_any_element();
        }
        page.child(note(
            "You can remove individual tabs before sharing.".into(),
        ))
        .child(
            button(
                "ask-group-add",
                t,
                if count == 1 {
                    "Attach 1 tab".to_owned()
                } else {
                    format!("Attach {count} tabs")
                },
                Weight::Quiet,
            )
            .on_press(cx.listener(move |me, _, window, cx| {
                if me.sending || me.menu != Some(Menu::Group(id)) {
                    return;
                }
                if me.members(id, cx).as_ref() != Some(&preview) {
                    me.notice = Some("The group changed. Review the current list.".into());
                    cx.notify();
                    return;
                }
                me.pages.extend(preview.ready.iter().cloned());
                me.finish_pick(window, cx);
            })),
        )
        .into_any_element()
    }
}
