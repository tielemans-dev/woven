use super::*;
use crate::tokens::{desktop as type_size, radius};
use gpui::{FontWeight, KeyDownEvent, Render, Window, rgba};
use woven_ui::button::{Weight, button, icon_button};
use woven_ui::field::{knot, tier_label};
use woven_ui::icon::{Icon, icon};
use woven_ui::tokens::Theme;

impl Composer {
    pub(super) fn toggle(&mut self, menu: Menu, cx: &mut Context<Self>) {
        if self.sending {
            return;
        }
        if self.menu == Some(Menu::Research) {
            self.pause_research("Paused while research is closed.");
        }
        self.output = None;
        self.menu = (self.menu != Some(menu)).then_some(menu);
        self.review.window_image = None;
        self.review.image = None;
        if self.menu != Some(Menu::Offer) {
            self.offer = None;
        }
        self.mention = None;
        self.highlighted = 0;
        self.notice = None;
        self.focus = true;
        if self.menu == Some(Menu::Library(Material::Memory))
            && !self.private()
            && let Some(owner) = self.owner.upgrade()
            && owner.read(cx).ask_profile() == Some(self.scope.profile)
            && let Some(agents) = agents::global(cx)
        {
            let space = owner.read(cx).space;
            agents.update(cx, |a, cx| a.index_notes(space, None, cx));
        }
        if self.menu == Some(Menu::Models)
            && let Some(agents) = agents::global(cx)
        {
            self.sync_models(agents.read(cx));
        }
        cx.notify();
    }

    fn search_instead(&mut self, cx: &mut Context<Self>) {
        if self.sending || !self.active || !self.context_bar() || self.input.read(cx).composing() {
            return;
        }
        let owner = self.owner.clone();
        let profile = self.scope.profile;
        cx.defer(move |cx| {
            _ = owner.update(cx, |shell, cx| {
                if shell.ask_profile() == Some(profile) {
                    shell.search_web(cx);
                }
            })
        });
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.address_key(event, window, cx) {
            return;
        }
        if self.menu == Some(Menu::Offer) && event.keystroke.key != "escape" {
            return;
        }
        if self.menu == Some(Menu::Question) {
            self.question_key(event, cx);
            return;
        }
        if self.menu == Some(Menu::Document) {
            self.document_key(event, window, cx);
            return;
        }
        if self.menu == Some(Menu::Shared) {
            if event.keystroke.key == "escape" {
                self.back_from_links(window, cx);
                cx.stop_propagation();
            }
            return;
        }
        if self.menu == Some(Menu::Gallery) {
            if event.keystroke.key == "escape" {
                self.gallery_key(window, cx);
                cx.stop_propagation();
            }
            return;
        }
        if self.menu == Some(Menu::Research) {
            if event.keystroke.key == "escape"
                && !self.study.as_ref().is_some_and(|s| s.composing(cx))
            {
                self.leave_research(cx);
                cx.stop_propagation();
            }
            return;
        }
        if self
            .output
            .as_ref()
            .is_some_and(|o| o.editor.read(cx).composing())
            || self.input.read(cx).composing()
            || self.organize.read(cx).composing()
            || self
                .review
                .snapshot
                .as_ref()
                .is_some_and(|e| e.read(cx).composing())
        {
            return;
        }
        let key = &event.keystroke;
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        if !matches!(self.voice, voice::Voice::Off) {
            if key.key == "escape" {
                self.silence(cx);
            }
            if matches!(key.key.as_str(), "enter" | "escape") {
                cx.stop_propagation();
            }
            return;
        }
        match key.key.as_str() {
            "tab"
                if self.context_bar()
                    && self.menu.is_none()
                    && !key.modifiers.platform
                    && !key.modifiers.control =>
            {
                self.search_instead(cx)
            }
            "n" if self.small()
                && key.modifiers.secondary(cx)
                && key.modifiers.number_of_modifiers() == 1 =>
            {
                cx.defer(|cx| mini::select(None, cx))
            }
            "escape" if self.menu == Some(Menu::Speed) => self.toggle(Menu::Models, cx),
            "escape" if self.menu == Some(Menu::More) => self.toggle(Menu::Add, cx),
            "escape" if self.menu.is_some() => {
                self.output = None;
                self.review = Default::default();
                self.menu = None;
                self.offer = None;
                self.mention = None;
                self.focus = true;
                cx.notify();
            }
            "escape" => self.close(cx),
            "up" | "down"
                if matches!(
                    self.menu,
                    Some(Menu::Tabs | Menu::Project | Menu::Library(_))
                ) =>
            {
                let count = match self.menu {
                    Some(Menu::Project) => self.project_choices(cx).len(),
                    Some(Menu::Library(kind)) => {
                        self.choices(kind, cx).len() + self.shortcuts(kind, cx).len()
                    }
                    _ => self.candidates(cx).len(),
                }
                .max(1);
                self.highlighted =
                    (self.highlighted + if key.key == "down" { 1 } else { count - 1 }) % count;
                cx.notify();
            }
            "enter" if self.menu == Some(Menu::Queue) => self.save_queued(cx),
            "enter" if self.menu == Some(Menu::Rename) => self.organize(
                Organization::Rename(self.organize.read(cx).text().to_string()),
                cx,
            ),
            "enter" if matches!(self.menu, Some(Menu::Library(_))) => {
                if let Some(Menu::Library(kind)) = self.menu {
                    let commands = self.shortcuts(kind, cx);
                    if let Some(command) = commands.get(self.highlighted) {
                        self.choose_shortcut(*command, window, cx);
                    } else if let Some(pick) = self
                        .choices(kind, cx)
                        .get(self.highlighted - commands.len())
                        .cloned()
                    {
                        self.pick_material(pick, window, cx);
                    }
                }
            }
            "enter" if self.menu == Some(Menu::Project) => {
                if let Some(choice) = self.project_choices(cx).get(self.highlighted).cloned() {
                    self.select_project_text(choice, cx);
                }
            }
            "enter" if self.menu == Some(Menu::Tabs) => {
                if let Some(page) = self.candidates(cx).get(self.highlighted).cloned() {
                    self.pick(page, window, cx);
                }
            }
            "enter"
                if self.menu == Some(Menu::Confirm)
                    && key.modifiers.secondary(cx)
                    && key.modifiers.number_of_modifiers() == 1 =>
            {
                self.send(true, cx)
            }
            "up" if self.menu.is_none() && key.modifiers.control && !key.modifiers.platform => {
                self.recall(window, cx)
            }
            "enter" if self.menu.is_none() && key.modifiers.secondary(cx) && key.modifiers.alt => {
                self.quote_selection(window, cx)
            }
            "enter"
                if self.menu.is_none() && !key.modifiers.shift && key.modifiers.secondary(cx) =>
            {
                self.send_direction(false, true, cx)
            }
            "enter" if !key.modifiers.shift && self.menu.is_none() => self.send(false, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    pub(super) fn task(&self, action: TaskAction, cx: &mut Context<Self>) {
        let Some(id) = &self.agent else {
            return;
        };
        if let Some(agents) = agents::global(cx)
            && self
                .space(cx)
                .is_some_and(|s| agents.read(cx).task_in_profile(id, s))
        {
            agents.update(cx, |agents, cx| _ = agents.task_action(id, action, cx));
        }
    }

    fn top(&self, t: &'static Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let title = if self.small() {
            crate::product::MINI
        } else {
            crate::product::ASK
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(47.))
            .gap(px(7.))
            .px(px(14.))
            .child(knot(t.ink, 18.))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .when(self.small(), |s| {
                        s.on_mouse_down(MouseButton::Left, |_, window, _| {
                            window.start_window_move()
                        })
                    })
                    .child(self.title(cx).unwrap_or_else(|| title.into())),
            )
            .when(self.small(), |el| {
                el.child(
                    icon_button("mini-previous", t, Icon::ChevronLeft, "Previous session")
                        .on_press(cx.listener(|_, _, _, cx| cx.defer(|cx| mini::step(false, cx)))),
                )
                .child(
                    icon_button("mini-next", t, Icon::ChevronRight, "Next session")
                        .on_press(cx.listener(|_, _, _, cx| cx.defer(|cx| mini::step(true, cx)))),
                )
            })
            .child(
                icon_button("ask-history", t, Icon::History, "Task history").on_press(
                    cx.listener(|me, _, window, cx| me.open_manager(Menu::History, window, cx)),
                ),
            )
            .when(self.agent.is_some(), |header| {
                header.child(button("ask-manage", t, "•••", Weight::Plain).on_press(
                    cx.listener(|me, _, window, cx| me.open_manager(Menu::Manage, window, cx)),
                ))
            })
            .when(self.agent.is_some(), |header| {
                header.child(
                    button("ask-details", t, "Activity", Weight::Plain)
                        .on_press(cx.listener(|me, _, _, cx| me.details(cx))),
                )
            })
            .when(!self.full() || self.small(), |header| {
                header.child(
                    icon_button("ask-new", t, Icon::Plus, "Start a new task").on_press(
                        cx.listener(|me, _, window, cx| {
                            if me.small() {
                                cx.defer(|cx| mini::select(None, cx));
                                return;
                            }
                            if me.document.is_none()
                                && me.study.is_none()
                                && me.input.read(cx).text().is_empty()
                                && me.attached.is_empty()
                                && me.pages.is_empty()
                                && me.materials.is_empty()
                                && me.message.is_none()
                            {
                                me.discard(window, cx);
                            } else {
                                me.toggle(Menu::Discard, cx);
                            }
                        }),
                    ),
                )
            })
            .child(
                icon_button("ask-close", t, Icon::Close, "Close")
                    .on_press(cx.listener(|me, _, _, cx| me.close(cx))),
            )
    }

    fn discard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.invalidate();
        self.side = None;
        self.selection.clear();
        self.study = None;
        self.document = None;
        self.response = None;
        self.expanded.clear();
        self.review = Default::default();
        self.output = None;
        self.mention = None;
        self.clear = None;
        self.previous.clear();
        self.attached.clear();
        self.offer = None;
        self.message = None;
        self.materials.clear();
        self.pages.clear();
        self.input
            .update(cx, |input, cx| input.reset("".into(), window, cx));
        self.menu = None;
        self.notice = None;
        if matches!(self.scope.origin, Origin::Task(_)) {
            let owner = self.owner.clone();
            cx.defer(move |cx| {
                _ = owner.update(cx, |shell, cx| {
                    shell.run(crate::shell::Command::NewTask, "conversation", cx)
                })
            });
            return;
        }
        self.manual = false;
        self.speed = None;
        self.agent = None;
        self.focus = true;
        cx.notify();
    }

