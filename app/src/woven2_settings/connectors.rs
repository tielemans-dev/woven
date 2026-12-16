mod draw;
use super::{Services, panels::*};
use crate::{
    agents::{
        self,
        connectors::{Action, Auth, Response, Server, Stop, Tool, Transport},
    },
    shell::ask::Launch,
};
use gpui::{
    AnyElement, App, AppContext, Context, Entity, Focusable, Render, Window, div, prelude::*, px,
};
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant};
use woven_text_input::TextInput;
use woven_ui::{button::Weight, settings::action as button, tokens::Theme};
use zeroize::Zeroizing;
type Error = &'static str;
const CHANGED: Error = "The connector or profile changed. Return to the list and review it again.";
const EXPIRED: Error = "This approval expired. Review the request again.";
const LIFETIME: Duration = Duration::from_secs(90);

struct Approval {
    request: Action,
    server: Server,
    owner: String,
    credential: [u8; 32],
    expires: Instant,
    _expiry: gpui::Task<()>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Index,
    Edit,
    Detail,
    Tool,
    Review,
    Output,
}

pub(super) struct Manager {
    services: Services,
    owner: Option<String>,
    page: Page,
    current: Option<Server>,
    transport: Transport,
    auth: Auth,
    name: Entity<TextInput>,
    address: Entity<TextInput>,
    header: Entity<TextInput>,
    secret: Entity<TextInput>,
    filter: Entity<TextInput>,
    arguments: Entity<TextInput>,
    tools: Option<Vec<Tool>>,
    chosen: Option<Tool>,
    review: Option<Approval>,
    output: Option<String>,
    remove: bool,
    job: Option<Stop>,
    stamp: u64,
    error: Option<Error>,
}
fn secret(cx: &mut App) -> Entity<TextInput> {
    cx.new(|cx| {
        TextInput::new("Session credential", cx)
            .spoken("Connector credential")
            .secure(true)
    })
}
fn arguments(cx: &mut App) -> Entity<TextInput> {
    cx.new(|cx| {
        TextInput::new("Arguments as a JSON object", cx)
            .spoken("JSON arguments")
            .multi_line(5)
    })
}

impl Drop for Manager {
    fn drop(&mut self) {
        if let Some(job) = self.job.take() {
            job.cancel();
        }
    }
}

impl Manager {
    pub fn new(services: Services, cx: &mut Context<Self>) -> Self {
        let filter = input(cx, "Search connector tools", "Search tools");
        let name = input(cx, "Connector name", "Name");
        let address = input(
            cx,
            "Server URL or program",
            "Server URL or local executable",
        );
        let header = input(cx, "Credential header name", "X-Service-Token");
        for field in [&filter, &name, &address, &header] {
            cx.observe(field, |_, _, cx| cx.notify()).detach();
        }
        if let Some(a) = agents::global(cx) {
            cx.observe(&a, |_, _, cx| cx.notify()).detach();
        }
        Self {
            services,
            owner: None,
            page: Page::Index,
            current: None,
            transport: Transport::Http,
            auth: Auth::None,
            name,
            address,
            header,
            secret: secret(cx),
            filter,
            arguments: arguments(cx),
            tools: None,
            chosen: None,
            review: None,
            output: None,
            remove: false,
            job: None,
            stamp: 0,
            error: None,
        }
    }

