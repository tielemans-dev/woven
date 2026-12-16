use super::*;
pub(super) use crate::agents::library::outputs::Format;
use crate::{
    agents::{
        files,
        library::outputs::{Change, Record},
        picture::{Kind, Picture},
    },
    woven2_settings::panels::{field, line, note, panel, title},
};
use gpui::{RenderImage, Window};
use std::{
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};
use woven_ui::{
    button::{Weight, button},
    tokens::Theme,
};

type Error = &'static str;
const CHANGED: Error = "This file or profile changed. Open Outputs again.";
const UNAVAILABLE: Error =
    "The file is missing or protected. Locate the original or remove this link.";

pub(super) struct Gallery {
    filter: Entity<TextInput>,
    grid: bool,
    viewing: Option<Record>,
    preview: Option<Preview>,
    notice: Option<Error>,
    confirm: Option<Record>,
    ticket: Option<Rc<()>>,
    limit: usize,
}
enum Preview {
    Text(Arc<str>),
    Picture(Arc<RenderImage>, Arc<[u8]>),
}

fn read(row: &Record, path: &Path) -> Result<Preview, Error> {
    file_name(path)?;
    let real = path.canonicalize().map_err(|_| UNAVAILABLE)?;
    if files::never_grantable(&real, &files::Never::here(None)) {
        return Err(UNAVAILABLE);
    }
    let bytes = row.read(path)?;
    if row.kind == Format::Image {
        if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            return Err("Expected a PNG image.");
        }
        let bytes = crate::agents::outputs::pixels::png(&bytes)?;
        let image = review::thumbnail(&bytes).ok_or("Couldn’t decode the saved image.")?;
        Ok(Preview::Picture(image, bytes.into()))
    } else {
        let text = String::from_utf8(bytes).map_err(|_| "Expected a plain text file.")?;
        if text.contains('\0')
            || text.contains("PRIVATE KEY-----")
            || text.contains("-----BEGIN OPENSSH")
        {
            return Err(UNAVAILABLE);
        }
        Ok(Preview::Text(text.into()))
    }
}

pub(super) fn save(
    path: PathBuf,
    kind: Format,
    text: &[u8],
    sites: Vec<String>,
    keep: bool,
) -> Result<Option<Record>, Error> {
    let record = if keep {
        file_name(&path)?;
        let folder = path
            .parent()
            .and_then(|p| p.canonicalize().ok())
            .ok_or(UNAVAILABLE)?;
        if files::never_grantable(
            &folder.join(path.file_name().unwrap_or_default()),
            &files::Never::here(None),
        ) {
            return Err("Use a folder outside the protected locations to list a file here.");
        }
        Some(Record::new(path.clone(), kind, sites, text)?)
    } else {
        None
    };
    if kind == Format::Image {
        output::save_png(&path, text)?;
    } else {
        snapshot::save(&path, text)?;
    }
    Ok(record)
}