    pub(super) fn show_access(&self, cx: &App) -> bool {
        self.agent.as_ref().is_none_or(|id| {
            self.space(cx)
                .zip(agents::global(cx))
                .is_some_and(|(s, a)| a.read(cx).task_access(id, s))
        })
    }

    fn menu_view(
        &self,
        t: &'static Theme,
        menu: Menu,
        height: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = match menu {
            Menu::Add => "ask-add-options",
            Menu::More => "ask-more-options",
            _ => "ask-choices",
        };
        let body = div()
            .id(id)
            .w_full()
            .max_h(px(240.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(5.))
            .rounded(px(radius::ROW))
            .border_1()
            .border_color(rgba(t.hair))
            .bg(rgba(t.page))
            .shadow(woven_ui::glass::lifted(t))
            .p(px(9.));
        let body=match menu {
            Menu::Tabs=>{
                let tabs=self.candidates(cx);
                let (current,locations)=self.owner.upgrade().map(|owner|{
                    let shell=owner.read(cx);
                    (shell.selected,shell.tab_labels(true))
                }).unwrap_or_default();
                body.child(div().px(px(5.)).text_size(px(type_size::DETAIL)).text_color(rgba(t.ink3))
                    .child(if tabs.is_empty(){"No more readable tabs"}else{"Attach page text"}))
                    .children(tabs.into_iter().enumerate().map(|(i,page)|{
                        let id=gpui::ElementId::from(("ask-tab",page.tab));
                        let detail=match locations.get(&page.tab){
                            Some(place)=>format!("{} · {place}",page.site),
                            None=>page.site.clone(),
                        };
                        let active=current==page.tab;
                        let label=format!("{} · {detail}{}",page.title,if active{" · Current"}else{""});
                        div().id(id.clone()).relative().role(gpui::Role::Button).aria_label(label.clone())
                            .children(woven_ui::probe::track_id(&id,label)).flex().flex_none().items_center().gap(px(7.))
                            .p(px(6.)).rounded(px(radius::CONTROL)).when(i==self.highlighted,|row|row.bg(rgba(t.fill2)))
                            .hover(|row|row.bg(rgba(t.fill)))
                            .child(icon(Icon::Globe,14.,t.ink3))
                            .child(div().min_w_0().flex_1().child(div().truncate().child(page.title.clone()))
                                .child(div().truncate().text_size(px(type_size::CAPTION)).text_color(rgba(t.ink3)).child(detail)))
                            .when(active,|row|row.child("Current"))
                            .on_click(cx.listener(move|me,_,win,cx|me.pick(page.clone(),win,cx)))
                    }))
            }
            Menu::Switch=>body.child(self.model_review(t,cx)),
            Menu::Queue=>body.child(self.queued_editor(t,cx)),
            Menu::Inspect(at)=>{
                let pick=self.materials.get(at);
                let text=pick.and_then(|p|{
                    let owner=self.owner.upgrade()?;
                    if owner.read(cx).ask_profile()!=Some(self.scope.profile) || self.private(){return None;}
                    let agents=agents::global(cx)?;
                    agents.read(cx).material(owner.read(cx).space,p).ok().map(str::to_owned)
                });
                body.child(div().flex().flex_none().items_center()
                    .child(div().min_w_0().flex_1().truncate().child(pick.map(Pick::label).unwrap_or_default()))
                    .child(button("ask-item-done",t,"Done",Weight::Quiet).on_press(cx.listener(move|me,_,_,cx|me.toggle(Menu::Inspect(at),cx)))))
                    .child(div().flex_none().text_size(px(type_size::DETAIL)).child(text.unwrap_or_else(||"This item changed or is no longer available. Remove it before sending.".into())))
            }
            Menu::Preview(at)=>body.child(self.attachment_preview(t,at,cx)),
            Menu::WindowImage=>body.max_h(px(342.)).child(self.window_image_view(t,cx)),
            Menu::Offer=>body.max_h(px(375.)).child(self.offer_view(t,cx)),
            Menu::Message=>body.child(self.message_view(t,cx)),
            Menu::Link=>body.child(div().font_weight(FontWeight::SEMIBOLD).child("Open this link in a new tab?"))
                .child(div().text_size(px(type_size::DETAIL)).line_height(px(type_size::DETAIL_LINE)).child(self.link.clone().unwrap_or_default()))
                .child(div().flex().justify_end().child(button("ask-cancel",t,"Cancel",Weight::Plain).on_press(cx.listener(|me,_,_,cx|me.toggle(Menu::Link,cx))))
                    .child(button("ask-visit",t,"Open link",Weight::Quiet).on_press(cx.listener(|me,_,_,cx|me.visit_link(cx))))),
            Menu::Research|Menu::Gallery|Menu::Shared|Menu::Document|Menu::Question=>body,
            Menu::Output=>body.max_h(px(375.)).child(self.output_view(t,cx)),
            Menu::Export=>body.max_h(px(375.)).child(self.export_controls(t,cx)),
            Menu::Delete|Menu::Manage|Menu::Rename|Menu::Move|Menu::Archive|Menu::History=>body.child(self.management(t,menu,cx)),
            Menu::Compact=>body.child(self.compact_review(t,cx)),
            Menu::Library(kind)=>{
                let choices=self.choices(kind,cx);
                let commands=self.shortcuts(kind,cx);
                let enabled=kind!=Material::Memory || self.owner.upgrade().zip(agents::global(cx)).is_some_and(|(o,a)|a.read(cx).memories_on(o.read(cx).space));
                body.child(div().px(px(6.)).text_size(px(type_size::DETAIL)).text_color(rgba(t.ink3))
                    .child(if !commands.is_empty(){"Task commands and skills".to_owned()}else if !enabled{"Memories in Ask are off in Settings.".to_owned()}else if choices.is_empty(){format!("No matching {}. Add one in Settings.",kind.name().to_lowercase())}else{format!("Choose a {} to share",kind.name().to_lowercase())}))
                    .children(commands.iter().enumerate().map(|(i,command)|self.shortcut_row(*command,i,t,cx)))
                    .children(choices.into_iter().enumerate().map(|(i,choice)|{
                        let label=choice.name.clone();
                        button(("ask-pick",i),t,label,if commands.len()+i==self.highlighted{Weight::Quiet}else{Weight::Plain})
                            .on_press(cx.listener(move|me,_,win,cx|me.pick_material(choice.clone(),win,cx)))
                    }))
            }
            Menu::Groups=>body.child(self.tab_groups(t,cx)),
            Menu::Group(id)=>body.child(self.preview_group(id,t,cx)),
            Menu::Project=>body.child(self.project_menu(t,cx)),
            Menu::Add=>body.items_start().max_h(px(if self.small(){240.}else{312.}))
                .when(self.context_bar() && self.has_context_draft(cx),|el|el.child(button("ask-forget-context",t,"Discard draft…",Weight::Plain).on_press(cx.listener(|me,_,_,cx|me.toggle(Menu::Discard,cx)))))
                .child(button("ask-files",t,"Attach files or images…",Weight::Plain).on_press(cx.listener(|me,_,_,cx|me.choose_files(false,cx))))
                .when(!self.private() && self.show_access(cx),|el|el.child(button("ask-window-image",t,"Window image…",Weight::Plain).on_press(cx.listener(|me,_,_,cx|me.toggle(Menu::WindowImage,cx)))))
                .child(button("ask-folder",t,"Add files from a folder…",Weight::Plain).on_press(cx.listener(|me,_,_,cx|me.choose_files(true,cx))))
                .when(self.selected_project(cx).is_some(),|el|el.child(button("ask-project-files",t,"From this project…",Weight::Plain).on_press(cx.listener(|me,_,_,cx|me.toggle(Menu::Project,cx)))))
                .child(button("ask-projects",t,"Project instructions",Weight::Plain).on_press(cx.listener(|me,_,_,cx|me.toggle(Menu::Library(Material::Project),cx))))
                .when(self.show_access(cx),|el|el.child(button("ask-access",t,"Task access…",Weight::Plain).on_press(cx.listener(|me,_,_,cx|me.toggle(Menu::Access,cx)))))
                .when(!self.private(),|el|el.child(button("ask-document",t,if self.document.is_some(){"Reopen document…"}else{"Open a document…"},Weight::Plain).on_press(cx.listener(|me,_,window,cx|me.open_document(window,cx)))))
                .child(button("ask-more",t,"More tools…",Weight::Plain).on_press(cx.listener(|me,_,_,cx|me.toggle(Menu::More,cx))))
                .child(div().px(px(8.)).text_color(rgba(t.ink2)).text_size(px(type_size::DETAIL)).line_height(px(type_size::CAPTION_LINE))
                    .child(sources::limits(self.model.as_ref().map(|m|m.images)))),
            Menu::More=>body.items_start().max_h(px(if self.small(){240.}else{350.}))
                .child(button("ask-back",t,"Back to attachments",Weight::Plain).on_press(cx.listener(|me,_,_,cx|me.toggle(Menu::Add,cx))))
                .when(self.study.is_some() || self.research_model(cx).is_some(),|el|el.child(button("ask-research",t,if self.study.is_some(){"Reopen research…"}else{"Research with sources…"},Weight::Plain).on_press(cx.listener(|me,_,window,cx|me.open_research(window,cx)))))
                .child(button("ask-create",t,"Create image or text…",Weight::Plain).on_press(cx.listener(|me,_,window,cx|me.open_output(window,cx))))
                .when(!self.private(),|el|el.child(button("ask-outputs",t,"Saved outputs…",Weight::Plain).on_press(cx.listener(|me,_,window,cx|me.open_gallery(window,cx)))))
                .when(!self.private(),|el|el.child(button("ask-shared",t,"Shared task links…",Weight::Plain).on_press(cx.listener(|me,_,window,cx|me.open_links(false,window,cx)))))
                .child(button("ask-draft",t,"Review a draft…",Weight::Plain).on_press(cx.listener(|me,_,window,cx|me.prepare_draft(None,window,cx))))
                .child(button("ask-groups",t,"Tab group",Weight::Plain).on_press(cx.listener(|me,_,_,cx|me.toggle(Menu::Groups,cx))))
                .child(button("ask-memories",t,"Memory",Weight::Plain).on_press(cx.listener(|me,_,_,cx|me.toggle(Menu::Library(Material::Memory),cx))))
                .child(button("ask-skills",t,"Skill   /",Weight::Plain).on_press(cx.listener(|me,_,_,cx|me.toggle(Menu::Library(Material::Skill),cx))))
                .when(!self.private() && !self.full(),|el|el.child(div().px(px(8.)).text_color(rgba(t.ink3)).text_size(px(type_size::DETAIL)).line_height(px(type_size::CAPTION_LINE))
                    .child("To attach one email or message, select it on the page, then choose Ask about message."))),
            Menu::Speed=>body.child(self.speed_menu(t,cx)),
            Menu::Models=>body.items_start()
                .when(self.model.as_ref().is_some_and(|m|!m.speeds.is_empty()),|body|body.child(
                    button("ask-speed",t,format!("Response speed · {}…",self.speed.as_ref().map_or("Default",ServiceTier::name)),Weight::Plain)
                        .on_press(cx.listener(|me,_,_,cx|me.toggle(Menu::Speed,cx)))))
                .children(self.models.iter().cloned().enumerate().map(|(i,model)|{
                let selected=self.model.as_ref()==Some(&model);
                button(("ask-model-choice",i),t,model.name.clone(),if selected{Weight::Quiet}else{Weight::Plain})
                    .on_press(cx.listener(move|me,_,_,cx|me.pick_model(model.clone(),cx)))
            })).child(button("ask-connect",t,"Connect a model…",Weight::Plain).on_press(cx.listener(|me,_,_,cx|me.show_settings(cx)))),
            Menu::Effort=>body.items_start()
                .child(div().px(px(6.)).text_size(px(type_size::DETAIL)).text_color(rgba(t.ink2)).child("Reasoning effort"))
                .children(std::iter::once(None).chain(self.model.iter().flat_map(|m|m.efforts.iter().copied().map(Some))).enumerate().map(|(i,effort)|{
                button(("ask-reasoning",i),t,effort.map_or_else(||"Default".into(),model_menu::effort_name),if self.effort==effort{Weight::Quiet}else{Weight::Plain})
                    .on_press(cx.listener(move|me,_,_,cx|{
                        if let Some(id)=&me.agent{
                            if !agents::global(cx).is_some_and(|a|a.read(cx).can_edit_model(id)){return;}
                            me.task(TaskAction::PickEffort(effort.map(String::from)),cx);
                        }
                        me.effort=effort;me.menu=None;me.focus=true;cx.notify();
                    }))
            })),
            Menu::Access|Menu::Raise(..)|Menu::Folders|Menu::Grant(..)=>body.child(self.access_menu(t,menu,cx)),
            Menu::Confirm=>return self.sharing_review(t,height,cx),
            Menu::Discard=>body.child(self.reset_question(cx))
                .child(div().flex().justify_end()
                    .child(button("ask-cancel",t,"Cancel",Weight::Plain).on_press(cx.listener(|me,_,_,cx|me.toggle(Menu::Discard,cx))))
                    .child(button("ask-discard",t,"Start fresh",Weight::Quiet).on_press(cx.listener(|me,_,win,cx|{
                        if me.menu==Some(Menu::Discard) && !me.input.read(cx).composing() && me.draft_owner(cx).is_ok() {me.discard(win,cx);}
                    })))),
        };
        body.when(self.small() && menu != Menu::Output, |el| {
            el.max_h(px((height - 176.).clamp(94., 240.)))
        })
        .into_any_element()
    }

    fn sharing_review(&self, t: &'static Theme, height: f32, cx: &Context<Self>) -> AnyElement {
        let model = self
            .model
            .as_ref()
            .map_or("the selected model", |m| m.name.as_str());
        let labels = self
            .pages
            .iter()
            .map(|p| format!("{} · {}", p.site, p.title))
            .chain(self.attached.iter().map(|f| f.label()))
            .chain(self.materials.iter().map(|m| m.label()))
            .chain(self.message.iter().map(|m| m.label()));
        let count = self.pages.len()
            + self.attached.len()
            + self.materials.len()
            + usize::from(self.message.is_some());
        let summary = if count == 1 {
            "1 attachment".into()
        } else {
            format!("{count} attachments")
        };
        let rows = if !self.small() {
            5.
        } else if height < 350. {
            2.
        } else {
            3.
        };
        let limit = if self.pages.is_empty() {
            "160 KB text limit"
        } else {
            "64 KB per page, 160 KB text limit"
        };
        div()
            .w_full()
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(7.))
            .p(px(12.))
            .rounded(px(radius::ROW))
            .border_1()
            .border_color(rgba(t.hair))
            .bg(rgba(t.page))
            .shadow(woven_ui::glass::lifted(t))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format!("Share with {model}?")),
            )
            .child(
                div()
                    .text_size(px(type_size::DETAIL))
                    .text_color(rgba(t.ink2))
                    .line_height(px(type_size::DETAIL_LINE))
                    .child(format!("{summary} · {limit}")),
            )
            .child(
                div()
                    .id("ask-review-items")
                    .overflow_y_scroll()
                    .max_h(px(type_size::SUMMARY_LINE * rows))
                    .text_size(px(type_size::ACTION))
                    .line_height(px(type_size::SUMMARY_LINE))
                    .children(labels.enumerate().map(|(index, label)| {
                        let id = gpui::ElementId::from(("ask-included", index));
                        div()
                            .relative()
                            .min_w_0()
                            .truncate()
                            .children(woven_ui::probe::track_id(&id, label.clone()))
                            .child(label)
                    })),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .justify_end()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        button("ask-cancel", t, "Cancel", Weight::Plain)
                            .on_press(cx.listener(|me, _, _, cx| me.toggle(Menu::Confirm, cx))),
                    )
                    .child(
                        button("ask-confirm", t, "Share and send", Weight::Quiet)
                            .on_press(cx.listener(|me, _, _, cx| me.send(true, cx))),
                    ),
            )
            .into_any_element()
    }

    fn editor(
        &self,
        t: &'static Theme,
        busy: bool,
        height: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.menu == Some(Menu::Question)
            && let Some(view) = self.question_view(t, cx)
        {
            return view;
        }
        if self.menu == Some(Menu::Output) {
            return div()
                .w_full()
                .max_w(px(730.))
                .child(self.menu_view(t, Menu::Output, height, cx))
                .into_any_element();
        }
        let popup = self.menu.map(|m| self.menu_view(t, m, height, cx));
        let compact = self.small() && self.menu.is_some();
        if let Some(id) = &self.agent
            && let Some(a) = agents::global(cx)
            && a.read(cx).task(id).is_some_and(|task| task.worker_run())
        {
            return div()
                .w_full()
                .max_w(px(730.))
                .flex()
                .flex_none()
                .flex_col()
                .gap(px(8.))
                .children(popup)
                .child(
                    div()
                        .relative()
                        .children(woven_ui::probe::track(
                            "worker-read-only",
                            "One-time worker run",
                        ))
                        .text_color(rgba(t.ink2))
                        .text_size(px(type_size::DETAIL))
                        .child("One-time worker run · Review another run in Routines."),
                )
                .into_any_element();
        }
        let chip = |id: gpui::ElementId, label: String, source: u8, index: usize| {
            let mut item = div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(4.))
                .max_w_full()
                .h(px(26.))
                .rounded(px(radius::CONTROL))
                .pl(px(6.))
                .pr(px(2.))
                .text_size(px(type_size::DETAIL))
                .bg(rgba(t.fill));
            if matches!(source, 1..=3) {
                let preview = gpui::ElementId::from((
                    match source {
                        2 => "ask-inspect",
                        3 => "ask-message",
                        _ => "ask-preview",
                    },
                    index,
                ));
                let image = source == 1
                    && self
                        .attached
                        .get(index)
                        .is_some_and(|f| matches!(f.source, Attachment::Image(_)));
                item = item.child(
                    div()
                        .id(preview.clone())
                        .relative()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(5.))
                        .role(gpui::Role::Button)
                        .aria_label(format!("Preview {label}"))
                        .children(woven_ui::probe::track_id(&preview, "Preview attachment"))
                        .hover(|s| s.bg(rgba(t.fill2)))
                        .child(icon(
                            if image {
                                Icon::Camera
                            } else if source == 3 {
                                Icon::Log
                            } else {
                                Icon::Info
                            },
                            13.,
                            t.ink2,
                        ))
                        .child(div().truncate().min_w_0().child(label.clone()))
                        .on_click(cx.listener(move |me, _, _, cx| match source {
                            1 => me.preview(index, cx),
                            3 => me.toggle(Menu::Message, cx),
                            _ => me.toggle(Menu::Inspect(index), cx),
                        })),
                );
            } else {
                item = item
                    .child(icon(
                        if source == 0 {
                            Icon::Globe
                        } else {
                            Icon::Folder
                        },
                        13.,
                        t.ink2,
                    ))
                    .child(div().min_w_0().truncate().child(label.clone()));
            }
            item.child(
                div()
                    .id(id.clone())
                    .relative()
                    .role(gpui::Role::Button)
                    .aria_label(format!("Remove {label}"))
                    .children(woven_ui::probe::track_id(&id, label))
                    .flex_none()
                    .size(px(22.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(radius::CONTROL))
                    .hover(|s| s.bg(rgba(t.fill2)))
                    .child(icon(Icon::Close, 11., t.ink3))
                    .on_click(cx.listener(move |me, _, _, cx| {
                        if me.sending {
                            return;
                        }
                        if source == 0 {
                            if index < me.pages.len() {
                                me.pages.remove(index);
                            }
                        } else if source == 2 {
                            if index < me.materials.len() {
                                me.materials.remove(index);
                            }
                        } else if source == 3 {
                            me.message = None;
                        } else if index < me.attached.len() {
                            me.attached.remove(index);
                            me.review.image = None;
                        }
                        me.menu = None;
                        me.notice = None;
                        me.focus = true;
                        me.invalidate();
                        cx.notify();
                    })),
            )
        };
        let pages = self.pages.iter().enumerate().map(|(i, p)| {
            chip(
                ("ask-reference", p.tab).into(),
                format!("{} · {}", p.site, p.title),
                0,
                i,
            )
        });
        let files = self
            .attached
            .iter()
            .enumerate()
            .map(|(i, file)| chip(("ask-file", i).into(), file.label(), 1, i));
        let materials = self
            .materials
            .iter()
            .enumerate()
            .map(|(i, item)| chip(("ask-item", i).into(), item.label(), 2, i));
        let message = self
            .message
            .as_ref()
            .map(|m| chip("ask-message-remove".into(), m.label(), 3, 0));
        let model = self.model.as_ref();
        let label = model.map_or_else(
            || {
                if self.models.is_empty() {
                    "Connect a model"
                } else {
                    "Choose a model"
                }
            },
            |m| m.name.as_str(),
        );
        let label = self.speed.as_ref().map_or_else(
            || label.to_owned(),
            |speed| format!("{} · {label}", speed.name()),
        );
        let access = self.show_access(cx);
        let selectable = self
            .agent
            .as_ref()
            .is_none_or(|id| agents::global(cx).is_some_and(|a| a.read(cx).can_edit_model(id)));
        let folder = self.agent.as_ref().and_then(|id| {
            let session = agents::global(cx)?
                .read(cx)
                .folder_session(id, self.space(cx)?)?;
            let level = if session.writable {
                "Reviewed edits"
            } else {
                "Read only"
            };
            Some(format!(
                "{} · {level}",
                agents::files::shown_name(session.path())
            ))
        });
        let context = self.context_bar();
        let footer = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(4.))
            .when(context, |row| {
                row.child(
                    icon_button("ask-history", t, Icon::History, "Task history").on_press(
                        cx.listener(|me, _, window, cx| me.open_manager(Menu::History, window, cx)),
                    ),
                )
                .child(
                    icon_button("ask-close", t, Icon::Close, "Close")
                        .on_press(cx.listener(|me, _, _, cx| me.close(cx))),
                )
            })
            .when(!access, |row| {
                row.child(
                    div()
                        .flex_none()
                        .text_color(rgba(t.ink2))
                        .text_size(px(type_size::DETAIL))
                        .child("Text only"),
                )
            })
            .when(access, |row| {
                row.child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .child(
                            icon_button("ask-add", t, Icon::Plus, "Attachments and tools")
                                .on_press(cx.listener(|me, _, _, cx| me.toggle(Menu::Add, cx))),
                        )
                        .child(
                            button("ask-mention", t, "@", Weight::Plain)
                                .on_press(cx.listener(|me, _, _, cx| me.toggle(Menu::Tabs, cx))),
                        ),
                )
            })
            .child(
                div()
                    .id("ask-model")
                    .role(gpui::Role::Button)
                    .aria_label("Choose model")
                    .relative()
                    .children(woven_ui::probe::track("ask-model", label.to_string()))
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(px(3.))
                    .h(px(28.))
                    .px(px(6.))
                    .rounded(px(radius::CONTROL))
                    .hover(|s| s.bg(rgba(t.fill)))
                    .text_color(rgba(t.ink2))
                    .text_size(px(type_size::DETAIL))
                    .child(div().truncate().min_w_0().child(label.to_string()))
                    .child(icon(
                        if !selectable {
                            Icon::ExternalLink
                        } else {
                            Icon::ChevronDown
                        },
                        11.,
                        t.ink3,
                    ))
                    .on_click(cx.listener(move |me, _, _, cx| {
                        if !selectable {
                            me.details(cx)
                        } else {
                            me.toggle(Menu::Models, cx)
                        }
                    })),
            )
            .when(
                selectable && model.is_some_and(|m| !m.efforts.is_empty()),
                |row| {
                    row.child(
                        button(
                            "ask-effort",
                            t,
                            self.effort
                                .map_or_else(|| "Default".into(), model_menu::effort_name),
                            Weight::Plain,
                        )
                        .on_press(cx.listener(|me, _, _, cx| me.toggle(Menu::Effort, cx))),
                    )
                },
            )
            .when(access, |row| {
                row.child(
                    button("ask-tier", t, tier_label(self.tier), Weight::Plain)
                        .on_press(cx.listener(|me, _, _, cx| me.toggle(Menu::Access, cx))),
                )
            })
            .when(busy, |row| {
                row.child(
                    button(
                        "ask-queue",
                        t,
                        if self.now { "Now" } else { "After" },
                        Weight::Plain,
                    )
                    .on_press(cx.listener(|me, _, _, cx| {
                        me.now = !me.now;
                        cx.notify();
                    })),
                )
            })
            .map(|row| {
                #[cfg(any(target_os = "macos", target_os = "linux"))]
                let row = row.when(!self.private(), |row| {
                    row.child(
                        icon_button("ask-voice", t, Icon::Mic, "Dictate")
                            .disabled(self.sending)
                            .on_press(cx.listener(|me, _, _, cx| me.dictate(cx))),
                    )
                });
                row
            })
            .when(!context, |row| {
                row.child(
                    div().flex_none().rounded_full().bg(rgba(t.fill2)).child(
                        icon_button("ask-send", t, Icon::ArrowUp, "Send")
                            .disabled(!self.ready_to_send(cx))
                            .on_press(cx.listener(|me, _, _, cx| me.send(false, cx))),
                    ),
                )
            });
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        let footer = if matches!(self.voice, voice::Voice::Off) {
            footer.into_any_element()
        } else {
            self.voice_view(t, cx)
        };
        let input = div()
            .id("ask-input")
            .relative()
            .children(woven_ui::probe::track("ask-input", "Message"))
            .min_h(px(if compact || context { 28. } else { 56. }))
            .when(compact, |el| {
                el.flex().flex_col().h(px(28.)).overflow_hidden()
            })
            .text_size(px(if context {
                woven_ui::tokens::text::FIELD
            } else {
                type_size::PROMPT
            }))
            .line_height(px(type_size::PROSE_LINE))
            .px(px(5.))
            .child(self.input.clone());
        let input = if context {
            let weak = cx.weak_entity();
            let ready = self.ready_to_send(cx);
            let send = woven_ui::field::send_control(t, ready)
                .on_press(cx.listener(|me, _, _, cx| me.send(false, cx)));
            woven_ui::field::ask_draft(t, input, self.input.focus_handle(cx), move |mode, cx| {
                if mode == woven_ui::field::FieldMode::Search {
                    _ = weak.update(cx, |me, cx| me.search_instead(cx));
                }
            })
            .child(
                div()
                    .relative()
                    .flex_none()
                    .children(woven_ui::probe::track("ask-send", "Send"))
                    .child(send),
            )
            .into_any_element()
        } else {
            input.into_any_element()
        };
        div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(9.))
            .w_full()
            .max_w(px(if context { 720. } else { 730. }))
            .children(popup)
            .children(self.question_bar(t, cx))
            .when_some(self.suggestion(cx), |el, skill| {
                el.child(
                    div()
                        .flex()
                        .gap(px(5.))
                        .items_center()
                        .text_color(rgba(t.ink2))
                        .text_size(px(type_size::DETAIL))
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .truncate()
                                .child(format!("Suggested skill · {}", skill.name)),
                        )
                        .child(
                            button("ask-suggested-skill", t, "Attach", Weight::Plain).on_press(
                                cx.listener(move |me, _, window, cx| {
                                    me.pick_material(skill.clone(), window, cx)
                                }),
                            ),
                        ),
                )
            })
            .children(self.notice.clone().map(|note| {
                div()
                    .text_size(px(type_size::ACTION))
                    .line_height(px(type_size::DETAIL_LINE))
                    .text_color(rgba(t.ink2))
                    .px(px(5.))
                    .child(note)
            }))
            .when_some(self.replacement(cx), |el, (index, page)| {
                el.child(
                    div()
                        .flex()
                        .min_w_0()
                        .items_center()
                        .gap(px(6.))
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .truncate()
                                .text_size(px(type_size::DETAIL))
                                .child(format!("{} · {}", page.site, page.title)),
                        )
                        .child(
                            button("ask-reattach", t, "Use current page", Weight::Quiet).on_press(
                                cx.listener(move |me, _, _, cx| me.reattach(index, &page, cx)),
                            ),
                        ),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w_full()
                    .gap(px(9.))
                    .when(!context, |el| {
                        el.bg(rgba(t.lift))
                            .rounded(px(radius::PANEL))
                            .border_1()
                            .border_color(rgba(t.hair))
                            .shadow(woven_ui::glass::lifted(t))
                            .p(px(11.))
                    })
                    .when_some(folder, |el, label| {
                        el.child(
                            div()
                                .id("ask-active-folder")
                                .role(gpui::Role::Button)
                                .aria_label("Review folder access")
                                .children(woven_ui::probe::track(
                                    "ask-active-folder",
                                    "Review folder access",
                                ))
                                .flex()
                                .min_w_0()
                                .items_center()
                                .gap(px(5.))
                                .rounded(px(radius::CONTROL))
                                .px(px(5.))
                                .py(px(2.))
                                .text_size(px(type_size::DETAIL))
                                .text_color(rgba(t.ink2))
                                .hover(|s| s.bg(rgba(t.fill)))
                                .child(icon(Icon::Folder, 13., t.ink2))
                                .child(div().min_w_0().truncate().child(label))
                                .child(icon(Icon::ChevronDown, 11., t.ink3))
                                .on_click(cx.listener(|me, _, _, cx| me.toggle(Menu::Access, cx))),
                        )
                    })
                    .when(
                        !compact
                            && (!self.pages.is_empty()
                                || !self.attached.is_empty()
                                || !self.materials.is_empty()
                                || self.message.is_some()),
                        |el| {
                            el.child(
                                div()
                                    .id("ask-context")
                                    .flex()
                                    .flex_wrap()
                                    .gap(px(5.))
                                    .max_h(px(if self.small() && height < 380. {
                                        57.
                                    } else {
                                        100.
                                    }))
                                    .overflow_y_scroll()
                                    .children(message)
                                    .children(pages)
                                    .children(files)
                                    .children(materials),
                            )
                        },
                    )
                    .child(input)
                    .child(
                        div()
                            .when(context, |row| {
                                row.mx_auto()
                                    .w_full()
                                    .max_w(px(550.))
                                    .px(px(6.))
                                    .py(px(3.))
                                    .rounded_full()
                                    .bg(rgba(t.fill))
                            })
                            .child(footer),
                    ),
            )
            .into_any_element()
    }
}

