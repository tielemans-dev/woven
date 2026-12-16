use crate::agents::{
    self,
    outputs::Purpose,
    personal::{Connect, PRESETS, Storage},
};
use crate::tokens::{desktop as type_size, radius};
use gpui::{
    AnyElement, App, AppContext, Context, Entity, Focusable, FontWeight, MouseButton, Render,
    SharedString, Window, div, prelude::*, px, rgba,
};
use woven_text_input::TextInput;
pub(crate) use woven_ui::settings::{heading, section, setting_row};
use woven_ui::woven_primitives::prelude::Primitive as _;
use woven_ui::{button::Weight, settings::action as button, tokens::Theme};
use woven_ui::{
    button::icon_button,
    icon::{Icon, icon},
    settings::{
        CONTROL, HAIR, callout_surface, disclosure, group_surface, list_surface, primary_action,
    },
};

pub(crate) use woven_ui::view::theme_of as theme;

pub(crate) fn panel(t: &Theme) -> gpui::Div {
    group_surface(t).gap(px(10.))
}
pub(crate) fn callout(t: &Theme) -> gpui::Div {
    callout_surface(t).gap(px(10.)).px(px(14.)).py(px(12.))
}
pub(super) fn list_block(theme: &Theme) -> gpui::Div {
    list_surface(theme)
        .gap(px(8.))
        .border_t(px(HAIR))
        .border_color(rgba(theme.hair))
        .pt(px(12.))
}
pub(crate) fn setting(
    t: &'static Theme,
    id: impl Into<gpui::ElementId>,
    name: impl Into<SharedString>,
    cue: Option<&str>,
    end: impl IntoElement,
) -> AnyElement {
    setting_row(
        t,
        id,
        name,
        cue.map(str::to_owned),
        None,
        Some(end.into_any_element()),
    )
    .into_any_element()
}
pub(crate) fn divided(t: &Theme, rows: Vec<AnyElement>) -> impl Iterator<Item = gpui::Div> {
    rows.into_iter().enumerate().map(move |(at, row)| {
        div()
            .when(at > 0, |row| {
                row.border_t(px(HAIR)).border_color(rgba(t.hair))
            })
            .child(row)
    })
}
pub(crate) fn ruled(t: &Theme) -> gpui::Div {
    line()
        .pt(px(10.))
        .border_t(px(HAIR))
        .border_color(rgba(t.hair))
}
pub(crate) fn step(
    t: &'static Theme,
    id: impl Into<gpui::ElementId>,
    up: bool,
    label: &'static str,
    disabled: bool,
) -> woven_ui::woven_primitives::controls::Button {
    icon_button(
        id,
        t,
        if up { Icon::ArrowUp } else { Icon::ArrowDown },
        label,
    )
    .disabled(disabled)
    .style_root(move |root, _, _, _| root.when(disabled, |root| root.opacity(DIM)))
}
const DIM: f32 = 0.35;
pub(crate) fn ends() -> gpui::Div {
    div().flex().flex_none().items_center().gap(px(6.))
}
pub(crate) fn choices(t: &Theme) -> gpui::Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(2.))
        .p(px(2.))
        .rounded(px(radius::CONTROL + 2.))
        .bg(rgba(t.fill))
}
pub(crate) fn line() -> gpui::Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .min_w_0()
        .gap(px(8.))
}
pub(crate) fn title(text: impl Into<SharedString>) -> gpui::Div {
    div()
        .flex_1()
        .min_w_0()
        .truncate()
        .text_size(px(type_size::LABEL))
        .line_height(px(type_size::LABEL_LINE))
        .font_weight(FontWeight::MEDIUM)
        .child(text.into())
}
pub(crate) fn note(t: &Theme, text: impl Into<SharedString>) -> gpui::Div {
    div()
        .min_w_0()
        .text_size(px(type_size::DETAIL))
        .text_color(rgba(t.ink2))
        .line_height(px(type_size::DETAIL_LINE))
        .child(text.into())
}

#[derive(IntoElement)]
struct PanelField {
    theme: &'static Theme,
    id: gpui::ElementId,
    label: &'static str,
    input: Entity<TextInput>,
    search: bool,
}

