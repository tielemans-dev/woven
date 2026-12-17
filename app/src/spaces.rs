use super::*;
use browser::bc_safe;
use browser::shell::{LiveAnswer, LiveItem, LiveList, LiveSource, PullState};

pub(crate) unsafe extern "C" fn spaces_changed(_: *mut c_void) {
    let profiles: Vec<_> = bc_safe::profiles()
        .into_iter()
        .map(|profile| (profile, SharedString::from(bc_safe::profile_name(profile))))
        .collect();
    let spaces: Vec<_> = bc_safe::spaces()
        .into_iter()
        .map(|space| {
            let color = bc_safe::space_color(space);
            let profile = bc_safe::space_profile(space);
            let name_of = bc_safe::space_name(space).into();
            let icon = bc_safe::space_icon(space).into();
            let agent = bc_safe::space_agent_name(space).into();
            let theme = bc_safe::space_theme(space).into();
            (space, name_of, color, profile, icon, agent, theme)
        })
        .collect();
    let named: Vec<_> = profiles
        .iter()
        .map(|(id, name)| (*id, name.to_string()))
        .collect();
    little_sites_host::profiles_changed(&named);
    bar_picks_host::profiles_changed(&named);
    boosts_host::profiles_changed(&named);
    let folders: Vec<String> = (named.iter())
        .map(|(profile, _)| agents_core::profile_folder(*profile))
        .filter(|folder| !folder.is_empty())
        .collect();
    agents_core::update(move |agents, cx| agents.profiles_are(folders, cx));
    let profile_ids = named.into_iter().map(|(id, _)| id).collect();
    update_app_later(move |cx| {
        browser::woven2_settings::profiles::profiles_changed(profile_ids, cx)
    });
    update_shells(|shell, cx| {
        shell.set_profiles(profiles.clone(), cx);
        shell.set_spaces(spaces.clone(), cx);
    });
    update_app(settings::refresh);
    link_rules_host::save();
    update_app_later(import_host::spaces_changed);
}

pub(crate) unsafe extern "C" fn archive_note_changed(_: *mut c_void) {
    update_app_later(show_archive_note);
}

pub(crate) fn show_archive_note(cx: &mut App) {
    if !bc_safe::archive_note() {
        return;
    }
    let view = toast::Button {
        label: toast::Label::Text("View Archive".into()),
        name: "view archive",
        run: Rc::new(|_, cx| {
            bc_safe::dismiss_archive_note();
            let shell = WINDOWS.with_borrow(|windows| {
                windows
                    .iter()
                    .find(|w| w.regular())
                    .map(|w| w.shell.clone())
            });
            if let Some(shell) = shell {
                let view = |shell: &mut Shell, cx: &mut Context<Shell>| {
                    shell.run(Command::ViewArchive, "archive note", cx)
                };
                shell.update(cx, view).ok();
            }
        }),
    };
    let dismiss = toast::Button {
        label: toast::Label::Glyph("icons/x.svg"),
        name: "dismiss",
        run: Rc::new(|_, _| bc_safe::dismiss_archive_note()),
    };
    let text = settings::archive_note_text();
    if toast::showing(&text, cx) {
        return;
    }
    toast::show_until_answered(&text, vec![view, dismiss], cx);
}

pub(crate) unsafe extern "C" fn favorites_changed(_: *mut c_void) {
    let holder = |tab| match bc_safe::favorite_space(tab) {
        0 => bc_safe::tab_profile(tab),
        space => space,
    };
    let tabs: Vec<_> = bc_safe::favorites()
        .into_iter()
        .map(|tab| (tab, holder(tab)))
        .collect();
    let mut splits = Vec::new();
    let mut focus = HashMap::new();
    for &(tab, _) in &tabs {
        let split = split_of(tab);
        if split.tabs.len() > 1 && split.tabs[0] == tab {
            focus.insert(tab, bc_safe::tab_split_focused(tab));
            splits.push(split);
        }
    }
    update_shells(|shell, cx| {
        shell.set_split_favorites(tabs.clone(), splits.clone(), focus.clone(), cx)
    });
    update_app(settings::refresh);
}