impl Render for Composer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.private() {
            self.end_preview(cx);
            return self.private_view(window, cx);
        }
        self.check_question(cx);
        let t = woven_ui::view::theme_of(window, cx);
        if self.review.draft.is_some() {
            self.end_preview(cx);
            return self.draft_view(t, cx);
        }
        for input in [&self.input, &self.organize] {
            input.update(cx, |input, _| {
                input.set_colors(
                    rgba(t.ink2).into(),
                    rgba(t.ink).into(),
                    rgba(type_size::SELECTION).into(),
                )
            });
        }
        if let Some((prompt, trigger)) = self.pending.take() {
            let mut cursor = prompt.len();
            if let Some(trigger) =
                trigger.filter(|t| t.current(&prompt, t.caret) && self.show_access(cx))
            {
                cursor = trigger.caret;
                trigger.open(self);
            }
            self.input.update(cx, |input, cx| {
                input.set_text(prompt.clone().into(), cursor, window, cx)
            });
            self.previous = prompt;
        }
        if let Some((prompt, model, effort, tier)) = self.seed.take() {
            self.tier = tier;
            self.model = self
                .models
                .iter()
                .find(|m| m.provider == model.provider.as_ref() && m.id == model.id.as_ref())
                .cloned();
            self.manual = true;
            self.speed = None;
            self.effort = effort.filter(|level| {
                self.model
                    .as_ref()
                    .is_some_and(|m| m.efforts.contains(level))
            });
            self.input.update(cx, |input, cx| {
                input.set_text(prompt.clone().into(), prompt.len(), window, cx)
            });
            self.previous = prompt;
            if self.model.is_none() || effort != self.effort {
                self.notice = Some(
                    "The model or reasoning choices changed. Review your draft and choose again."
                        .into(),
                );
            } else {
                let editor = cx.weak_entity();
                cx.defer(move |cx| _ = editor.update(cx, |editor, cx| editor.send(false, cx)));
            }
        }
        if let Some(sent) = self.clear.take()
            && self.input.read(cx).text() == sent
        {
            self.input
                .update(cx, |input, cx| input.reset("".into(), window, cx));
            self.previous.clear();
        }
        if self.active
            && let Some(page) = self.initial_manager.take()
        {
            self.open_manager(page, window, cx);
        }
        if self.menu == Some(Menu::Document)
            && let Some(desk) = self.document.as_mut()
        {
            desk.focus_loaded(window, cx);
        } else if std::mem::take(&mut self.focus) {
            window.focus(
                &self.message_input().unwrap_or(&self.input).focus_handle(cx),
                cx,
            );
        }
        self.selection
            .begin_frame(rgba(type_size::SELECTION).into());
        let overlay = match self.menu {
            Some(Menu::Shared) => Some(self.links_view(t, cx)),
            Some(Menu::Gallery) => Some(self.gallery_view(t, cx)),
            Some(Menu::Document) => Some(self.document_view(t, cx)),
            Some(Menu::Research) => self.research_view(t, cx),
            _ => None,
        };
        if let Some(view) = overlay {
            self.end_preview(cx);
            let label = match self.menu {
                Some(Menu::Shared) => "Shared task links",
                Some(Menu::Gallery) => "Saved outputs",
                Some(Menu::Document) => "Open document",
                _ => "Research",
            };
            return div()
                .id("ask-panel")
                .role(gpui::Role::Group)
                .aria_label(label)
                .key_context(KEY_CONTEXT)
                .relative()
                .children(woven_ui::probe::track("ask-panel", label))
                .size_full()
                .flex()
                .flex_col()
                .bg(rgba(t.page))
                .text_color(rgba(t.ink))
                .text_size(px(type_size::LABEL))
                .when(!self.full(), |el| {
                    el.border_l_1().border_color(rgba(t.hair))
                })
                .capture_key_down(cx.listener(Self::key))
                .child(view)
                .into_any_element();
        }
        let live = self.agent.as_ref().and_then(|id| {
            let agents = agents::global(cx)?.read(cx);
            if !agents.task_in_profile(id, self.space(cx)?) {
                return None;
            }
            agents.conversation(id, cx)
        });
        self.check_preview(live.as_ref(), window, cx);
        let review = live.as_ref().and_then(|_| {
            let id = self.agent.as_deref()?;
            let space = self.space(cx)?;
            agents::global(cx)?
                .read(cx)
                .tool_reviews_in(space, Some(id))
                .into_iter()
                .next()
                .map(|r| crate::woven2_settings::rules::approval(t, space, r))
        });
        let welcome = self.context_bar();
        let messages = live.as_ref().map(|convo| self.messages(convo, t, cx));
        let main = div()
            .id("ask-panel")
            .role(gpui::Role::Group)
            .aria_label(crate::product::ASK)
            .key_context(KEY_CONTEXT)
            .relative()
            .children(woven_ui::probe::track("ask-panel", crate::product::ASK))
            .size_full()
            .flex()
            .flex_col()
            .bg(rgba(t.page))
            .text_color(rgba(t.ink))
            .text_size(px(type_size::LABEL))
            .capture_key_down(cx.listener(Self::key))
            .drag_over::<gpui::ExternalPaths>(move |el, _, _, _| {
                el.border_2().border_color(rgba(t.ink3))
            })
            .on_drop(cx.listener(|me, files: &gpui::ExternalPaths, _, cx| {
                cx.stop_propagation();
                me.attach_paths(files.paths().iter().take(501).cloned().collect(), false, cx);
            }))
            .when(!self.full(), |el| {
                el.border_l_1().border_color(rgba(t.hair))
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|me, _, _, cx| {
                    if !me.full() {
                        let owner = me.owner.clone();
                        cx.defer(move |cx| {
                            _ = owner.update(cx, |shell, cx| shell.browser.focus_ui(cx))
                        });
                    }
                    cx.stop_propagation();
                }),
            )
            .when(!welcome, |el| el.child(self.top(t, cx)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .min_h_0()
                    .flex_1()
                    .w_full()
                    .px(px(if self.full() { 28. } else { 13. }))
                    .pb(px(16.))
                    .when(welcome, |el| {
                        el.justify_center()
                            .gap(px(woven_ui::field::TREFOIL_GAP))
                            .when(self.menu.is_none(), |el| {
                                el.child(knot(t.knot, woven_ui::field::TREFOIL))
                            })
                    })
                    .when(!welcome && messages.is_none(), |el| {
                        el.child(
                            div()
                                .flex_1()
                                .flex()
                                .items_center()
                                .justify_center()
                                .when(self.small() && self.menu.is_none(), |el| {
                                    el.child(knot(t.knot, 30.))
                                }),
                        )
                    })
                    .children(messages)
                    .children(
                        live.as_ref()
                            .and_then(|convo| self.tab_control(convo, t, cx)),
                    )
                    .children(review)
                    .when(live.is_some() && !self.at_end(), |el| {
                        el.child(button("ask-latest", t, "↓ Latest", Weight::Plain).on_press(
                            cx.listener(|me, _, _, cx| {
                                me.scroll
                                    .set_offset(gpui::point(px(0.), -me.scroll.max_offset().y));
                                me.scroll.scroll_to_bottom();
                                cx.notify();
                            }),
                        ))
                    })
                    .child(self.editor(
                        t,
                        live.is_some_and(|c| c.stoppable),
                        window.viewport_size().height.into(),
                        cx,
                    )),
            )
            .into_any_element();
        self.with_side(main, t, window, cx)
    }
}