impl gpui::RenderOnce for PanelField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            theme,
            id,
            label,
            input,
            search,
        } = self;
        let hint = rgba(theme.ink2).into();
        if input.read(cx).placeholder_hsla() != hint {
            input.update(cx, |field, cx| {
                field.wear(woven_text_input::Colors {
                    placeholder: hint,
                    ..field.colors()
                });
                cx.notify();
            });
        }
        let focus = input.focus_handle(cx);
        let focused = focus.is_focused(window);
        let row = div()
            .relative()
            .children(woven_ui::probe::track_id(&id, label))
            .id(id.clone())
            .w_full()
            .min_w_0()
            .flex_none()
            .text_color(rgba(theme.ink))
            .text_size(px(type_size::LABEL))
            .line_height(px(type_size::LABEL_LINE))
            .cursor_text()
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                window.focus(&focus, cx)
            });
        if !search {
            return row
                .rounded(px(radius::CONTROL))
                .border_1()
                .border_color(rgba(if focused { theme.ink2 } else { theme.hair }))
                .px(px(9.))
                .py(px(6.))
                .bg(rgba(theme.fill))
                .child(div().min_w_0().child(input));
        }
        let active = !input.read(cx).text().is_empty();
        row.flex()
            .items_center()
            .h(px(CONTROL))
            .gap(px(6.))
            .border_b_1()
            .border_color(rgba(if focused {
                theme.ink2
            } else if active {
                theme.hair
            } else {
                0
            }))
            .when(!focused, |row| {
                row.hover(move |style| style.border_color(rgba(theme.hair)))
            })
            .child(icon(Icon::Search, 14., theme.ink2))
            .child(div().min_w_0().flex_1().child(input.clone()))
            .when(active && !input.read(cx).composing(), |row| {
                let clear = input.clone();
                row.child(
                    icon_button(
                        SharedString::from(format!("{id}-clear")),
                        theme,
                        Icon::Close,
                        "Clear search",
                    )
                    .on_press(move |_, window, cx| {
                        if !clear.read(cx).composing() {
                            fill(&clear, "", window, cx);
                            window.focus(&clear.focus_handle(cx), cx);
                        }
                    }),
                )
                .on_key_down(move |event, window, cx| {
                    if event.keystroke.key == "escape"
                        && !event.keystroke.modifiers.modified()
                        && !input.read(cx).composing()
                    {
                        fill(&input, "", window, cx);
                        cx.stop_propagation();
                    }
                })
            })
    }
}

pub(crate) fn field(
    theme: &'static Theme,
    id: impl Into<gpui::ElementId>,
    label: &'static str,
    input: &Entity<TextInput>,
) -> AnyElement {
    PanelField {
        theme,
        id: id.into(),
        label,
        input: input.clone(),
        search: false,
    }
    .into_any_element()
}

pub(super) fn search_field(
    theme: &'static Theme,
    id: &'static str,
    label: &'static str,
    input: &Entity<TextInput>,
) -> AnyElement {
    PanelField {
        theme,
        id: id.into(),
        label,
        input: input.clone(),
        search: true,
    }
    .into_any_element()
}

pub(super) fn setting_switch(
    theme: &'static Theme,
    id: impl Into<gpui::ElementId>,
    label: &'static str,
    enabled: bool,
) -> woven_ui::woven_primitives::controls::Switch {
    let id = id.into();
    woven_ui::skin::switch(id.clone(), enabled, theme.ink, move |on, progress| {
        woven_ui::settings::toggle(theme, on, progress)
            .relative()
            .children(woven_ui::probe::track_id(&id, label))
    })
    .label(label)
}

pub(crate) fn input(cx: &mut App, label: &'static str, hint: &'static str) -> Entity<TextInput> {
    cx.new(|cx| TextInput::new(hint, cx).spoken(label))
}
pub(crate) fn fill(field: &Entity<TextInput>, text: &str, window: &Window, cx: &mut App) {
    field.update(cx, |field, cx| {
        field.reset(text.to_owned().into(), window, cx)
    });
}

mod commands;
mod portable;

#[derive(Clone, Copy, PartialEq)]
enum ConnectionPage {
    List,
    Choose,
    Setup(usize),
    #[cfg(target_os = "macos")]
    Codex,
}

pub(super) struct Models {
    commands: commands::Commands,
    page: ConnectionPage,
    keep: bool,
    filter: Entity<TextInput>,
    name: Entity<TextInput>,
    base: Entity<TextInput>,
    key: Entity<TextInput>,
    model: Entity<TextInput>,
    expanded: Option<String>,
    removing: Option<String>,
    image: Entity<TextInput>,
    image_source: Option<String>,
    error: Option<&'static str>,
    portable: portable::Portable,
}