fn split_of(tab: bc::bc_id) -> Split {
    let tabs = bc_safe::tab_split(tab);
    if tabs.len() < 2 {
        return Split {
            tabs: vec![tab],
            ..Default::default()
        };
    }
    let shares: Vec<f64> = tabs
        .iter()
        .map(|&tab| bc_safe::tab_split_share(tab))
        .collect();
    let even = shares.iter().all(|&share| share == shares[0]);
    Split {
        stacked: bc_safe::tab_split_stacked(tab),
        layout: crate::bc_api::split_layout(tab).into(),
        shares: if even { Vec::new() } else { shares },
        expanded: bc_safe::tab_split_expanded(tab),
        name: bc_safe::tab_split_name(tab).into(),
        icon: bc_safe::tab_split_icon(tab).into(),
        tabs,
    }
}

pub(crate) unsafe extern "C" fn space_changed(_: *mut c_void, space: bc::bc_id) {
    let (pinned, today) = (bc_safe::space_pinned(space), bc_safe::space_today(space));
    let mut splits = Vec::new();
    for &tab in pinned.iter().chain(&today) {
        let split = split_of(tab);
        if split.tabs.len() > 1 && split.tabs[0] == tab {
            splits.push(split);
        }
    }
    let mut folders = Folders {
        pinned_shut: !bc_safe::space_pinned_open(space),
        ..Default::default()
    };
    for &row in &pinned {
        if let Some(open) = bc_safe::folder(row) {
            folders
                .folders
                .insert(row, (bc_safe::folder_name(row).into(), open));
            let icon: SharedString = bc_safe::folder_icon(row).into();
            if !icon.is_empty() {
                folders.icons.insert(row, icon);
            }
        }
        match bc_safe::folder_live(row) as u32 {
            bc::BC_LIVE_PULL_REQUESTS => _ = folders.live.insert(row, LiveSource::PullRequests),
            _ => {}
        }
        match bc_safe::folder_of(row) {
            0 => {}
            folder => _ = folders.parents.insert(row, folder),
        }
    }
    for &tab in &today {
        let folder = bc_safe::folder_of(tab);
        if folder == 0 {
            continue;
        }
        folders.parents.insert(tab, folder);
        let open = match folders.folders.contains_key(&folder) {
            true => None,
            false => bc_safe::folder(folder),
        };
        if let Some(open) = open {
            (folders.folders).insert(folder, (bc_safe::folder_name(folder).into(), open));
            let icon: SharedString = bc_safe::folder_icon(folder).into();
            if !icon.is_empty() {
                folders.icons.insert(folder, icon);
            }
        }
    }
    let Some(cx) = CX.with_borrow(Clone::clone) else {
        return;
    };
    cx.update(|cx| {
        update_shells_in(cx, |shell, cx| {
            let (pinned, today) = (pinned.clone(), today.clone());
            shell.set_tabs(space, pinned, today, splits.clone(), folders.clone(), cx)
        });
        browser::agents::space_changed(space, cx);
        broom_host::space_changed(space, cx);
    });
}

pub(crate) fn live_source(source: LiveSource) -> c_int {
    match source {
        LiveSource::PullRequests => bc::BC_LIVE_PULL_REQUESTS as c_int,
    }
}

pub(crate) unsafe extern "C" fn folder_live_answered(
    _: *mut c_void,
    folder: bc::bc_id,
    answer: c_int,
    answered: i64,
    items: *const bc::bc_live_item,
    count: usize,
) {
    let text = |text: *const c_char| -> SharedString {
        match text.is_null() {
            true => SharedString::default(),
            false => unsafe { CStr::from_ptr(text) }
                .to_string_lossy()
                .into_owned()
                .into(),
        }
    };
    let answer = match answer as u32 {
        bc::BC_LIVE_ANSWERED => {
            let items = match items.is_null() {
                true => &[][..],
                false => unsafe { std::slice::from_raw_parts(items, count) },
            };
            LiveAnswer::Items(
                (items.iter())
                    .map(|item| LiveItem {
                        list: match item.list as u32 {
                            bc::BC_LIVE_CREATED => LiveList::Created,
                            _ => LiveList::ReviewRequests,
                        },
                        repo: text(item.repo),
                        number: item.number,
                        title: text(item.title),
                        state: match item.state as u32 {
                            bc::BC_LIVE_DRAFT => PullState::Draft,
                            _ => PullState::Open,
                        },
                    })
                    .collect(),
            )
        }
        bc::BC_LIVE_SIGNED_OUT => LiveAnswer::SignedOut,
        _ => LiveAnswer::Failed,
    };
    update_shells(|shell, cx| shell.set_live_answer(folder, answer.clone(), answered, cx));
}

