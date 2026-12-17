use super::*;
use gpui::{
    Bounds, Global, Pixels, Render, Window, WindowBounds, WindowHandle, WindowKind, WindowOptions,
    point, size,
};
use serde::{Deserialize, Serialize};

#[derive(Default)]
pub(super) struct Stack {
    editors: Vec<Entity<Composer>>,
    index: usize,
}
enum Pick {
    Show,
    New,
    Step(bool),
    Task(String),
}
impl Stack {
    pub(super) fn forget(&mut self, agent: &str, cx: &App) {
        let current = self.editors.get(self.index).cloned();
        self.editors
            .retain(|v| v.read(cx).agent.as_deref() != Some(agent));
        self.index = self
            .editors
            .iter()
            .position(|v| Some(v) == current.as_ref())
            .unwrap_or_default();
    }
    fn select(
        &mut self,
        owner: WeakEntity<Shell>,
        profile: u64,
        pick: Pick,
        cx: &mut App,
    ) -> Entity<Composer> {
        let scope = Scope {
            origin: Origin::Mini,
            profile,
        };
        let mut task = None;
        let add = match pick {
            Pick::Show => self.editors.is_empty(),
            Pick::Step(forward) => {
                let n = self.editors.len().max(1);
                self.index = (self.index + if forward { 1 } else { n - 1 }) % n;
                self.editors.is_empty()
            }
            Pick::Task(agent) => {
                if let Some(i) = self
                    .editors
                    .iter()
                    .position(|v| v.read(cx).agent.as_ref() == Some(&agent))
                {
                    self.index = i;
                    false
                } else {
                    task = Some(agent);
                    true
                }
            }
            Pick::New => {
                if let Some(i) = self.editors.iter().position(|v| {
                    let e = v.read(cx);
                    e.agent.is_none()
                        && e.input.read(cx).text().is_empty()
                        && e.pages.is_empty()
                        && !e.sending
                        && e.attached.is_empty()
                        && e.materials.is_empty()
                }) {
                    self.index = i;
                    false
                } else {
                    true
                }
            }
        };
        if add {
            if self.editors.len() >= 12 {
                if let Some(i) = self.editors.iter().position(|v| {
                    let e = v.read(cx);
                    e.agent.is_some()
                        && e.input.read(cx).text().is_empty()
                        && !e.sending
                        && e.pages.is_empty()
                        && e.attached.is_empty()
                        && e.materials.is_empty()
                }) {
                    self.editors.remove(i);
                } else {
                    let current = self.editors[self.index].clone();
                    current.update(cx, |v, cx| {
                        v.notice = Some("Finish a draft before opening another session.".into());
                        cx.notify();
                    });
                    return current;
                }
            }
            let editor = cx.new(|cx| {
                let mut composer = Composer::new(owner, scope, None, cx);
                composer.agent = task;
                composer
            });
            self.index = self.editors.len();
            self.editors.push(editor);
        }
        self.editors[self.index].clone()
    }
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Placement {
    shortcut: u8,
    bounds: Option<[f32; 4]>,
    display: Option<String>,
}
fn path() -> std::path::PathBuf {
    std::path::Path::new(&crate::profile_dir()).join("MiniWindow")
}
fn load() -> Placement {
    std::fs::read(path())
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}
fn save(place: &Placement) -> Result<(), &'static str> {
    let data = serde_json::to_vec(place).map_err(|_| "Can’t save the window size.")?;
    crate::agents::clients::write_private(&path(), &data)
        .map_err(|_| "Can’t save mini popup preferences.")
}
pub fn shortcut() -> u8 {
    load().shortcut.min(3)
}
pub fn set_shortcut(value: u8) -> Result<(), &'static str> {
    let mut prefs = load();
    prefs.shortcut = value;
    save(&prefs)
}
fn save_position(window: &Window, cx: &App) {
    let Some(display) = window.display(cx) else {
        return;
    };
    let mut saved = load();
    let frame = window.bounds();
    let point = frame.origin - display.visible_bounds().origin;
    saved.bounds = Some([
        point.x.into(),
        point.y.into(),
        frame.size.width.into(),
        frame.size.height.into(),
    ]);
    saved.display = display.uuid().ok().map(|u| u.to_string());
    if !agents::personal::private_test() {
        _ = save(&saved);
    }
}
fn fit(area: Bounds<Pixels>, placement: Option<[f32; 4]>) -> Bounds<Pixels> {
    let w = f32::from(area.size.width).max(1.);
    let h = f32::from(area.size.height).max(1.);
    let [x, y, width, height] = placement
        .filter(|v| v.iter().all(|n| n.is_finite()))
        .unwrap_or([(w - 610.) * 0.5, (h - 410.) * 0.4, 610., 410.]);
    let width = width.max(460.).min(w);
    let height = height.max(310.).min(h);
    Bounds::new(
        area.origin + point(px(x.clamp(0., w - width)), px(y.clamp(0., h - height))),
        size(px(width), px(height)),
    )
}