impl Composer {
    fn output_scope(&self, cx: &App) -> Result<(Entity<Agents>, u64, String), Error> {
        if self.private() || !self.active {
            return Err(CHANGED);
        }
        let agents = agents::global(cx).ok_or(CHANGED)?;
        let space = self.space(cx).ok_or(CHANGED)?;
        let a = agents.read(cx);
        if self
            .agent
            .as_deref()
            .is_some_and(|id| !a.task_in_profile(id, space))
        {
            return Err(CHANGED);
        }
        let profile = a.library_profile(space)?;
        Ok((agents, space, profile))
    }
    fn change_output(
        &self,
        row: Record,
        edit: Change,
        cx: &mut Context<Self>,
    ) -> Result<(), Error> {
        let (a, space, profile) = self.output_scope(cx)?;
        a.update(cx, |v, cx| v.change_output(space, &profile, row, edit, cx))
    }
    pub(super) fn remember_output(
        &self,
        row: Option<Record>,
        saved: Error,
        cx: &mut Context<Self>,
    ) -> Error {
        let Some(row) = row else {
            return saved;
        };
        match self.change_output(row, Change::Add, cx) {
            Ok(()) => "File saved and listed in Outputs.",
            Err(_) => "File saved. The link couldn’t be added to Outputs.",
        }
    }
    pub(super) fn keep_button(
        &self,
        t: &'static Theme,
        busy: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let label = if self.review.list_output {
            "List in Outputs · On"
        } else {
            "List in Outputs · Off"
        };
        button(
            "output-list",
            t,
            label,
            if self.review.list_output {
                Weight::Quiet
            } else {
                Weight::Plain
            },
        )
        .disabled(busy)
        .on_press(cx.listener(|me, _, _, cx| {
            me.review.list_output = !me.review.list_output;
            cx.notify();
        }))
        .into_any_element()
    }
    pub(super) fn open_gallery(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.output_scope(cx).is_err() {
            return;
        }
        let filter = cx.new(|cx| {
            TextInput::new("Filter by file name, type or source", cx).spoken("Filter outputs")
        });
        cx.observe(&filter, |me, _, cx| {
            if let Some(g) = &mut me.gallery {
                g.limit = 20;
            }
            cx.notify();
        })
        .detach();
        window.focus(&filter.focus_handle(cx), cx);
        self.gallery = Some(Gallery {
            filter,
            grid: false,
            viewing: None,
            preview: None,
            notice: None,
            confirm: None,
            ticket: None,
            limit: 20,
        });
        self.menu = Some(Menu::Gallery);
        self.notice = None;
        self.mention = None;
        self.focus = false;
        cx.notify();
    }
    pub(super) fn gallery_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(g) = self.gallery.as_ref()
            && g.filter.read(cx).composing()
        {
            return;
        }
        self.leave_gallery(window, cx);
    }
    fn leave_gallery(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(g) = &mut self.gallery
            && g.confirm.take().is_some()
        {
            g.notice = None;
        } else if let Some(g) = &mut self.gallery
            && g.viewing.take().is_some()
        {
            g.ticket = None;
            g.preview = None;
            g.notice = None;
            window.focus(&g.filter.focus_handle(cx), cx);
        } else {
            self.gallery = None;
            self.menu = None;
            self.focus = true;
        }
        cx.notify();
    }
    fn load_preview(&mut self, row: Record, locate: bool, cx: &mut Context<Self>) {
        if self.output_scope(cx).is_err() {
            return;
        }
        let Some(g) = &mut self.gallery else {
            return;
        };
        if g.ticket.is_some() {
            return;
        }
        g.viewing = Some(row.clone());
        g.preview = None;
        g.confirm = None;
        g.notice = None;
        let ticket = Rc::new(());
        g.ticket = Some(ticket.clone());
        let hidden = agents::personal::private_test();
        let test = (!cfg!(feature = "prod") && locate && hidden)
            .then(|| std::env::var_os("BROWSER_LOCATE_FILE").map(PathBuf::from))
            .flatten();
        let choose = (locate && !hidden).then(|| {
            cx.prompt_for_paths(gpui::PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some("Locate original".into()),
            })
        });
        cx.spawn(async move |me, cx| {
            let path = if let Some(choose) = choose {
                choose
                    .await
                    .ok()
                    .and_then(Result::ok)
                    .flatten()
                    .and_then(|paths| paths.into_iter().next())
            } else if locate {
                test
            } else {
                Some(row.path.clone())
            };
            let pending = |v: &Composer, cx: &App| {
                v.menu == Some(Menu::Gallery)
                    && v.output_scope(cx).is_ok()
                    && v.gallery
                        .as_ref()
                        .and_then(|g| g.ticket.as_ref())
                        .is_some_and(|n| Rc::ptr_eq(&ticket, n))
            };
            if !me.update(cx, |v, cx| pending(v, cx)).unwrap_or(false) {
                return;
            }
            let job = row.clone();
            let result = cx
                .background_spawn(async move {
                    let path = path.ok_or("No file selected.")?;
                    let data = read(&job, &path)?;
                    Ok((path, data))
                })
                .await;
            _ = me.update(cx, |v, cx| {
                if !pending(v, cx) {
                    return;
                }
                let result = result.and_then(|(path, data)| {
                    let mut row = row;
                    if locate {
                        v.change_output(row.clone(), Change::Locate(path.clone()), cx)?;
                        row.path = path;
                    }
                    let (a, space, _) = v.output_scope(cx)?;
                    if !a.read(cx).saved_outputs(space)?.contains(&row) {
                        return Err(CHANGED);
                    }
                    Ok((row, data))
                });
                if let Some(g) = &mut v.gallery {
                    g.ticket = None;
                    match result {
                        Ok((row, data)) => {
                            g.viewing = Some(row);
                            g.preview = Some(data);
                        }
                        Err(e) => g.notice = Some(e),
                    }
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }
    fn edit_output(&mut self, row: Record, pin: bool, cx: &mut Context<Self>) {
        let Some(g) = &mut self.gallery else {
            return;
        };
        if !pin && g.confirm.as_ref() != Some(&row) {
            g.confirm = Some(row);
            g.notice = None;
            cx.notify();
            return;
        }
        let changed = self.change_output(
            row.clone(),
            if pin { Change::Pin } else { Change::Remove },
            cx,
        );
        if let Some(g) = &mut self.gallery {
            g.notice = changed.err();
            g.confirm = None;
            if changed.is_ok() && g.viewing.as_ref() == Some(&row) {
                if pin {
                    let mut updated = row;
                    updated.pinned = !updated.pinned;
                    g.viewing = Some(updated);
                } else {
                    g.viewing = None;
                    g.ticket = None;
                    g.preview = None;
                }
            }
        }
        cx.notify();
    }
    fn attach_output(&mut self, cx: &mut Context<Self>) {
        let Ok((a, space, _)) = self.output_scope(cx) else {
            return;
        };
        let Some(g) = self.gallery.as_mut() else {
            return;
        };
        let Some(row) = g.viewing.as_ref() else {
            return;
        };
        if !a
            .read(cx)
            .saved_outputs(space)
            .is_ok_and(|list| list.contains(row))
        {
            g.notice = Some(CHANGED);
            cx.notify();
            return;
        }
        let input = match &g.preview {
            Some(Preview::Picture(_, bytes)) => Attachment::Image(Picture {
                bytes: bytes.clone(),
                kind: Kind::Png,
                name: Some(row.name()),
            }),
            Some(Preview::Text(text)) if text.len() <= 64 * 1024 => {
                Attachment::Document(row.name(), text.clone())
            }
            _ => return,
        };
        self.gallery = None;
        self.add_files(vec![input], 0, cx);
    }
}

impl Composer {
    pub(super) fn gallery_view(&self, t: &'static Theme, cx: &Context<Self>) -> AnyElement {
        let mut root = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .items_center()
            .p(px(16.));
        let Some(g) = self.gallery.as_ref() else {
            return root.into_any_element();
        };
        let prefix = line()
            .child(
                button(
                    "gallery-back",
                    t,
                    if g.confirm.is_some() {
                        "Cancel"
                    } else if g.viewing.is_some() {
                        "Back"
                    } else {
                        "Done"
                    },
                    Weight::Plain,
                )
                .on_press(cx.listener(|me, _, window, cx| me.leave_gallery(window, cx))),
            )
            .child(title("Saved outputs"));
        let mut container = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .w_full()
            .max_w(px(820.))
            .min_h_0()
            .flex_1();
        let data = self
            .output_scope(cx)
            .and_then(|(a, space, _)| a.read(cx).saved_outputs(space));
        let rows = match data {
            Ok(rows) => rows,
            Err(e) => {
                return root
                    .child(container.child(prefix).child(note(t, e)))
                    .into_any_element();
            }
        };
        let mut body = div()
            .id(if g.viewing.is_some() {
                "gallery-preview"
            } else {
                "gallery-files"
            })
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(9.))
            .pr(px(2.));
        if let Some(row) = &g.viewing {
            container = container.child(prefix);
            if !rows.contains(row) {
                return root
                    .child(container.child(note(t, CHANGED)))
                    .into_any_element();
            }
            let pinned = row.clone();
            let remove = row.clone();
            let locate = row.clone();
            let mut buttons =
                line()
                    .flex_wrap()
                    .child(
                        button(
                            "gallery-pin",
                            t,
                            if row.pinned { "Unpin" } else { "Pin" },
                            Weight::Plain,
                        )
                        .disabled(g.ticket.is_some())
                        .on_press(
                            cx.listener(move |v, _, _, cx| v.edit_output(pinned.clone(), true, cx)),
                        ),
                    )
                    .child(
                        button("gallery-locate", t, "Locate…", Weight::Plain)
                            .disabled(g.ticket.is_some())
                            .on_press(cx.listener(move |v, _, _, cx| {
                                v.load_preview(locate.clone(), true, cx)
                            })),
                    )
                    .child(
                        button("gallery-forget", t, "Remove…", Weight::Plain)
                            .disabled(g.ticket.is_some())
                            .on_press(cx.listener(move |v, _, _, cx| {
                                v.edit_output(remove.clone(), false, cx)
                            })),
                    );
            if g.preview.is_some() && !agents::personal::private_test() {
                let file = row.path.clone();
                buttons = buttons.child(
                    button("gallery-show", t, "Reveal file", Weight::Plain).on_press(cx.listener(
                        move |v, _, _, cx| {
                            if v.output_scope(cx).is_ok() {
                                cx.reveal_path(&file);
                            }
                        },
                    )),
                );
            }
            if g.preview.is_some() && (row.size <= 65536 || row.kind == Format::Image) {
                buttons = buttons.child(
                    button("gallery-attach", t, "Attach copy", Weight::Quiet)
                        .on_press(cx.listener(|v, _, _, cx| v.attach_output(cx))),
                );
            }
            let mut detail = panel(t)
                .child(title(row.name()))
                .child(note(t, row.path.to_string_lossy().to_string()))
                .child(note(
                    t,
                    format!("{}  ·  {} KB", row.kind.label(), row.size.div_ceil(1024)),
                ));
            if !row.sites.is_empty() {
                detail = detail.child(note(t, format!("Source sites · {}", row.sites.join(", "))));
            }
            if let Some(confirm) = g.confirm.clone() {
                detail = detail
                    .child(note(
                        t,
                        "Remove this link from Outputs? The file will stay on disk.",
                    ))
                    .child(
                        line()
                            .child(
                                button("gallery-cancel", t, "Keep", Weight::Plain)
                                    .on_press(cx.listener(|v, _, w, cx| v.leave_gallery(w, cx))),
                            )
                            .child(
                                button("gallery-remove", t, "Remove link", Weight::Quiet).on_press(
                                    cx.listener(move |v, _, _, cx| {
                                        v.edit_output(confirm.clone(), false, cx)
                                    }),
                                ),
                            ),
                    );
            } else {
                detail = detail.child(buttons);
            }
            body = body.child(detail);
            if g.ticket.is_some() {
                body = body.child(note(t, "Checking the file…"));
            }
            if let Some(preview) = &g.preview {
                body = match preview {
                    Preview::Picture(image, _) => body.child(
                        gpui::img(image.clone())
                            .w_full()
                            .h(px(315.))
                            .flex_none()
                            .object_fit(gpui::ObjectFit::Contain),
                    ),
                    Preview::Text(text) => {
                        let end = text.floor_char_boundary(text.len().min(64 * 1024));
                        body.child(panel(t).child(div().child(text[..end].to_string()))
                            .when(end<text.len(),|el|el.child(note(t,"Showing the first 64 KB. Reveal the saved file to read the rest."))))
                    }
                };
            }
        } else {
            container=container.child(prefix.child(button("gallery-layout",t,if g.grid{"List"}else{"Grid"},Weight::Plain)
                .on_press(cx.listener(|v,_,_,cx|if let Some(g)=&mut v.gallery{g.grid=!g.grid;cx.notify();}))))
                .child(field(t,"gallery-filter","Filter outputs",&g.filter))
                .child(note(t,"Files you chose to list in this profile. Removing a link keeps the original file."));
            let query = g.filter.read(cx).text().trim().to_lowercase();
            let mut list = rows
                .iter()
                .filter(|row| {
                    query.is_empty()
                        || format!(
                            "{} {} {}",
                            row.name(),
                            row.kind.label(),
                            row.sites.join(" ")
                        )
                        .to_lowercase()
                        .contains(&query)
                })
                .collect::<Vec<_>>();
            list.sort_by_key(|r| !r.pinned);
            let mut tiles = div().flex().flex_none().flex_col().gap(px(8.));
            if g.grid {
                tiles = tiles.flex_row().flex_wrap();
            }
            for (i, row) in list.iter().take(g.limit).enumerate() {
                let row = (*row).clone();
                let date = chrono::DateTime::from_timestamp(row.when, 0)
                    .map(|d| d.with_timezone(&chrono::Local).format("%b %-d").to_string())
                    .unwrap_or_default();
                let status = if row.pinned { "Pinned · " } else { "" };
                let mut tile = panel(t).p(px(10.)).gap(px(6.)).child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .child(title(row.name()).flex_none().w_full())
                        .child(
                            note(t, format!("{status}{} · {date}", row.kind.label())).truncate(),
                        ),
                );
                let open = button(("gallery-open", i), t, "Preview", Weight::Quiet).on_press(
                    cx.listener(move |me, _, _, cx| me.load_preview(row.clone(), false, cx)),
                );
                if g.grid {
                    tile = tile.w(gpui::relative(0.48)).child(line().child(open));
                } else {
                    tile = tile.flex_row().items_center().child(open);
                }
                tiles = tiles.child(tile);
            }
            if list.is_empty() {
                body=body.child(note(t,if query.is_empty(){"No saved outputs yet. Turn on List in Outputs when saving a result, report or conversation."}else{"No matching files."}));
            }
            body = body.child(tiles);
            if list.len() > g.limit {
                body = body.child(
                    button("gallery-more", t, "Show more", Weight::Plain).on_press(cx.listener(
                        |v, _, _, cx| {
                            if let Some(g) = &mut v.gallery {
                                g.limit += 20;
                                cx.notify();
                            }
                        },
                    )),
                );
            }
        }
        if let Some(notice) = g.notice {
            container = container.child(note(t, notice));
        }
        root = root.child(container.child(body));
        root.into_any_element()
    }
}
