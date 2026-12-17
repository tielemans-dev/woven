mod notifications;
mod usage;
use super::panels::*;
use super::{Services, SettingsRoom};
use crate::agents::{self, files::Row};
use gpui::{AnyElement, Context, Entity, PathPromptOptions, Render, Window, div, prelude::*, px};
use std::path::PathBuf;
use woven_text_input::TextInput;
use woven_ui::{button::Weight, settings::action as button, tokens::Theme};

pub(super) struct Utility {
    room: SettingsRoom,
    services: Services,
    profiles: Option<Entity<super::profiles::Editor>>,
    question: Option<(Row, agents::wall::Granted, u64)>,
    rules: Option<Entity<super::rules::Editor>>,
    status: Option<&'static str>,
    tidy: Option<(u64, crate::shell::TidyRules, Entity<TextInput>)>,
    billing: Option<usage::Billing>,
}

pub(super) fn device() -> String {
    let os = match std::env::consts::OS {
        "macos" => "Mac",
        "windows" => "Windows",
        "linux" => "Linux",
        s => s,
    };
    let chip = match std::env::consts::ARCH {
        "aarch64" if cfg!(target_os = "macos") => "Apple silicon",
        "aarch64" => "ARM64",
        "x86_64" => "x64",
        s => s,
    };
    format!("{os} · {chip}")
}
fn requests(n: u64) -> String {
    if n == 1 {
        "1 request".to_owned()
    } else {
        format!("{n} requests")
    }
}