struct Open(WindowHandle<Panel>, Option<fn()>);
impl Global for Open {}
struct Panel {
    owner: WeakEntity<Shell>,
    profile: u64,
    editor: Entity<Composer>,
}
impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self
            .owner
            .upgrade()
            .is_none_or(|s| s.read(cx).ask_profile() != Some(self.profile))
        {
            cx.defer(close);
            return div().into_any_element();
        }
        div()
            .size_full()
            .children(woven_ui::probe::frame())
            .child(self.editor.clone())
            .into_any_element()
    }
}
fn editor(owner: &Entity<Shell>, profile: u64, pick: Pick, cx: &mut App) -> Entity<Composer> {
    let weak = owner.downgrade();
    owner.update(cx, |s, cx| {
        s.desktop
            .ask
            .small
            .entry(profile)
            .or_default()
            .select(weak, profile, pick, cx)
    })
}
fn change(pick: Pick, cx: &mut App) {
    let Some(handle) = cx.try_global::<Open>().map(|o| o.0) else {
        return;
    };
    _ = handle.update(cx, |panel, window, cx| {
        let Some(owner) = panel
            .owner
            .upgrade()
            .filter(|s| s.read(cx).ask_profile() == Some(panel.profile))
        else {
            cx.defer(close);
            return;
        };
        panel.editor.update(cx, |e, cx| e.deactivate(cx));
        panel.editor = editor(&owner, panel.profile, pick, cx);
        if crate::checked() {
            crate::log!("browser: switched Mini session");
        }
        panel.editor.update(cx, |e, cx| e.activate(true, cx));
        window.focus(&panel.editor.focus_handle(cx), cx);
        cx.notify();
    });
}
pub(super) fn select(id: Option<String>, cx: &mut App) {
    change(id.map_or(Pick::New, Pick::Task), cx);
}
pub(super) fn step(forward: bool, cx: &mut App) {
    change(Pick::Step(forward), cx);
}
fn releasing(window: &Window, cx: &mut App) {
    if !cx.has_global::<Open>() {
        return;
    }
    save_position(window, cx);
    if let Some(restore) = cx.remove_global::<Open>().1 {
        cx.defer(move |_| restore());
    }
}
pub(crate) fn lock(cx: &mut App) {
    if cx.has_global::<Open>() {
        cx.global_mut::<Open>().1 = None;
    }
    close(cx);
}
pub fn close(cx: &mut App) {
    let Some(handle) = cx.try_global::<Open>().map(|o| o.0) else {
        return;
    };
    if handle
        .update(cx, |p, w, cx| {
            releasing(w, cx);
            p.editor.update(cx, |e, cx| e.deactivate(cx));
            w.remove_window();
        })
        .is_err()
        && cx.has_global::<Open>()
    {
        cx.remove_global::<Open>();
    }
}
pub fn showing(cx: &App) -> bool {
    cx.has_global::<Open>()
}
pub fn open(owner: Entity<Shell>, restore: Option<fn()>, cx: &mut App) -> Result<(), &'static str> {
    if showing(cx) {
        close(cx);
        return Ok(());
    }
    let profile = owner
        .read(cx)
        .ask_profile()
        .ok_or("Choose a regular browser window first.")?;
    let place = load();
    let displays = cx.displays();
    let screen = if let Some(value) = std::env::var_os("HEADLESS_STAGE_DISPLAY") {
        let id = value
            .to_str()
            .and_then(|value| value.parse::<u64>().ok())
            .ok_or("No private display.")?;
        displays
            .into_iter()
            .find(|display| u64::from(display.id()) == id)
    } else {
        let last = place.display.and_then(|id| {
            displays
                .into_iter()
                .find(|d| d.uuid().is_ok_and(|v| v.to_string() == id))
        });
        last.or_else(|| {
            cx.active_window()
                .or_else(|| cx.windows().into_iter().next())
                .and_then(|handle| {
                    handle
                        .update(cx, |_, window, cx| window.display(cx))
                        .ok()
                        .flatten()
                })
        })
        .or_else(|| cx.primary_display())
    }
    .ok_or("No display is available.")?;
    let frame = fit(screen.visible_bounds(), place.bounds);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(frame)),
        kind: WindowKind::Floating,
        titlebar: Some(gpui::TitlebarOptions {
            title: Some(crate::product::MINI.into()),
            appears_transparent: true,
            traffic_light_position: None,
        }),
        display_id: Some(screen.id()),
        app_owns_titlebar_drag: true,
        is_movable: true,
        is_resizable: true,
        is_minimizable: false,
        window_min_size: Some(size(px(460.), px(310.))),
        ..Default::default()
    };
    let editor = editor(&owner, profile, Pick::Show, cx);
    let restore_editor = editor.clone();
    let weak = owner.downgrade();
    let handle = cx.open_window(options, move |w, cx| {
        woven_ui::probe::register(w, "mini", cx);
        w.on_window_should_close(cx, |window, cx| {
            if let Some(panel) = window.root::<Panel>().flatten() {
                let active = panel.read(cx).editor.clone();
                active.update(cx, |e, cx| e.deactivate(cx));
            }
            releasing(window, cx);
            true
        });
        editor.update(cx, |e, cx| e.activate(true, cx));
        w.activate_window();
        w.focus(&editor.focus_handle(cx), cx);
        cx.new(|cx| {
            cx.observe(&owner, |panel: &mut Panel, shell, cx| {
                if shell.read(cx).ask_profile() != Some(panel.profile) {
                    cx.defer(close);
                }
            })
            .detach();
            cx.observe_release(&owner, |_, _, cx| cx.defer(close))
                .detach();
            Panel {
                owner: weak,
                profile,
                editor,
            }
        })
    });
    let Ok(handle) = handle else {
        restore_editor.update(cx, |v, cx| v.deactivate(cx));
        return Err("Couldn’t open the popup.");
    };
    cx.set_global(Open(handle, restore));
    let _ = handle.update(cx, |p, w, cx| {
        if let Some(s) = p.owner.upgrade() {
            s.read(cx).browser.float_mini(w);
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lost_monitor_or_stale_bounds_stay_inside_visible_area() {
        let area = Bounds::new(point(px(-1400.), px(120.)), size(px(1120.), px(700.)));
        let bounds = fit(area, Some([1700., -220., 530., 2000.]));
        assert_eq!(bounds.origin, point(px(-810.), px(120.)));
        assert_eq!(bounds.size, size(px(530.), px(700.)));
        assert_eq!(fit(area, Some([f32::NAN; 4])), fit(area, None));
    }
}