pub(crate) fn private_name(profile: bc::bc_id) -> SharedString {
    match bc_safe::profiles().len() {
        0 | 1 => "Private Window".into(),
        _ => format!("Private Window · {}", bc_safe::profile_name(profile)).into(),
    }
}

pub(crate) unsafe extern "C" fn window_space_shown(
    _: *mut c_void,
    window: bc::bc_id,
    space: bc::bc_id,
) {
    log!(
        "browser: window {window} in space {}",
        bc_safe::space_name(space)
    );
    if bc_safe::space_agent(space).is_empty() {
        WINDOWS.with_borrow_mut(|windows| {
            if let Some(window) = windows.iter_mut().find(|w| w.id == window) {
                window.users_space = space;
            }
        });
    }
    update_window(window, |shell, cx| shell.set_space(space, cx));
    update_app(|cx| broom_host::window_space_shown(window, space, cx));
}

pub(crate) extern "C" fn tab_has_draft(_: *mut c_void, tab: bc::bc_id) -> bool {
    try_update_app(|cx| {
        WINDOWS.with_borrow(|windows| {
            windows.iter().any(|window| {
                window
                    .shell
                    .upgrade()
                    .is_some_and(|shell| shell.read(cx).tab_has_draft(tab, cx))
            })
        })
    })
    .unwrap_or(true)
}

pub(crate) unsafe extern "C" fn archive_changed(
    context: *mut c_void,
    tabs: *const bc::bc_archived_tab,
    count: usize,
) {
    unsafe { archive_with_profiles(context, tabs, std::ptr::null(), count) }
}

pub(crate) unsafe extern "C" fn archive_with_profiles(
    _: *mut c_void,
    tabs: *const bc::bc_archived_tab,
    owners: *const bc::bc_id,
    count: usize,
) {
    let tabs = match tabs.is_null() {
        true => &[][..],
        false => unsafe { std::slice::from_raw_parts(tabs, count) },
    };
    let text = |text| {
        unsafe { CStr::from_ptr(text) }
            .to_string_lossy()
            .into_owned()
            .into()
    };
    let owners = if owners.is_null() {
        &[][..]
    } else {
        unsafe { std::slice::from_raw_parts(owners, count) }
    };
    let single = if owners.is_empty() {
        match bc_safe::profiles().as_slice() {
            [id] => *id,
            _ => 0,
        }
    } else {
        0
    };
    let archive: Vec<_> = tabs
        .iter()
        .enumerate()
        .map(|(index, tab)| Archived {
            id: tab.id,
            url: text(tab.url),
            title: text(tab.title),
            archived: tab.archived,
            little: tab.little,
            space: tab.space,
            profile: owners.get(index).copied().unwrap_or(single),
        })
        .collect();
    log!("browser: archive {count} tabs");
    update_shells(|shell, cx| shell.set_archive(archive.clone(), cx));
    update_app_later(|cx| crate::woven2::journal_changed(None, cx));
}

pub(crate) unsafe extern "C" fn sidebar_backups_changed(
    _: *mut c_void,
    profile: bc::bc_id,
    backups: *const bc::bc_sidebar_backup,
    count: usize,
) {
    let backups = match backups.is_null() {
        true => &[][..],
        false => unsafe { std::slice::from_raw_parts(backups, count) },
    };
    let backups: Vec<_> = (backups.iter())
        .map(|backup| shell::SidebarBackup {
            time: backup.time as u64,
            label: unsafe { CStr::from_ptr(backup.label) }
                .to_string_lossy()
                .into_owned()
                .into(),
        })
        .collect();
    update_shells(|shell, cx| shell.set_sidebar_backups(profile, backups.clone(), cx));
}