impl Utility {
    pub fn new(room: SettingsRoom, services: Services, cx: &mut Context<Self>) -> Self {
        if let Some(agents) = agents::global(cx) {
            cx.observe(&agents, |_, _, cx| cx.notify()).detach();
        }
        let billing = (room == SettingsRoom::Usage).then(|| usage::Billing::new(cx));
        let profiles = (room == SettingsRoom::SpacesProfiles)
            .then(|| cx.new(|cx| super::profiles::Editor::new(services.clone(), cx)));
        Self {
            room,
            services,
            profiles,
            rules: None,
            tidy: None,
            question: None,
            status: None,
            billing,
        }
    }
    fn tidy(&mut self, t: &'static Theme, cx: &mut Context<Self>) -> AnyElement {
        let profile = self.services.app.personal_profile(cx);
        if self
            .tidy
            .as_ref()
            .is_some_and(|(id, _, _)| Some(*id) != profile)
        {
            self.tidy = None;
        }
        if self.tidy.is_none() {
            return section(
                t,
                Some("Tidy tabs"),
                vec![setting(
                    t,
                    "tidy-row",
                    "Grouping rules",
                    Some(
                        "Groups are suggested from tab titles and sites. Review them from the Tabs menu.",
                    ),
                    ends().children(self.status.map(|s| note(t, s))).child(
                        button("tidy-edit", t, "Edit…", Weight::Quiet)
                            .disabled(profile.is_none())
                            .on_press(cx.listener(|me, _, _, cx| me.edit_tidy(cx))),
                    ),
                )],
            );
        }
        let mut root=panel(t).child(heading("Tidy tabs")).child(note(t,"Groups are suggested from tab titles and sites on this device. Review them from the Tabs menu."));
        if let Some((_, _, field_view)) = &self.tidy {
            let n = field_view.read(cx).text().chars().count();
            root=root.child(note(t,"Write one rule per line. The first matching rule wins. Clear and save to group by site."))
                .child(field(t,"tidy-input","Grouping rules",field_view))
                .child(line().child(title(format!("{n} / 300")))
                    .child(button("tidy-cancel",t,"Cancel",Weight::Plain).on_press(cx.listener(|me,_,_,cx|{me.tidy=None;me.status=None;cx.notify();})))
                    .child(button("tidy-clear",t,"Clear",Weight::Plain).on_press(cx.listener(|me,_,w,cx|{if let Some((_,_,input))=&me.tidy{fill(input,"",w,cx);}me.status=None;cx.notify();})))
                    .child(button("tidy-save",t,"Save rules",Weight::Quiet).disabled(n>300).on_press(cx.listener(|me,_,_,cx|{
                        if let Some((id,rules,input))=&mut me.tidy{
                            if me.services.app.personal_profile(cx)!=Some(*id){me.status=Some("Return to the original profile.");}
                            else{match rules.save(&input.read(cx).text()){
                                Ok(())=>{me.status=Some(if rules.text.is_empty(){"Grouping by site"}else{"Saved for this profile"});me.tidy=None;}
                                Err(e)=>me.status=Some(e),
                            }}
                            cx.notify();
                        }
                    }))));
        }
        root.children(self.status.map(|s| note(t, s)))
            .into_any_element()
    }
    fn edit_tidy(&mut self, cx: &mut Context<Self>) {
        let Some(profile) = self.services.app.personal_profile(cx) else {
            return;
        };
        let folder = crate::bc_safe::profile_dir(profile);
        match crate::shell::TidyRules::load(std::path::Path::new(&folder)) {
            Ok(rules) => {
                let input = cx.new(|cx| {
                    TextInput::new("Design = figma.com, typography", cx)
                        .spoken("Grouping rules")
                        .multi_line(4)
                        .with_text(rules.text.clone().into())
                });
                cx.observe(&input, |_, _, cx| cx.notify()).detach();
                self.tidy = Some((profile, rules, input));
                self.status = None;
            }
            Err(e) => self.status = Some(e),
        }
        cx.notify();
    }
    fn mini(&self, t: &'static Theme, cx: &mut Context<Self>) -> AnyElement {
        use crate::shell::ask::mini;
        let key = mini::shortcut();
        let hidden = agents::personal::private_test();
        let mut shortcuts = choices(t);
        for (i, name) in ["Off", "⌥ Space", "⌃ ⌥ Space", "⇧ ⌥ Space"]
            .into_iter()
            .enumerate()
        {
            let index = i as u8;
            shortcuts=shortcuts.child(button(("mini-key",i),t,name,if index==key{Weight::Quiet}else{Weight::Plain})
                .disabled(hidden && index>0)
                .on_press(cx.listener(move|me,_,_,cx|{
                    me.status=if !me.services.app.mini_shortcut(index){
                        Some("This shortcut is already in use or unavailable. Choose a different one.")
                    }else if let Err(error)=mini::set_shortcut(index){
                        me.services.app.mini_shortcut(key);
                        Some(error)
                    }else{None};
                    cx.notify();
                })));
        }
        let new_session = if cfg!(target_os = "macos") {
            "⌘N"
        } else {
            "Ctrl+N"
        };
        let mut rows = vec![setting(
            t,
            "mini-row-open",
            "Ask from anywhere",
            Some(
                "A small Ask window that floats over your work. Other apps and your screen stay private.",
            ),
            button("mini-open", t, "Open Mini", Weight::Quiet).on_press(cx.listener(
                |_, _, _, cx| {
                    let owner = cx.weak_entity();
                    cx.defer(move |cx| {
                        _ = owner.update(cx, |v, cx| {
                            v.status = v.services.app.mini_popup(cx).err();
                            cx.notify();
                        })
                    });
                },
            )),
        )];
        if cfg!(target_os = "macos") {
            rows.push(setting(
                t,
                "mini-row-key",
                "System shortcut",
                Some(if hidden {
                    "Global shortcuts are disabled in a test window."
                } else {
                    "Works while the browser is open. Off releases the keys for other apps."
                }),
                shortcuts,
            ));
        }
        div().flex().flex_none().flex_col().gap(px(10.)).child(section(t,None,rows))
            .child(note(t,format!("{new_session} starts a new session, the arrows switch drafts and Escape puts Mini away. Use @ to choose a tab or + to attach a file.")))
            .children(self.status.map(|s|note(t,s))).into_any_element()
    }
    fn integration(&self, t: &'static Theme, cx: &mut Context<Self>) -> AnyElement {
        let here = self.services.app.front_space(cx);
        let Some(a) = agents::global(cx) else {
            return note(t, "Open a regular profile to see its connections.").into_any_element();
        };
        let a = a.read(cx);
        let Ok(owner) = a.library_profile(here) else {
            return note(t, "Open a regular profile to see its connections.").into_any_element();
        };
        let both = super::Vault::ALL
            .into_iter()
            .all(|v| a.sign_in_vault(&owner, v));
        let supported = a.document_bound_sign_in();
        let login = |enabled: bool| {
            if !enabled {
                "Off"
            } else if supported {
                "Allowed"
            } else {
                "Paused"
            }
        };
        let vault = |v| {
            if supported && both {
                "Paused · Choose one in Vault"
            } else {
                login(a.sign_in_vault(&owner, v))
            }
        };
        let on = |enabled| if enabled { "Allowed" } else { "Off" };
        let jump = |id, label: &'static str, target| {
            button(id, t, label, Weight::Quiet)
                .on_press(move |_, _, cx| super::show_room(target, cx))
        };
        let machine = device();
        let local = section(
            t,
            Some(if cfg!(target_os = "macos") {
                "This Mac"
            } else {
                "This device"
            }),
            vec![
                setting(
                    t,
                    "integration-row-tabs",
                    "Browser tabs",
                    Some("Whether tasks can see your open tabs."),
                    ends().child(note(t, on(a.your_tabs()))).child(jump(
                        "integration-tabs",
                        "Permissions",
                        SettingsRoom::Permissions,
                    )),
                ),
                setting(
                    t,
                    "integration-row-clients",
                    "External clients",
                    Some("Apps that connect over MCP."),
                    ends().child(note(t, on(a.other_apps()))).child(jump(
                        "integration-clients",
                        "Manage",
                        SettingsRoom::Providers,
                    )),
                ),
                setting(
                    t,
                    "integration-row-lasso",
                    "Selection and screenshots",
                    Some("Lasso and text selection actions."),
                    jump("integration-lasso", "Configure", SettingsRoom::Lasso),
                ),
                setting(
                    t,
                    "integration-row-computer",
                    "Computer Use",
                    Some(machine.as_str()),
                    note(t, "Coming later"),
                ),
            ],
        );
        let passwords=div().flex().flex_none().flex_col().gap(px(8.)).child(section(t,Some("Agent sign-in"),vec![
            setting(t,"integration-row-login","Browser sign-in",None,note(t,login(a.saved_logins(&owner)))),
            setting(t,"integration-row-1password","1Password CLI",None,note(t,vault(super::Vault::OnePassword))),
            setting(t,"integration-row-bitwarden","Bitwarden CLI",None,note(t,vault(super::Vault::Bitwarden))),
            setting(t,"integration-row-vault","Saved permissions",Some("Review or remove what tasks may sign in to."),jump("integration-vault","Manage in Vault",SettingsRoom::Vault)),
        ])).child(note(t,if supported {
                "These defaults apply to this profile. Turning off browser sign-in clears existing task permissions. A single task can still sign in without seeing the password."
            } else {
                "Agent sign-in is paused on this engine. Sign in yourself when asked."
            }));
        let extensions = self.password_extensions(here, owner, t, cx);
        div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(12.))
            .child(local)
            .child(extensions)
            .child(passwords)
            .into_any_element()
    }

    fn password_extensions(
        &self,
        space: u64,
        owner: String,
        t: &'static Theme,
        cx: &Context<Self>,
    ) -> AnyElement {
        use crate::shell::ExtensionStatus;
        use woven_ui::onboarding::{HostOs, Vault};
        let current = move |me: &Self, cx: &gpui::App| {
            me.services.app.front_space(cx) == space
                && agents::global(cx)
                    .is_some_and(|a| a.read(cx).library_profile(space).as_ref() == Ok(&owner))
        };
        let manage = current.clone();
        let view = panel(t).gap_0().child(
            line()
                .pb(px(4.))
                .child(heading("Password manager extensions"))
                .child(
                    button("integration-refresh", t, "Refresh", Weight::Plain)
                        .on_press(cx.listener(|_, _, _, cx| cx.notify())),
                )
                .child(
                    button(
                        "integration-extensions",
                        t,
                        "Manage extensions",
                        Weight::Quiet,
                    )
                    .on_press(cx.listener(move |me, _, _, cx| {
                        if manage(me, cx) {
                            me.services.app.run(super::Command::ManageExtensions, cx);
                            super::close_settings_window(cx);
                        }
                    })),
                ),
        );
        let mut rows = Vec::new();
        for (i, &vault) in HostOs::current().vaults().iter().enumerate() {
            let url = crate::woven2_onboarding::store_page(vault);
            let Some((_, id)) = url.rsplit_once('/') else {
                continue;
            };
            let state = self.services.app.extension_status(space, id, cx);
            let name = if vault == Vault::ICloud {
                "Apple Passwords (iCloud)"
            } else {
                vault.short()
            };
            let label = match state {
                None => "Status unavailable",
                Some(ExtensionStatus::Missing) => "Not installed",
                Some(ExtensionStatus::Disabled) => "Installed · Turned off",
                Some(ExtensionStatus::Crashed) => "Unavailable · Check Extensions",
                Some(ExtensionStatus::Enabled) => "Installed · Enabled",
            };
            let current = current.clone();
            rows.push(setting(
                t,
                ("integration-row-store", i),
                name,
                None,
                ends()
                    .child(note(t, label))
                    .when(state == Some(ExtensionStatus::Missing), |row| {
                        row.child(
                            button(("integration-store", i), t, "View in store", Weight::Quiet)
                                .on_press(cx.listener(move |me, _, _, cx| {
                                    if current(me, cx)
                                        && me.services.app.extension_status(space, id, cx)
                                            == Some(ExtensionStatus::Missing)
                                    {
                                        me.services.app.open_tab(url, cx);
                                        super::close_settings_window(cx);
                                    }
                                })),
                        )
                    }),
            ));
        }
        view.children(divided(t,rows))
            .child(note(t,"Extensions belong to this profile and give agents no access. Unlock in the extension itself.").pt(px(6.)))
            .into_any_element()
    }

    fn permissions(&mut self, t: &'static Theme, cx: &mut Context<Self>) -> AnyElement {
        let Some(a) = agents::global(cx) else {
            return note(t, "Permissions are unavailable.").into_any_element();
        };
        let folders = a.read(cx).listed_folders();
        let version = a.read(cx).folders_version();
        let mut main=panel(t).child(heading("Folders")).child(note(t,"Save a folder here, then choose it in a task’s access menu. Each read or edit still needs your approval."));
        for row in [Row::Read, Row::Change] {
            let view = row == Row::Read;
            let name = if view { "Can view" } else { "Can edit" };
            let id = if view { "grant-read" } else { "grant-change" };
            main = main.child(
                ruled(t).child(title(name)).child(
                    button(id, t, "Choose folder…", Weight::Quiet)
                        .on_press(cx.listener(move |me, _, _, cx| me.pick(row, cx))),
                ),
            );
            if !view {
                main = main.child(note(
                    t,
                    "Edits are limited to existing Markdown and text files.",
                ));
            }
            for (i, folder) in folders
                .iter()
                .filter(|folder| folder.row == row)
                .enumerate()
            {
                let at = i + usize::from(!view);
                let path = folder.root().to_owned();
                let key = if view { "revoke-read" } else { "revoke-change" };
                let change = if view { "make-edit" } else { "make-view" };
                let label = if view {
                    "Allow edits…"
                } else {
                    "Make view-only…"
                };
                let selected = path.clone();
                main =
                    main.child(
                        line()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(note(t, path.display().to_string())),
                            )
                            .child(button((change, i), t, label, Weight::Quiet).on_press(
                                cx.listener(move |me, _, _, cx| {
                                    if agents::global(cx)
                                        .is_some_and(|a| a.read(cx).folders_version() == version)
                                    {
                                        me.review_folder(
                                            if view { Row::Change } else { Row::Read },
                                            selected.clone(),
                                            cx,
                                        );
                                    }
                                }),
                            ))
                            .child(button((key, i), t, "Remove", Weight::Plain).on_press(
                                cx.listener(move |_, _, _, cx| {
                                    if let Some(a) = agents::global(cx) {
                                        let same = a
                                            .read(cx)
                                            .listed_folders()
                                            .iter()
                                            .filter(|f| f.row == row)
                                            .nth(i)
                                            .is_some_and(|f| f.root() == path);
                                        if same && a.read(cx).folders_version() == version {
                                            a.update(cx, |a, cx| a.remove_folder(row, at, cx));
                                        }
                                    }
                                }),
                            )),
                    );
            }
        }
        if let Some((row, folder, _)) = &self.question {
            let verb = if *row == Row::Read {
                "view"
            } else {
                "view and edit"
            };
            main=main.child(note(t,format!("Allow tasks to request permission to {verb} files here and in subfolders? Any connected task will need to choose this folder again.\n{}",folder.root().display())))
                .child(line().justify_end()
                    .child(button("grant-cancel",t,"Cancel",Weight::Plain).on_press(cx.listener(|me,_,_,cx|{me.question=None;cx.notify();})))
                    .child(button("grant-confirm",t,"Allow",Weight::Quiet).on_press(cx.listener(|me,_,_,cx|{
                        if let (Some((row,picked,version)),Some(a))=(me.question.take(),agents::global(cx)){
                            let done=a.update(cx,|a,cx|a.grant_folder(row,&picked,version,cx));
                            me.status=Some(if done{"Folder saved. Open a task’s access menu to use it."}else{"The folder or its permissions changed. Choose it again."});
                            cx.notify();
                        }
                    }))));
        }
        let space = self.services.app.front_space(cx);
        let reviews = self
            .services
            .app
            .personal_profile(cx)
            .map(|_| a.read(cx).tool_reviews_in(space, None))
            .unwrap_or_default();
        let rules = self
            .rules
            .get_or_insert_with(|| cx.new(super::rules::Editor::new))
            .clone();
        div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(12.))
            .children(
                reviews
                    .into_iter()
                    .map(|r| super::rules::approval(t, space, r)),
            )
            .child(rules)
            .child(main.children(self.status.map(|s| note(t, s))))
            .into_any_element()
    }

    fn review_folder(&mut self, row: Row, path: PathBuf, cx: &mut Context<Self>) {
        self.question = agents::global(cx).and_then(|a| {
            let agents = a.read(cx);
            Some((row, agents.inspect_folder(&path)?, agents.folders_version()))
        });
        self.status = self.question.is_none().then_some(
            "Choose a folder outside protected locations. Shortcuts and links are unavailable.",
        );
        cx.notify();
    }

    fn pick(&mut self, row: Row, cx: &mut Context<Self>) {
        self.question = None;
        self.status = None;
        if agents::personal::private_test() {
            if let Some(path) =
                std::env::var_os("BROWSER_GRANT_FOLDER").filter(|_| !cfg!(feature = "prod"))
            {
                self.review_folder(row, path.into(), cx);
            } else {
                self.status = Some("The system folder picker is disabled in this test session.");
                cx.notify();
            }
            return;
        }
        let selection = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |me, cx| {
            let Some(path) = selection
                .await
                .ok()
                .and_then(Result::ok)
                .flatten()
                .and_then(|mut items| items.pop())
            else {
                return;
            };
            _ = me.update(cx, |me, cx| me.review_folder(row, path, cx));
        })
        .detach();
        cx.notify();
    }
}
impl Render for Utility {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(window, cx);
        match self.room {
            SettingsRoom::Integration => self.integration(t, cx),
            SettingsRoom::SpacesProfiles => div()
                .flex()
                .flex_none()
                .flex_col()
                .gap(px(12.))
                .child(self.tidy(t, cx))
                .children(self.profiles.clone())
                .into_any_element(),
            SettingsRoom::Usage => self.usage(t, cx),
            SettingsRoom::Mini => self.mini(t, cx),
            SettingsRoom::Permissions => self.permissions(t, cx),
            SettingsRoom::Notifications => self.notifications(t, cx),
            _ => div().into_any_element(),
        }
    }
}