impl Models {
    fn key_field(cx: &mut Context<Self>) -> Entity<TextInput> {
        cx.new(|cx| {
            TextInput::new("API key, if required", cx)
                .spoken("API key")
                .secure(true)
        })
    }

    pub(super) fn leave(&mut self, cx: &mut Context<Self>) {
        self.reset_commands(cx);
        self.close_portable(true, cx);
        self.key = Self::key_field(cx);
        self.keep = false;
        self.page = ConnectionPage::List;
        self.removing = None;
        self.error = None;
        cx.notify();
    }

    pub fn new(cx: &mut Context<Self>) -> Self {
        let filter = input(
            cx,
            "Find a provider or model",
            "Search providers and models",
        );
        cx.observe(&filter, |_, _, cx| cx.notify()).detach();
        if let Some(agents) = agents::global(cx) {
            cx.observe(&agents, |_, _, cx| cx.notify()).detach();
        }
        let base = input(cx, "Server address", "https://host.example/v1");
        let key = Self::key_field(cx);
        Self {
            commands: Default::default(),
            page: ConnectionPage::List,
            keep: false,
            filter,
            name: input(cx, "Connection name", "Connection name"),
            base,
            key,
            model: input(
                cx,
                "Model ID",
                "Optional model ID · leave blank to discover",
            ),
            image: input(cx, "Image model", "Image model ID on this connection"),
            image_source: None,
            expanded: None,
            removing: None,
            error: None,
            portable: portable::Portable::new(cx),
        }
    }

    fn navigate(&mut self, page: ConnectionPage, window: &mut Window, cx: &mut Context<Self>) {
        self.page = page;
        self.removing = None;
        self.image_source = None;
        self.error = None;
        self.keep = false;
        fill(&self.key, "", window, cx);
        fill(&self.filter, "", window, cx);
        if page == ConnectionPage::Choose {
            window.focus(&self.filter.focus_handle(cx), cx);
        }
        cx.notify();
    }

    fn select(&mut self, preset: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.navigate(ConnectionPage::Setup(preset), window, cx);
        let (name, _, base) = PRESETS[preset];
        fill(
            &self.name,
            if name == "Custom" { "" } else { name },
            window,
            cx,
        );
        fill(&self.base, base, window, cx);
        fill(&self.model, "", window, cx);
        window.focus(&self.name.focus_handle(cx), cx);
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(agents) = agents::global(cx) else {
            return;
        };
        let ConnectionPage::Setup(preset) = self.page else {
            return;
        };
        if [&self.name, &self.base, &self.model, &self.key]
            .iter()
            .any(|e| e.read(cx).composing())
        {
            return;
        }
        let form = Connect {
            name: self.name.read(cx).text().into(),
            base: self.base.read(cx).text().into(),
            model: self.model.read(cx).text().into(),
            protocol: PRESETS[preset].1.into(),
            key: zeroize::Zeroizing::new(self.key.read(cx).text().into()),
            keep_key: self.keep,
        };
        match agents.update(cx, |agents, cx| agents.connect_model(form, cx)) {
            Ok(()) => self.navigate(ConnectionPage::List, window, cx),
            Err(why) => self.error = Some(why),
        }
        cx.notify();
    }

