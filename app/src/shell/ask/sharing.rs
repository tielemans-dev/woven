use super::*;
use crate::{
    agents::snapshots::{Approval, Record, State},
    woven2_settings::panels::{field, input, line, note, title},
};
use gpui::Window;
use std::rc::Rc;
use woven_ui::{
    button::{Weight, button},
    tokens::Theme,
};
use zeroize::Zeroizing;

const CHANGED: &str = "The profile, conversation or link changed. Start again.";

struct Host {
    write: Entity<TextInput>,
    public: Entity<TextInput>,
}

enum Page {
    List,
    Setup(Host),
    Approve {
        host: Host,
        review: Approval,
        key: Entity<TextInput>,
    },
    Revoke {
        row: Record,
        key: Entity<TextInput>,
    },
}

pub(super) struct Sharing {
    owner: String,
    generation: u64,
    page: Page,
    message: Option<&'static str>,
    request: Rc<()>,
}

impl Sharing {
    pub(super) fn expired(&self, a: &Agents) -> bool {
        self.generation != a.share_generation()
    }
    fn composing(&self, cx: &App) -> bool {
        match &self.page {
            Page::Setup(host) => {
                host.write.read(cx).composing() || host.public.read(cx).composing()
            }
            Page::Approve { key, .. } | Page::Revoke { key, .. } => key.read(cx).composing(),
            Page::List => false,
        }
    }
}

fn password(cx: &mut App) -> Entity<TextInput> {
    cx.new(|cx| {
        TextInput::new("Bearer token", cx)
            .spoken("Host token for this request")
            .secure(true)
    })
}