    pub(super) fn reset(&mut self, cx: &mut Context<Self>) {
        if let Some(job) = self.job.take() {
            job.cancel();
        }
        self.stamp = self.stamp.wrapping_add(1);
        self.secret = secret(cx);
        self.arguments = arguments(cx);
        self.page = Page::Index;
        self.owner = None;
        self.current = None;
        self.tools = None;
        self.chosen = None;
        self.error = None;
        self.remove = false;
        self.review = None;
        self.output = None;
        cx.notify();
    }
    fn open(&mut self, server: Server, cx: &mut Context<Self>) {
        let owner = self.owner.clone();
        self.reset(cx);
        self.owner = owner;
        self.current = Some(server);
        self.page = Page::Detail;
    }
    fn edit(
        &mut self,
        existing: Option<Server>,
        preset: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let owner = self.owner.clone();
        self.reset(cx);
        self.owner = owner;
        let (name, address, kind, auth) = match &existing {
            Some(s) => (
                s.name.as_str(),
                s.address.as_str(),
                s.transport,
                s.auth.clone(),
            ),
            None => match preset {
                1 => (
                    "Figma Desktop",
                    "http://127.0.0.1:3845/mcp",
                    Transport::Http,
                    Auth::None,
                ),
                2 => (
                    "Figma",
                    "https://mcp.figma.com/mcp",
                    Transport::Http,
                    Auth::Bearer,
                ),
                3 => (
                    "Granola",
                    "https://mcp.granola.ai/mcp",
                    Transport::Http,
                    Auth::Bearer,
                ),
                4 => ("Blender", "", Transport::Command, Auth::None),
                _ => ("", "", Transport::Http, Auth::None),
            },
        };
        fill(&self.name, name, w, cx);
        fill(&self.address, address, w, cx);
        fill(
            &self.header,
            if let Auth::Custom(value) = &auth {
                value
            } else {
                ""
            },
            w,
            cx,
        );
        self.transport = kind;
        self.auth = auth;
        self.page = Page::Edit;
        w.focus(
            &if name.is_empty() {
                self.name.focus_handle(cx)
            } else {
                self.address.focus_handle(cx)
            },
            cx,
        );
        self.current = existing;
    }
    fn settings(&self, cx: &App) -> Result<Server, Error> {
        let auth = match &self.auth {
            Auth::Custom(_) => Auth::Custom(self.header.read(cx).text().trim_matches(' ').into()),
            other => other.clone(),
        };
        Server::new(
            &self.name.read(cx).text(),
            self.transport,
            &self.address.read(cx).text(),
            auth,
        )
    }
    fn update_server(&mut self, next: Option<Server>, cx: &mut Context<Self>) {
        let Some(a) = agents::global(cx) else {
            return;
        };
        let space = self.services.app.front_space(cx);
        let Some(owner) = self.owner.as_ref() else {
            return;
        };
        let result = a.update(cx, |a, cx| {
            a.change_connector(space, owner, self.current.as_ref(), next.clone(), cx)
        });
        match result {
            Ok(()) => {
                if let Some(next) = next {
                    self.open(next, cx)
                } else {
                    self.reset(cx)
                }
            }
            Err(e) => {
                self.error = Some(e);
                cx.notify();
            }
        }
    }
    fn save(&mut self, cx: &mut Context<Self>) {
        if [&self.name, &self.address, &self.header]
            .iter()
            .any(|entry| entry.read(cx).composing())
        {
            return;
        }
        match self.settings(cx) {
            Err(e) => {
                self.error = Some(e);
                cx.notify();
            }
            Ok(mut s) => {
                if let Some(old) = &self.current {
                    s.enabled = old.enabled;
                    s.drafts = old.drafts
                        && old.address == s.address
                        && old.transport == s.transport
                        && old.auth == s.auth;
                }
                self.update_server(Some(s), cx)
            }
        }
    }
    fn back(&mut self, cx: &mut Context<Self>) {
        if self.page == Page::Review {
            self.secret = secret(cx);
        }
        self.error = None;
        self.remove = false;
        self.output = None;
        self.review = None;
        self.page = match self.page {
            Page::Review if self.chosen.is_some() => Page::Tool,
            Page::Output | Page::Tool | Page::Review => {
                self.chosen = None;
                self.arguments = arguments(cx);
                Page::Detail
            }
            Page::Edit if self.current.is_some() => Page::Detail,
            _ => {
                self.reset(cx);
                return;
            }
        };
        cx.notify();
    }
    fn review(&mut self, cx: &mut Context<Self>) {
        if self.secret.read(cx).composing() || self.arguments.read(cx).composing() {
            return;
        }
        let (Some(server), Some(owner), Some(a)) = (&self.current, &self.owner, agents::global(cx))
        else {
            return;
        };
        let space = self.services.app.front_space(cx);
        let request = (|| {
            a.read(cx).connector_allowed(space, owner, server)?;
            if server.auth != Auth::None && self.secret.read(cx).text().trim().is_empty() {
                return Err("Enter a credential to continue.");
            }
            if let Some(tool) = &self.chosen {
                let args = tool.validate(&self.arguments.read(cx).text())?;
                Ok(Action::Call(tool.clone(), args))
            } else {
                Ok(Action::Discover)
            }
        })();
        self.error = None;
        match request {
            Ok(request) => {
                let credential = Sha256::digest(self.secret.read(cx).text().as_bytes()).into();
                let expires = Instant::now() + LIFETIME;
                let expiry = cx.spawn(async move |view, cx| {
                    cx.background_executor().timer(LIFETIME).await;
                    _ = view.update(cx, |me, cx| {
                        if me.review.as_ref().is_some_and(|r| r.expires == expires) {
                            me.back(cx);
                            me.error = Some(EXPIRED);
                        }
                    });
                });
                self.review = Some(Approval {
                    server: server.clone(),
                    owner: owner.clone(),
                    request,
                    credential,
                    expires,
                    _expiry: expiry,
                });
                self.page = Page::Review;
            }
            Err(e) => self.error = Some(e),
        }
        cx.notify();
    }
    fn send(&mut self, expected: Instant, cx: &mut Context<Self>) {
        if self.review.as_ref().is_none_or(|r| r.expires != expected) {
            return;
        }
        let Some(a) = agents::global(cx) else {
            self.reset(cx);
            return;
        };
        let Some(Approval {
            request,
            server,
            owner,
            credential: approved,
            expires,
            ..
        }) = self.review.take()
        else {
            return;
        };
        self.page = Page::Detail;
        self.error = None;
        let field = self.secret.read(cx);
        if self.job.is_some()
            || self.current.as_ref() != Some(&server)
            || self.owner.as_ref() != Some(&owner)
            || Instant::now() >= expires
            || field.composing()
            || approved != <[u8; 32]>::from(Sha256::digest(field.text().as_bytes()))
        {
            self.secret = secret(cx);
            self.error = Some(EXPIRED);
            self.chosen = None;
            cx.notify();
            return;
        }
        let space = self.services.app.front_space(cx);
        let credential = Zeroizing::new(self.secret.read(cx).text().to_string());
        let job = match a.update(cx, |a, cx| {
            a.request_connector(space, &owner, server.clone(), credential, request, cx)
        }) {
            Err(e) => {
                self.secret = secret(cx);
                self.error = Some(e);
                self.chosen = None;
                cx.notify();
                return;
            }
            Ok(job) => job,
        };
        let stamp = self.stamp;
        self.job = Some(job.stop.clone());
        cx.notify();
        cx.spawn(async move |view, cx| {
            let received = job.reply.await.unwrap_or(Err("The connector stopped."));
            let result = cx.update(|cx| {
                a.update(cx, |a, cx| {
                    a.finish_connector(space, &owner, &server, job.stop, received, cx)
                })
            });
            _ = view.update(cx, |me, cx| {
                if me.stamp != stamp {
                    return;
                }
                me.job = None;
                if me.services.app.front_space(cx) != space || me.current.as_ref() != Some(&server)
                {
                    me.reset(cx);
                    me.error = Some(CHANGED);
                    return;
                }
                match result {
                    Ok(Response::Tools(list)) => {
                        me.tools = Some(list);
                        me.chosen = None;
                    }
                    Ok(Response::Text(text)) => {
                        me.output = Some(text);
                        me.page = Page::Output;
                    }
                    Err(e) => {
                        me.error = Some(e);
                        me.chosen = None;
                        me.tools = None;
                        me.secret = secret(cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn draft(&mut self, cx: &mut Context<Self>) {
        let (Some(server), Some(owner), Some(tool), Some(text), Some(a)) = (
            &self.current,
            &self.owner,
            &self.chosen,
            &self.output,
            agents::global(cx),
        ) else {
            return;
        };
        let space = self.services.app.front_space(cx);
        if !server.drafts || a.read(cx).connector_allowed(space, owner, server).is_err() {
            self.error = Some(CHANGED);
            cx.notify();
            return;
        }
        let name = format!("{} · {}", server.name, tool.name);
        let launch = Launch {
            document: Some((name, text.clone())),
            ..Default::default()
        };
        if self.services.app.library_task(space, launch, cx) {
            self.reset(cx);
            super::close_settings_window(cx);
        } else {
            self.error = Some("Resume your draft in New Tab and finish or discard it first.");
            cx.notify();
        }
    }
}

impl Render for Manager {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(w, cx);
        let Some(a) = agents::global(cx) else {
            if self.owner.is_some() {
                self.reset(cx);
            }
            return note(t, "Connectors are unavailable.").into_any_element();
        };
        let space = self.services.app.front_space(cx);
        let owner = match a.read(cx).library_profile(space) {
            Ok(p) => p,
            Err(e) => {
                if self.owner.is_some() {
                    self.reset(cx);
                }
                return note(t, e).into_any_element();
            }
        };
        if self.owner.as_ref().is_some_and(|p| p != &owner) {
            self.reset(cx);
        }
        self.owner = Some(owner.clone());
        let list = match a.read(cx).connectors(space, &owner) {
            Ok(servers) => servers,
            Err(e) => {
                if self.page != Page::Index {
                    self.reset(cx);
                }
                return note(t, e).into_any_element();
            }
        };
        if self.current.as_ref().is_some_and(|s| !list.contains(s)) {
            self.reset(cx);
            self.error = Some(CHANGED);
            return note(t, CHANGED).into_any_element();
        }
        let content = match self.page {
            Page::Index => self.index(t, list, cx),
            Page::Edit => self.form(t, cx),
            Page::Detail => self.detail(t, cx),
            Page::Tool => self.tool(t, cx),
            Page::Review => self.confirmation(t, cx),
            Page::Output => self.result(t, cx),
        };
        div()
            .flex()
            .flex_none()
            .min_w_0()
            .flex_col()
            .gap(px(10.))
            .children(self.error.map(|e| note(t, e)))
            .child(content)
            .into_any_element()
    }
}