    fn form(&self, t: &'static Theme, _agents: &agents::Agents, cx: &Context<Self>) -> AnyElement {
        let cancel = button("model-cancel", t, "Cancel", Weight::Plain).on_press(
            cx.listener(|me, _, window, cx| me.navigate(ConnectionPage::List, window, cx)),
        );
        if self.page == ConnectionPage::Choose {
            let query = self.filter.read(cx).text().trim().to_lowercase();
            let mut local = Vec::new();
            let mut providers = Vec::new();
            for (index, &(name, kind, url)) in PRESETS.iter().enumerate() {
                let on_device = url.starts_with("http://");
                let category = if on_device {
                    "local"
                } else if kind == "compat" {
                    "compatible gateway"
                } else {
                    "api"
                };
                if !format!("{name} {url} {category}")
                    .to_lowercase()
                    .contains(&query)
                {
                    continue;
                }
                let hint = if url.is_empty() {
                    "OpenAI-compatible server"
                } else {
                    url
                };
                let row = disclosure(
                    t,
                    ("model-preset", index),
                    name,
                    Some(hint.to_owned()),
                    None,
                )
                .on_press(cx.listener(move |me, _, window, cx| me.select(index, window, cx)))
                .into_any_element();
                if on_device {
                    local.push(row);
                } else {
                    providers.push(row);
                }
            }
            #[cfg(target_os = "macos")]
            if !_agents
                .connections()
                .sources
                .iter()
                .any(|source| source.wire.id() == agents::model::codex::ID)
                && "chatgpt via codex openai".contains(&query)
            {
                providers.insert(
                    0,
                    disclosure(
                        t,
                        "model-preset-codex",
                        "ChatGPT via Codex",
                        Some("Session only".into()),
                        None,
                    )
                    .on_press(cx.listener(|me, _, window, cx| {
                        me.navigate(ConnectionPage::Codex, window, cx)
                    }))
                    .into_any_element(),
                );
            }
            return div()
                .flex()
                .flex_none()
                .flex_col()
                .gap(px(14.))
                .child(
                    line()
                        .child(div().flex_1().min_w_0().child(search_field(
                            t,
                            "model-search",
                            "Find a provider",
                            &self.filter,
                        )))
                        .child(cancel),
                )
                .when(local.is_empty() && providers.is_empty(), |view| {
                    view.child(note(
                        t,
                        "No matching providers. Try a name or server address.",
                    ))
                })
                .when(!local.is_empty(), |view| {
                    view.child(section(t, Some("Local servers"), local))
                })
                .when(!providers.is_empty(), |view| {
                    view.child(section(t, Some("Providers"), providers))
                })
                .into_any_element();
        }
        let change = button("model-change", t, "Change provider…", Weight::Plain).on_press(
            cx.listener(|me, _, window, cx| me.navigate(ConnectionPage::Choose, window, cx)),
        );
        #[cfg(target_os = "macos")]
        if self.page == ConnectionPage::Codex {
            let enabled = _agents.threads();
            return panel(t).child(line().child(heading("ChatGPT via Codex")).child(change))
                    .child(note(t,if enabled{concat!("Run the signed Codex CLI for this session. ", env!("PRODUCT_TITLE"), " uses a separate login and restricts tools, with no OS sandbox around the command. OpenAI receives reviewed prompts and tool results. The login ends on lock, disconnect or quit.")}else{"Enable tasks first. This connection uses the installed Codex CLI."}))
                    .children(self.error.map(|error|note(t,error)))
                    .child(line().justify_end().child(cancel)
                        .child(primary_action("model-codex",t,"Sign in with ChatGPT",None).disabled(!enabled || _agents.connections().saving())
                            .on_press(cx.listener(|me,_,window,cx|{
                                if let Some(a)=agents::global(cx){
                                    me.error=a.update(cx,|a,cx|a.connect_codex(cx)).err();
                                    if me.error.is_none(){me.navigate(ConnectionPage::List,window,cx);}
                                    cx.notify();
                                }
                            }))))
                    .into_any_element();
        }
        let ConnectionPage::Setup(preset) = self.page else {
            return cancel.into_any_element();
        };
        let (name, kind, base) = PRESETS[preset];
        let labeled = |id, label: &'static str, field_input| {
            line()
                .child(div().w(px(130.)).flex_none().child(note(t, label)))
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .child(field(t, id, label, field_input)),
                )
        };
        panel(t).child(line().child(heading(format!("Connect {name}"))).child(change))
            .when(base.starts_with("https://"), |view| view.child(note(t, "API billing is separate from a chat subscription.")))
            .child(labeled("model-name", "Connection name", &self.name))
            .when(kind == "compat", |view| view.child(labeled("model-base", "API base URL", &self.base)))
            .when(kind != "compat", |view| view.child(note(t, base)))
            .child(labeled("model-id", "Model ID", &self.model))
            .child(labeled("model-key", "API key", &self.key))
            .child(line().child(title("Save key on this device"))
                .child(setting_switch(t, "model-remember", "Save key on this device", self.keep)
                    .on_change(cx.listener(|me, on: &bool, _, cx| { me.keep = *on; cx.notify(); }))))
            .child(note(t, if self.keep { "Store this key in your system credential store." } else { "Keys are forgotten on quit. Keyless models stay connected." }))
            .child(note(t, "Connect requests a model list directly from this provider. Enter a model ID to skip discovery."))
            .children(self.error.map(|error|note(t,error)))
            .child(line().justify_end()
                .child(cancel)
                .child(primary_action("model-connect",t,"Connect",None).on_press(cx.listener(|me,_,win,cx|me.submit(win,cx)))))
            .into_any_element()
    }
}