impl Composer {
    fn link_scope(&self, cx: &App) -> Result<(Entity<Agents>, u64, String), &'static str> {
        if self.private() || !self.active {
            return Err(CHANGED);
        }
        let a = agents::global(cx).ok_or(CHANGED)?;
        let space = self.space(cx).ok_or(CHANGED)?;
        let owner = a.read(cx).library_profile(space)?;
        if let Some(state) = &self.review.sharing
            && (state.expired(a.read(cx)) || state.owner != owner)
        {
            return Err(CHANGED);
        }
        Ok((a, space, owner))
    }

    pub(super) fn open_links(&mut self, setup: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Ok((a, _, owner)) = self.link_scope(cx) else {
            return;
        };
        let page = if setup {
            if self.menu != Some(Menu::Export) || self.review.saving || self.review.origin.is_none()
            {
                return;
            }
            let write = input(cx, "Write folder", "https://files.example.org/snapshots/");
            let public = input(cx, "Public folder", "Leave blank to use the same folder");
            w.focus(&write.focus_handle(cx), cx);
            Page::Setup(Host { write, public })
        } else {
            self.review = Default::default();
            self.review.origin = self
                .agent
                .as_deref()
                .and_then(|id| a.read(cx).snapshot_origin(self.space(cx)?, id, cx).ok());
            self.focus = false;
            Page::List
        };
        self.review.sharing = Some(Sharing {
            owner,
            generation: a.read(cx).share_generation(),
            page,
            message: None,
            request: Rc::new(()),
        });
        self.menu = Some(Menu::Shared);
        self.notice = None;
        self.focus = false;
        cx.notify();
    }

    pub(super) fn close_links(&mut self, cx: &mut Context<Self>) {
        self.review = Default::default();
        self.menu = None;
        self.focus = true;
        cx.notify();
    }

    pub(super) fn back_from_links(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = self.review.sharing.as_mut() else {
            return self.close_links(cx);
        };
        if form.composing(cx) {
            return;
        }
        form.message = None;
        match std::mem::replace(&mut form.page, Page::List) {
            Page::Approve { host, .. } => {
                w.focus(&host.write.focus_handle(cx), cx);
                form.page = Page::Setup(host);
            }
            Page::Revoke { .. } => {}
            Page::Setup(_) => {
                self.review.sharing = None;
                self.menu = Some(Menu::Export);
                if let Some(editor) = &self.review.snapshot {
                    w.focus(&editor.focus_handle(cx), cx);
                }
            }
            Page::List => self.close_links(cx),
        }
        cx.notify();
    }

    fn check_upload(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.menu != Some(Menu::Shared) || self.link_scope(cx).is_err() {
            return;
        }
        let (Some(sharing), Some(origin), Some(editor)) = (
            &mut self.review.sharing,
            &self.review.origin,
            &self.review.snapshot,
        ) else {
            return;
        };
        if sharing.composing(cx) || editor.read(cx).composing() {
            return;
        }
        let Page::Setup(host) = &sharing.page else {
            return;
        };
        let checked = Approval::new(
            origin.clone(),
            host.write.read(cx).text(),
            host.public.read(cx).text(),
            editor.read(cx).text(),
        );
        match checked {
            Ok(review) => {
                let Page::Setup(host) = std::mem::replace(&mut sharing.page, Page::List) else {
                    return;
                };
                let key = password(cx);
                w.focus(&key.focus_handle(cx), cx);
                sharing.page = Page::Approve { host, review, key };
                sharing.message = None;
            }
            Err(error) => sharing.message = Some(error),
        }
        cx.notify();
    }

    fn send_link_request(&mut self, cx: &mut Context<Self>) {
        if self.menu != Some(Menu::Shared) {
            return;
        }
        let Ok((a, space, owner)) = self.link_scope(cx) else {
            return self.close_links(cx);
        };
        let Some(form) = self.review.sharing.as_ref() else {
            return;
        };
        if form.composing(cx) {
            return;
        }
        let token = |key: &Entity<TextInput>| Zeroizing::new(key.read(cx).text().to_owned());
        let (result, success) = match &form.page {
            Page::Approve { review, key, .. } => {
                if self
                    .review
                    .snapshot
                    .as_ref()
                    .is_none_or(|editor| editor.read(cx).text() != review.text())
                {
                    return self.close_links(cx);
                }
                let secret = token(key);
                (
                    a.update(cx, |v, cx| v.publish_snapshot(space, review, secret, cx)),
                    "Link verified. Copy it below to share this snapshot.",
                )
            }
            Page::Revoke { row, key } => {
                let secret = token(key);
                (
                    a.update(cx, |v, cx| {
                        v.revoke_snapshot(space, &owner, row, secret, cx)
                    }),
                    "The host no longer serves this link. Saved copies still exist.",
                )
            }
            _ => return,
        };
        let Some(form) = self.review.sharing.as_mut() else {
            return;
        };
        match result {
            Err(e) => form.message = Some(e),
            Ok(receipt) => {
                form.page = Page::List;
                form.message = None;
                form.request = Rc::new(());
                let token = form.request.clone();
                self.review.snapshot = None;
                cx.spawn(async move |view, cx| {
                    let result = receipt.await.unwrap_or(Err(CHANGED));
                    _ = view.update(cx, |me, cx| {
                        if let Some(form) = &mut me.review.sharing
                            && Rc::ptr_eq(&form.request, &token)
                            && matches!(form.page, Page::List)
                        {
                            form.message = Some(match result {
                                Ok(()) => success,
                                Err(e) => e,
                            });
                            cx.notify();
                        }
                    });
                })
                .detach();
            }
        }
        cx.notify();
    }

    fn choose_link(&mut self, row: &Record, remove: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.menu != Some(Menu::Shared) {
            return;
        }
        let Ok((a, space, _)) = self.link_scope(cx) else {
            return self.close_links(cx);
        };
        let Some(form) = self
            .review
            .sharing
            .as_mut()
            .filter(|v| matches!(v.page, Page::List))
        else {
            return;
        };
        let a = a.read(cx);
        if a.sharing(row) || !a.shared_links(space).is_ok_and(|rows| rows.contains(row)) {
            form.message = Some(CHANGED);
        } else if remove {
            let key = password(cx);
            w.focus(&key.focus_handle(cx), cx);
            form.page = Page::Revoke {
                row: row.clone(),
                key,
            };
            form.message = None;
        } else if let Ok(url) = row.link() {
            if agents::personal::private_test() {
                form.message = Some("The system clipboard is disabled in this test session.");
            } else {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(url));
                form.message = Some("Link copied. Anyone with it can read the snapshot.");
            }
        }
        cx.notify();
    }

    pub(super) fn links_view(&self, t: &'static Theme, cx: &Context<Self>) -> AnyElement {
        let root = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .items_center()
            .p(px(16.));
        let Some(form) = self.review.sharing.as_ref() else {
            return root.into_any_element();
        };
        let (heading, back) = match &form.page {
            Page::Setup(_) => ("Host a text snapshot", "Back"),
            Page::Approve { .. } => ("Review public snapshot", "Back"),
            Page::List => ("Shared task links", "Done"),
            Page::Revoke { .. } => ("Revoke this link?", "Cancel"),
        };
        let prefix = line()
            .child(
                button("share-back", t, back, Weight::Plain)
                    .on_press(cx.listener(|me, _, w, cx| me.back_from_links(w, cx))),
            )
            .child(title(heading));
        let column = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .w_full()
            .max_w(px(720.))
            .min_h_0()
            .flex_1()
            .child(prefix);
        let scope = self.link_scope(cx);
        let Ok((entity, space, _)) = scope else {
            return root
                .child(column.child(note(t, CHANGED)))
                .into_any_element();
        };
        let a = entity.read(cx);
        let mut body = div()
            .id("share-content")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(12.))
            .children(form.message.map(|msg| note(t, msg).flex_none()));
        match &form.page {
            Page::Setup(host) => {
                body=body.child(note(t,"Use a host you control with authenticated PUT and DELETE, and public GET. Anyone with the link can read the text."))
                    .child(line().child(title("Write folder"))).child(field(t,"share-write","Write folder",&host.write))
                    .child(line().child(title("Public folder · optional"))).child(field(t,"share-public","Public folder",&host.public))
                    .child(note(t,"The folder addresses and link are saved on this device. Keep credentials out of the addresses."))
                    .child(line().justify_end().child(button("share-review",t,"Review snapshot",Weight::Quiet).on_press(cx.listener(|me,_,w,cx|me.check_upload(w,cx)))));
            }
            Page::Approve { review, key, .. } => {
                let text = review.text();
                body=body
                    .child(note(t,format!("Write to {} \nPublic at {}",review.write(),review.public())).flex_none())
                    .child(note(t,"The host receives this plain text. Anyone with the link can read it. Later messages stay out. Revoking the link can’t recall saved copies.").flex_none())
                    .child(line().child(title(format!("Snapshot · {} bytes",text.len()))))
                    .child(div().id("share-text").w_full().flex_none().max_h(px(240.)).overflow_y_scroll().child(note(t,text.to_owned())))
                    .child(note(t,"Enter a bearer token for this upload. It won’t be saved. You’ll need a token again to revoke.").flex_none())
                    .child(field(t,"share-key","Host token",key))
                    .child(line().justify_end().child(button("share-publish",t,"Upload & create link",Weight::Quiet).on_press(cx.listener(|me,_,_,cx|me.send_link_request(cx)))));
            }
            Page::Revoke { row, key } => {
                body=body.child(note(t,format!("Remove the {} byte snapshot from {} and check the public address at {}.",row.size,row.write,row.public)))
                    .child(note(t,"This affects everyone with the link. Downloaded copies will remain. Enter a bearer token for this request."))
                    .child(field(t,"share-key","Host token",key))
                    .child(line().justify_end().child(button("share-delete",t,"Revoke link",Weight::Quiet).on_press(cx.listener(|me,_,_,cx|me.send_link_request(cx)))));
            }
            Page::List => {
                let rows = match a.shared_links(space) {
                    Ok(rows) => rows,
                    Err(e) => return root.child(column.child(note(t, e))).into_any_element(),
                };
                body=body.child(note(t,"Links in this profile stay available after you archive or delete a task. Anyone with a link can read its snapshot. Revoke a link to stop future downloads.").flex_none());
                if rows.is_empty() {
                    body=body.child(note(t,"No shared links here. To create one, open a saved task and choose Export text… from its menu."));
                }
                for (i, row) in rows.iter().enumerate() {
                    let busy = a.sharing(row);
                    let status = match (row.state, busy) {
                        (State::Pending, true) => "Uploading…",
                        (State::Revoking, true) => "Revoking…",
                        (State::Pending, false) => "Unverified · may be public",
                        (State::Revoking, false) => "Removal unconfirmed",
                        (State::Live, _) => "Verified at upload",
                    };
                    let at = chrono::DateTime::from_timestamp(row.made, 0)
                        .map(|d| {
                            d.with_timezone(&chrono::Local)
                                .format("%d %b %Y · %H:%M:%S")
                                .to_string()
                        })
                        .unwrap_or_default();
                    let copy = row.clone();
                    let remove = row.clone();
                    let relation =
                        self.review
                            .origin
                            .as_ref()
                            .filter(|o| row.for_task(o))
                            .map(|o| {
                                if row.outdated(o) {
                                    "This conversation changed. Later messages aren’t included."
                                } else {
                                    "From this conversation"
                                }
                            });
                    body =
                        body.child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_none()
                                .gap(px(5.))
                                .child(line().child(title(format!("{at} · {} bytes", row.size))))
                                .child(note(t, row.public.clone()))
                                .child(note(t, status))
                                .children(relation.map(|text| note(t, text)))
                                .child(
                                    line()
                                        .flex_wrap()
                                        .when(row.state == State::Live, |el| {
                                            el.child(
                                                button(
                                                    ("share-copy", i),
                                                    t,
                                                    "Copy link",
                                                    Weight::Quiet,
                                                )
                                                .on_press(cx.listener(move |me, _, w, cx| {
                                                    me.choose_link(&copy, false, w, cx)
                                                })),
                                            )
                                        })
                                        .child(
                                            button(
                                                ("share-revoke", i),
                                                t,
                                                if row.state == State::Revoking {
                                                    "Retry removal…"
                                                } else {
                                                    "Revoke…"
                                                },
                                                Weight::Plain,
                                            )
                                            .disabled(busy)
                                            .on_press(
                                                cx.listener(move |me, _, w, cx| {
                                                    me.choose_link(&remove, true, w, cx)
                                                }),
                                            ),
                                        ),
                                ),
                        );
                }
            }
        }
        root.child(column.child(body)).into_any_element()
    }
}