impl Render for Models {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(window, cx);
        let Some(entity) = agents::global(cx) else {
            return note(t, "Model connections are unavailable in this window.").into_any_element();
        };
        let agents = entity.read(cx);
        let enabled = agents.threads();
        let links = agents.connections();
        let saving = links.saving();
        let status = links.message;
        let preferred = links.preferred.clone();
        let sources = links
            .sources
            .iter()
            .map(|s| (s.clone(), agents.model_connected(&s.id)))
            .collect::<Vec<_>>();
        let query = self.filter.read(cx).text().trim().to_lowercase();
        let mut root = div().flex().flex_col().gap(px(16.)).flex_none();
        if self.page != ConnectionPage::List {
            return root.child(self.form(t, agents, cx)).into_any_element();
        }
        let toggle = setting_switch(t, "model-enable", "Enable tasks and Ask", enabled).on_change(
            cx.listener(|me, on: &bool, _, cx| {
                me.reset_commands(cx);
                if let Some(state) = agents::global(cx) {
                    state.update(cx, |state, cx| state.set_threads(*on, cx));
                }
            }),
        );
        let about = if enabled {
            "Use your own models in New Tab and on pages."
        } else {
            "Turn on to use Ask and run tasks. Other apps have separate access."
        };
        let master = setting_row(
            t,
            "model-master",
            "Ask and tasks",
            Some(about.to_owned()),
            Some(icon(Icon::Agent, 18., t.ink2).into_any_element()),
            Some(toggle.into_any_element()),
        );
        root = root
            .child(section(t, None, vec![master.into_any_element()]))
            .children(status.map(|message| note(t, message)));
        let add = primary_action("model-add", t, "Add connection", Some(Icon::Plus))
            .disabled(saving)
            .on_press(
                cx.listener(|me, _, window, cx| me.navigate(ConnectionPage::Choose, window, cx)),
            );
        if sources.is_empty() && query.is_empty() {
            root = root.child(list_block(t).child(setting_row(
                t,
                "model-empty",
                "Connections",
                Some("Connect a provider or use a local model.".into()),
                Some(icon(Icon::Link, 18., t.ink2).into_any_element()),
                Some(add.into_any_element()),
            )));
        } else {
            root = root.child(
                line()
                    .child(div().min_w_0().flex_1().child(search_field(
                        t,
                        "model-search",
                        "Search connections and models",
                        &self.filter,
                    )))
                    .child(add),
            );
        }
        if links.signing_in() {
            root = root.child(line().justify_end().child(
                button("model-login-cancel", t, "Cancel sign-in", Weight::Quiet).on_press(
                    cx.listener(|_, _, _, cx| {
                        if let Some(a) = agents::global(cx) {
                            a.update(cx, |a, _| a.cancel_codex());
                        }
                    }),
                ),
            ));
        }
        let mut connections = Vec::new();
        for (index, (source, connected)) in sources.into_iter().enumerate() {
            let all = format!("{} {}", source.name, source.base)
                .to_lowercase()
                .contains(&query);
            let models = source
                .models
                .iter()
                .enumerate()
                .filter(|(_, m)| {
                    all || format!("{} {}", m.name, m.id)
                        .to_lowercase()
                        .contains(&query)
                })
                .collect::<Vec<_>>();
            if models.is_empty() && !all {
                continue;
            }
            let id = source.id.clone();
            let open = self.expanded.as_ref() == Some(&id) || (!query.is_empty() && !all);
            let removing = self.removing.as_ref() == Some(&id);
            let codex = source.wire.id() == agents::model::codex::ID;
            let detail = match (connected, source.storage) {
                (_, Storage::Disconnected) if links.removing(&id) => "Removing saved key",
                (_, Storage::Disconnected) => "Disconnected · key removal pending",
                (true, _) if codex => "Session only",
                (false, _) => "Key required",
                (true, Storage::Session) => "Session key",
                (true, Storage::Device) => "Saved key",
                (true, Storage::None) => "Keyless",
            };
            let count = source.models.len();
            let caption = format!(
                "{detail} · {count} {}",
                if count == 1 { "model" } else { "models" }
            );
            let header = disclosure(
                t,
                ("model-expand", index),
                source.name.clone(),
                Some(caption),
                Some(open),
            )
            .on_press(cx.listener({
                let id = id.clone();
                move |me, _, window, cx| {
                    me.removing = None;
                    me.image_source = None;
                    me.expanded = (!open).then(|| id.clone());
                    if open && !all {
                        fill(&me.filter, "", window, cx);
                    }
                    cx.notify();
                }
            }));
            if !open {
                connections.push(header.into_any_element());
                continue;
            }
            let mut item = div()
                .flex()
                .flex_col()
                .min_w_0()
                .gap(px(5.))
                .pb(px(10.))
                .child(header)
                .child(note(t, source.base.clone()));
            if !connected && source.storage != Storage::Disconnected && !links.removing(&id) {
                let name = source.name.clone();
                let url = source.base.clone();
                let preset = PRESETS
                    .iter()
                    .position(|(_, kind, base)| *kind == source.wire.id() && *base == source.base)
                    .unwrap_or(2);
                item = item.child(line().child(
                    button(("model-reconnect", index), t, "Reconnect", Weight::Quiet).on_press(
                        cx.listener(move |me, _, win, cx| {
                            me.select(preset, win, cx);
                            fill(&me.name, &name, win, cx);
                            fill(&me.base, &url, win, cx);
                        }),
                    ),
                ));
            }
            if removing {
                let id = id.clone();
                item=item.child(line().child(note(t,if codex{"Stop tasks and close this temporary sign-in?"}else if source.storage==Storage::None{"Stop tasks, end folder access and disconnect this model?"}else{"Stop tasks, end folder access and remove this connection and its key?"}))
                    .child(button(("model-confirm-remove",index),t,"Disconnect",Weight::Quiet).on_press(cx.listener(move|me,_,_,cx|{
                        me.removing=None;
                        if let Some(a)=agents::global(cx){a.update(cx,|a,cx|a.disconnect_model(&id,cx));}
                    }))));
            }
            if connected && enabled && matches!(source.wire.id(), "openai" | "compat") && !removing
            {
                let configure = self.image_source.as_ref() == Some(&id);
                let current = links
                    .image
                    .as_ref()
                    .filter(|(on, _)| on == &id)
                    .map(|p| p.1.clone())
                    .unwrap_or_default();
                let key = id.clone();
                item = item.child(
                    line().child(note(t, "Images API")).child(
                        button(
                            ("model-image", index),
                            t,
                            if configure {
                                "Cancel"
                            } else {
                                "Choose image model…"
                            },
                            Weight::Plain,
                        )
                        .on_press(cx.listener(move |me, _, window, cx| {
                            me.image_source = (!configure).then(|| key.clone());
                            me.error = None;
                            fill(&me.image, &current, window, cx);
                            if !configure {
                                window.focus(&me.image.focus_handle(cx), cx);
                            }
                            cx.notify();
                        })),
                    ),
                );
                if configure {
                    let key = id.clone();
                    item=item.child(note(t,"Use a model supporting the Images API with base64 PNG responses. The first generation tests compatibility."))
                        .child(field(t,"model-image-id","Model ID",&self.image))
                        .children(self.error.map(|e|note(t,e)))
                        .child(line().justify_end().child(button("model-image-apply",t,"Use for images",Weight::Quiet).disabled(saving)
                            .on_press(cx.listener(move|me,_,_,cx|{
                                let target=(key.clone(),me.image.read(cx).text().trim().to_string());
                                if let Some(a)=agents::global(cx){
                                    me.error=a.update(cx,|a,cx|a.set_destination(Purpose::Image,Some(target),cx)).err();
                                    if me.error.is_none(){me.image_source=None;}
                                    cx.notify();
                                }
                            }))));
                }
            }
            if !removing {
                let mut rows = div()
                    .id(("model-list", index))
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .max_h(px(246.))
                    .overflow_y_scroll();
                for (i, m) in models {
                    let choice = (id.clone(), m.id.clone());
                    let light = choice.clone();
                    let light_selected = links.light.as_ref() == Some(&light);
                    let selected = preferred.as_ref() == Some(&choice);
                    let detail = format!(
                        "{} tokens{}{}",
                        m.caps.context,
                        if m.caps.tools { " · tools" } else { "" },
                        if m.caps.images_in { " · vision" } else { "" }
                    );
                    rows = rows.child(
                        line()
                            .py(px(6.))
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .child(title(m.name.clone()))
                                    .child(note(t, detail)),
                            )
                            .child(
                                button(
                                    ("model-light", index * 256 + i),
                                    t,
                                    if light_selected {
                                        "✓ Light"
                                    } else {
                                        "Set light"
                                    },
                                    if light_selected {
                                        Weight::Quiet
                                    } else {
                                        Weight::Plain
                                    },
                                )
                                .disabled(
                                    codex || !connected || !enabled || light_selected || saving,
                                )
                                .on_press(cx.listener(
                                    move |_, _, _, cx| {
                                        if let Some(a) = agents::global(cx) {
                                            _ = a.update(cx, |a, cx| {
                                                a.set_destination(
                                                    Purpose::Light,
                                                    Some(light.clone()),
                                                    cx,
                                                )
                                            });
                                        }
                                    },
                                )),
                            )
                            .child(
                                button(
                                    ("model-default", index * 256 + i),
                                    t,
                                    if selected { "✓ Chat" } else { "Set chat" },
                                    if selected {
                                        Weight::Quiet
                                    } else {
                                        Weight::Plain
                                    },
                                )
                                .disabled(!connected || !enabled || selected)
                                .on_press(cx.listener(
                                    move |_, _, _, cx| {
                                        if let Some(a) = agents::global(cx) {
                                            a.update(cx, |a, cx| {
                                                a.prefer_model(Some(choice.clone()), cx)
                                            });
                                        }
                                    },
                                )),
                            ),
                    );
                }
                item = item.child(rows);
            }
            let disconnect = button(
                ("model-remove", index),
                t,
                if removing {
                    "Cancel"
                } else if source.storage == Storage::Disconnected {
                    "Retry removal"
                } else {
                    "Disconnect"
                },
                Weight::Plain,
            )
            .disabled(links.removing(&id))
            .on_press(cx.listener(move |me, _, _, cx| {
                me.removing = (!removing).then(|| id.clone());
                cx.notify();
            }));
            connections.push(
                item.child(line().justify_end().child(disconnect))
                    .into_any_element(),
            );
        }
        if !connections.is_empty() {
            root = root.child(section(t, Some("Connections"), connections));
        } else if !query.is_empty() {
            root = root.child(note(t, "No matching connections or models."));
        }
        if !links.sources.is_empty() && query.is_empty() {
            let show = |target: &(String, String)| {
                links.named(target).map_or_else(
                    || "Off".to_owned(),
                    |model| {
                        if agents.model_connected(&model.target.0) {
                            model.label()
                        } else {
                            format!("{} · disconnected", model.label())
                        }
                    },
                )
            };
            let chat = preferred
                .as_ref()
                .map_or_else(|| "Task default".to_owned(), show);
            let mut roles = vec![
                setting_row(
                    t,
                    "model-chat",
                    "Chat",
                    None,
                    None,
                    Some(note(t, chat).into_any_element()),
                )
                .into_any_element(),
            ];
            for (key, caption, purpose, picked) in [
                (
                    "model-clear-light",
                    "Light",
                    Purpose::Light,
                    links.light.as_ref(),
                ),
                (
                    "model-clear-image",
                    "Image",
                    Purpose::Image,
                    links.image.as_ref(),
                ),
            ] {
                let value = line()
                    .child(note(t, picked.map_or_else(|| "Off".to_owned(), show)).truncate())
                    .when(picked.is_some(), |row| {
                        row.child(
                            button(key, t, "Clear", Weight::Plain)
                                .disabled(saving)
                                .on_press(cx.listener(move |_, _, _, cx| {
                                    if let Some(state) = agents::global(cx) {
                                        _ = state.update(cx, |state, cx| {
                                            state.set_destination(purpose, None, cx)
                                        });
                                    }
                                })),
                        )
                    });
                let detail = (purpose == Purpose::Light)
                    .then(|| "Titles, summaries and memory drafts".to_owned());
                roles.push(
                    setting_row(
                        t,
                        caption,
                        caption,
                        detail,
                        None,
                        Some(value.into_any_element()),
                    )
                    .into_any_element(),
                );
            }
            root = root.child(section(t, Some("Model assignments"), roles));
        }
        if let Some(commands) = self.commands(t, agents, &query, cx) {
            root = root.child(commands);
        }
        if query.is_empty() {
            root = root.child(self.portable_section(t, cx));
        }
        root.into_any_element()
    }
}
