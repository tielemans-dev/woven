use std::{
    cell::{Cell, RefCell},
    ffi::c_void,
    io::{Read as _, Write as _},
    os::{fd::AsFd as _, unix::net::UnixStream},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

use browser::log;
use serde_json::Value;
use wayland_client::{
    Connection, Dispatch, EventQueue, QueueHandle, delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{wl_pointer, wl_registry, wl_seat::WlSeat},
};
use wayland_protocols_misc::zwp_input_method_v2::client::{
    zwp_input_method_manager_v2::ZwpInputMethodManagerV2,
    zwp_input_method_v2::{self, ZwpInputMethodV2},
};
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::{
    zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1,
    zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1,
};
use wayland_protocols_wlr::virtual_pointer::v1::client::{
    zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1,
    zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1,
};
use xkbcommon::xkb;

use crate::{CX, WINDOWS, bc, drive, floats, overlays};

const SHIFT: u16 = 1;
const CONTROL: u16 = 4;
const ALT: u16 = 8;
const MODIFIER_KEYS: [(u16, u32); 3] = [(CONTROL, 29), (ALT, 56), (SHIFT, 42)];
const BTN_LEFT: u32 = 0x110;
const BTN_RIGHT: u32 = 0x111;
const BTN_MIDDLE: u32 = 0x112;
const BTN_SIDE: u32 = 0x113;
const BTN_EXTRA: u32 = 0x114;
const SUBPOINTS: f64 = 100.;
const RUN_COMMAND: u32 = 0;
const GET_WORKSPACES: u32 = 1;
const GET_OUTPUTS: u32 = 3;
const GET_TREE: u32 = 4;
const GET_INPUTS: u32 = 100;

struct Session {
    queue: EventQueue<State>,
    pointer: ZwlrVirtualPointerV1,
    keyboard: ZwpVirtualKeyboardV1,
    keymap: xkb::Keymap,
    seat: WlSeat,
    input_methods: Option<ZwpInputMethodManagerV2>,
    input_method: Option<ZwpInputMethodV2>,
    extent: (f64, f64),
    started: Instant,
}

struct State;

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(State: ignore WlSeat);
delegate_noop!(State: ZwlrVirtualPointerManagerV1);
delegate_noop!(State: ZwlrVirtualPointerV1);
delegate_noop!(State: ZwpVirtualKeyboardManagerV1);
delegate_noop!(State: ZwpVirtualKeyboardV1);
delegate_noop!(State: ZwpInputMethodManagerV2);

impl Dispatch<ZwpInputMethodV2, ()> for State {
    fn event(
        _: &mut Self,
        _: &ZwpInputMethodV2,
        event: zwp_input_method_v2::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwp_input_method_v2::Event::Activate => IM_PENDING.set(Some(true)),
            zwp_input_method_v2::Event::Deactivate => IM_PENDING.set(Some(false)),
            zwp_input_method_v2::Event::Done => {
                IM_FRESH.set(false);
                if let Some(active) = IM_PENDING.take() {
                    IM_ACTIVE.set(active);
                    drive::input_method_reset();
                }
                IM_DONES.set(IM_DONES.get().wrapping_add(1));
            }
            zwp_input_method_v2::Event::Unavailable => IM_UNAVAILABLE.set(true),
            _ => {}
        }
    }
}

thread_local! {
    static SESSION: RefCell<Option<Session>> = const { RefCell::new(None) };
    static MADE: RefCell<Vec<bc::bc_id>> = const { RefCell::new(Vec::new()) };
    static PAIRED: RefCell<Vec<(bc::bc_id, i64)>> = const { RefCell::new(Vec::new()) };
    static DRIVEN: Cell<usize> = const { Cell::new(0) };
    static FLAGS: Cell<u16> = const { Cell::new(0) };
    static KEY_FLAGS: Cell<u16> = const { Cell::new(0) };
    static WALK: Cell<bool> = const { Cell::new(false) };
    static REPEATED: Cell<bool> = const { Cell::new(false) };
    static LAST_CLICK: Cell<Option<(Instant, f64, f64, u32)>> = const { Cell::new(None) };
    static POINTER: Cell<Option<(f64, f64)>> = const { Cell::new(None) };
    static PIP_HELD: Cell<Option<(f64, f64, [f64; 4])>> = const { Cell::new(None) };
    static ADDED: RefCell<Option<String>> = const { RefCell::new(None) };
    static IM_ACTIVE: Cell<bool> = const { Cell::new(false) };
    static IM_PENDING: Cell<Option<bool>> = const { Cell::new(None) };
    static IM_DONES: Cell<u32> = const { Cell::new(0) };
    static IM_UNAVAILABLE: Cell<bool> = const { Cell::new(false) };
    static IM_FRESH: Cell<bool> = const { Cell::new(false) };
}

pub(crate) fn start() {
    if std::env::var_os("WAYLAND_DISPLAY").is_none() {
        return;
    }
    match open() {
        Ok(session) => {
            log!("browser: drive input through sway's virtual pointer and keyboard");
            SESSION.set(Some(session));
            ON.store(true, Ordering::Relaxed);
        }
        Err(why) => log!("browser: drive has no input under Wayland: {why}"),
    }
}

static ON: AtomicBool = AtomicBool::new(false);

pub(crate) fn await_first_focus() {
    if !ON.load(Ordering::Relaxed) {
        return;
    }
    let until = Instant::now() + Duration::from_secs(5);
    while !ours().iter().any(|node| node.focused) && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
}

pub(crate) fn on() -> bool {
    SESSION.with_borrow(Option::is_some)
}

pub(crate) fn headless_sway() -> Result<Vec<Value>, String> {
    let outputs = sway(GET_OUTPUTS, "").ok_or("no sway at SWAYSOCK")?;
    let outputs = outputs.as_array().ok_or("sway listed no outputs")?;
    let headless = |output: &Value| {
        output["name"]
            .as_str()
            .is_some_and(|name| name.starts_with("HEADLESS-"))
    };
    if outputs.is_empty() || !outputs.iter().all(headless) {
        return Err("sway's outputs aren't all headless".into());
    }
    Ok(outputs.clone())
}

fn open() -> Result<Session, String> {
    let display = std::env::var("WAYLAND_DISPLAY").unwrap_or_default();
    let headless = std::env::var("BROWSER_HEADLESS").unwrap_or_default();
    if display.is_empty() || display != headless {
        return Err("WAYLAND_DISPLAY isn't tools/headless.sh's session".into());
    }
    let outputs = headless_sway()?;
    let extent = extent(&outputs);
    let connection = Connection::connect_to_env().map_err(|e| e.to_string())?;
    let (globals, mut queue) =
        registry_queue_init::<State>(&connection).map_err(|e| e.to_string())?;
    let handle = queue.handle();
    let seat: WlSeat = globals
        .bind(&handle, 1..=1, ())
        .map_err(|e| e.to_string())?;
    let pointers: ZwlrVirtualPointerManagerV1 = globals
        .bind(&handle, 1..=2, ())
        .map_err(|e| e.to_string())?;
    let keyboards: ZwpVirtualKeyboardManagerV1 = globals
        .bind(&handle, 1..=1, ())
        .map_err(|e| e.to_string())?;
    let input_methods: Option<ZwpInputMethodManagerV2> = globals.bind(&handle, 1..=1, ()).ok();
    let pointer = pointers.create_virtual_pointer(Some(&seat), &handle, ());
    let keyboard = keyboards.create_virtual_keyboard(&seat, &handle, ());
    let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
    let keymap = xkb::Keymap::new_from_names(&context, "evdev", "pc105", "us", "", None, 0)
        .ok_or("xkbcommon has no us keymap")?;
    let mut text = keymap
        .get_as_string(xkb::KEYMAP_FORMAT_TEXT_V1)
        .into_bytes();
    text.push(0);
    let path = std::env::temp_dir().join(format!("ilo-drive-keymap-{}", std::process::id()));
    let mut file = std::fs::File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .open(&path)
        .map_err(|e| e.to_string())?;
    _ = std::fs::remove_file(&path);
    file.write_all(&text).map_err(|e| e.to_string())?;
    keyboard.keymap(xkb::KEYMAP_FORMAT_TEXT_V1, file.as_fd(), text.len() as u32);
    queue.roundtrip(&mut State).map_err(|e| e.to_string())?;
    Ok(Session {
        queue,
        pointer,
        keyboard,
        keymap,
        seat,
        input_methods,
        input_method: None,
        extent,
        started: Instant::now(),
    })
}

fn extent(outputs: &[Value]) -> (f64, f64) {
    outputs
        .iter()
        .fold((0f64, 0f64), |(width, height), output| {
            let rect = &output["rect"];
            let right = number(&rect["x"]) + number(&rect["width"]);
            let bottom = number(&rect["y"]) + number(&rect["height"]);
            (width.max(right), height.max(bottom))
        })
}

fn outputs_once(done: impl Fn(&[String]) -> bool) -> Option<Vec<String>> {
    let until = Instant::now() + Duration::from_secs(2);
    loop {
        let outputs = sway(GET_OUTPUTS, "")?;
        let names: Vec<String> = (outputs.as_array()?.iter())
            .filter_map(|output| Some(output["name"].as_str()?.to_owned()))
            .collect();
        if done(&names) {
            let extent = extent(outputs.as_array()?);
            SESSION.with_borrow_mut(|session| session.as_mut().map(|s| s.extent = extent));
            return Some(names);
        }
        if Instant::now() > until {
            return None;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn display_add(width: f64, height: f64) -> Option<()> {
    let before = outputs_once(|_| true)?;
    let (right, _) = SESSION.with_borrow(|session| session.as_ref().map(|s| s.extent))?;
    for output in sway(GET_OUTPUTS, "")?.as_array()? {
        let (name, rect) = (output["name"].as_str()?, &output["rect"]);
        let (x, y) = (number(&rect["x"]), number(&rect["y"]));
        sway_command(&format!("output {name} position {x} {y}"))?;
    }
    sway_command("create_output")?;
    let names = outputs_once(|names| names.iter().any(|name| !before.contains(name)))?;
    let name = names.into_iter().find(|name| !before.contains(name))?;
    sway_command(&format!(
        "output {name} resolution {width}x{height} position {right} 0 scale 1"
    ))?;
    outputs_once(|_| true)?;
    log!("browser: display added at {right:.0} 0 {width:.0} {height:.0}");
    ADDED.set(Some(name));
    Some(())
}

fn display_remove() -> Option<()> {
    let name = ADDED.take()?;
    sway_command(&format!("output {name} unplug"))?;
    outputs_once(|names| !names.contains(&name))?;
    let workspaces = sway(GET_WORKSPACES, "")?;
    let workspaces = workspaces.as_array()?;
    let is = |ws: &Value, key: &str| ws[key].as_bool() == Some(true);
    if let Some(hidden) = workspaces
        .iter()
        .find(|ws| is(ws, "focused") && !is(ws, "visible"))
    {
        let shown = workspaces
            .iter()
            .find(|ws| is(ws, "visible") && ws["output"] == hidden["output"])?;
        let (shown, hidden) = (shown["name"].as_str()?, hidden["name"].as_str()?);
        sway_command(&format!("workspace \"{shown}\""))?;
        sway_command(&format!("workspace \"{hidden}\""))?;
    }
    log!("browser: display removed");
    Some(())
}

fn number(value: &Value) -> f64 {
    value.as_f64().unwrap_or(0.)
}

fn sway(kind: u32, payload: &str) -> Option<Value> {
    let mut stream = UnixStream::connect(std::env::var_os("SWAYSOCK")?).ok()?;
    let mut message = b"i3-ipc".to_vec();
    message.extend((payload.len() as u32).to_ne_bytes());
    message.extend(kind.to_ne_bytes());
    message.extend(payload.as_bytes());
    stream.write_all(&message).ok()?;
    let mut header = [0u8; 14];
    stream.read_exact(&mut header).ok()?;
    let length = u32::from_ne_bytes(header[6..10].try_into().ok()?) as usize;
    let mut body = vec![0; length];
    stream.read_exact(&mut body).ok()?;
    serde_json::from_slice(&body).ok()
}

fn sway_command(command: &str) -> Option<()> {
    let answer = sway(RUN_COMMAND, command)?;
    (answer.as_array()?.iter())
        .all(|each| each["success"].as_bool() == Some(true))
        .then_some(())
}

#[derive(Clone)]
struct Node {
    id: i64,
    app_id: String,
    name: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    focused: bool,
    full_screen: bool,
}

impl Node {
    fn is_settings(&self) -> bool {
        self.app_id.is_empty()
    }
}

fn ours() -> Vec<Node> {
    fn walk(node: &Value, out: &mut Vec<Node>) {
        let pid = node["pid"].as_u64();
        let own = u64::from(std::process::id());
        if pid.is_some_and(|pid| pid == own || browser::flatpak::in_flatpak()) {
            let (rect, window) = (&node["rect"], &node["window_rect"]);
            out.push(Node {
                id: node["id"].as_i64().unwrap_or(-1),
                app_id: node["app_id"].as_str().unwrap_or_default().to_string(),
                name: node["name"].as_str().unwrap_or_default().to_string(),
                x: number(&rect["x"]) + number(&window["x"]),
                y: number(&rect["y"]) + number(&window["y"]),
                width: number(&window["width"]),
                height: number(&window["height"]),
                focused: node["focused"].as_bool() == Some(true),
                full_screen: node["fullscreen_mode"]
                    .as_u64()
                    .is_some_and(|mode| mode != 0),
            });
        }
        for child in ["nodes", "floating_nodes"]
            .iter()
            .filter_map(|key| node[*key].as_array())
        {
            child.iter().for_each(|each| walk(each, out));
        }
    }
    let mut out = Vec::new();
    if let Some(tree) = sway(GET_TREE, "") {
        walk(&tree, &mut out);
    }
    out
}

fn every_window() -> Vec<(Node, Option<u64>)> {
    fn walk(node: &Value, out: &mut Vec<(Node, Option<u64>)>) {
        if let Some(pid) = node["pid"].as_u64() {
            let (rect, window) = (&node["rect"], &node["window_rect"]);
            out.push((
                Node {
                    id: node["id"].as_i64().unwrap_or(-1),
                    app_id: node["app_id"].as_str().unwrap_or_default().to_string(),
                    name: node["name"].as_str().unwrap_or_default().to_string(),
                    x: number(&rect["x"]) + number(&window["x"]),
                    y: number(&rect["y"]) + number(&window["y"]),
                    width: number(&window["width"]),
                    height: number(&window["height"]),
                    focused: node["focused"].as_bool() == Some(true),
                    full_screen: node["fullscreen_mode"]
                        .as_u64()
                        .is_some_and(|mode| mode != 0),
                },
                Some(pid),
            ));
        }
        for child in ["nodes", "floating_nodes"]
            .iter()
            .filter_map(|key| node[*key].as_array())
        {
            child.iter().for_each(|each| walk(each, out));
        }
    }
    let mut out = Vec::new();
    if let Some(tree) = sway(GET_TREE, "") {
        walk(&tree, &mut out);
    }
    out
}

fn stack() -> Option<()> {
    let (_, driven) = driven()?;
    let own = u64::from(std::process::id());
    let open = browsers(&ours());
    let mut front: Vec<(Node, Option<u64>)> = every_window().into_iter().rev().collect();
    front.sort_by_key(|(node, _)| !node.full_screen);
    let overlaps = |node: &Node| {
        node.x < driven.x + driven.width
            && driven.x < node.x + node.width
            && node.y < driven.y + driven.height
            && driven.y < node.y + node.height
    };
    let mut stack = Vec::new();
    for (node, pid) in &front {
        if node.id == driven.id {
            stack.push("driven".to_string());
            break;
        }
        if !overlaps(node) {
            continue;
        }
        let ours = pid.is_some_and(|pid| pid == own || browser::flatpak::in_flatpak());
        stack.push(match open.iter().find(|(_, each)| each.id == node.id) {
            Some(&(id, _)) => name_of(id),
            None if ours => format!("ilo {}", node.name),
            None => format!("other {}", node.name),
        });
    }
    log!("browser: stack {}", stack.join(", "));
    Some(())
}

fn describe(nodes: &[Node]) {
    for node in nodes {
        log!(
            "browser: drive sway window {} app {:?} titled {:?} at {:.0},{:.0} {:.0}x{:.0}{}",
            node.id,
            node.app_id,
            node.name,
            node.x,
            node.y,
            node.width,
            node.height,
            if node.focused { ", focused" } else { "" }
        );
    }
}

fn browsers(nodes: &[Node]) -> Vec<(bc::bc_id, Node)> {
    let open: Vec<bc::bc_id> =
        WINDOWS.with_borrow(|windows| windows.iter().map(|w| w.id).collect());
    let shown: Vec<&Node> = nodes.iter().filter(|node| !node.is_settings()).collect();
    PAIRED.with_borrow_mut(|paired| {
        let mut ids: Vec<_> = (open.iter())
            .filter(|id| !paired.iter().any(|(each, _)| each == *id))
            .copied()
            .collect();
        ids.sort();
        let mut fresh: Vec<_> = (shown.iter())
            .filter(|node| !paired.iter().any(|&(_, each)| each == node.id))
            .map(|node| node.id)
            .collect();
        fresh.sort();
        paired.extend(ids.into_iter().zip(fresh));
        (paired.iter())
            .filter(|(id, _)| open.contains(id))
            .filter_map(|&(id, con)| Some((id, (*shown.iter().find(|n| n.id == con)?).clone())))
            .collect()
    })
}

pub(crate) fn window_made(id: bc::bc_id) {
    MADE.with_borrow_mut(|made| made.push(id));
}

fn browser(index: usize) -> Option<(bc::bc_id, Node)> {
    let nodes = ours();
    let open = browsers(&nodes);
    let id = MADE.with_borrow(|made| made.get(index).copied())?;
    let found = open.into_iter().find(|&(each, _)| each == id);
    if found.is_none() {
        describe(&nodes);
    }
    found
}

fn driven() -> Option<(bc::bc_id, Node)> {
    browser(DRIVEN.get())
}

pub(crate) fn driven_id() -> Option<bc::bc_id> {
    driven().map(|(id, _)| id)
}

fn stacked() -> Vec<(bc::bc_id, Node)> {
    let nodes = ours();
    let open = browsers(&nodes);
    let mut open: Vec<_> = (nodes.iter().rev())
        .filter_map(|node| open.iter().find(|(_, each)| each.id == node.id).cloned())
        .collect();
    open.sort_by_key(|(_, node)| !node.full_screen);
    open
}

fn name_of(id: bc::bc_id) -> String {
    let index = MADE.with_borrow(|made| made.iter().position(|&each| each == id));
    index.map_or_else(
        || "none".to_string(),
        |index| format!("window {}", index + 1),
    )
}

fn focused_browser() -> Option<bc::bc_id> {
    let nodes = ours();
    let focused = nodes.iter().find(|node| node.focused)?;
    browsers(&nodes)
        .into_iter()
        .find(|(_, node)| node.id == focused.id)
        .map(|(id, _)| id)
}

fn focused_own_window() -> Option<String> {
    let nodes = ours();
    let node = nodes
        .iter()
        .find(|node| node.focused && node.is_settings())?;
    Some(format!("GPUIWindow {:.0}x{:.0}", node.width, node.height))
}

pub(crate) fn key_title() -> Option<String> {
    let nodes = ours();
    let focused = nodes.iter().find(|node| node.focused)?;
    if let Some((id, _)) = browsers(&nodes)
        .into_iter()
        .find(|(_, node)| node.id == focused.id)
        && unsafe { bc::bc_window_keyboard_in_child(id) }
    {
        return Some(drive::child_title(id));
    }
    Some(focused.name.clone())
}

fn frame(at: Option<(f64, f64)>, width: f64, height: f64) -> Option<()> {
    let (id, node) = driven()?;
    let handle =
        WINDOWS.with_borrow(|windows| windows.iter().find(|w| w.id == id).map(|w| w.handle))?;
    let cx = CX.with_borrow(Clone::clone)?;
    let view = cx
        .update(|cx| handle.update(cx, |_, window, _| crate::ns_view(window)))
        .ok()?;
    let (x, y) = at.unwrap_or((node.x, node.y));
    let con = node.id;
    sway_command(&format!(
        "[con_id={con}] resize set width {width} px height {height} px, move absolute position {x} {y}"
    ))?;
    drive::resizing(view as usize, width, height);
    Some(())
}

fn overlay_frame(view: *mut c_void) -> Option<(bc::bc_id, gpui::Bounds<gpui::Pixels>)> {
    let (ui_view, bounds) = overlays::placed(view).or_else(|| floats::placed(view))?;
    let id = WINDOWS
        .with_borrow(|windows| windows.iter().find(|w| w.ui_view == ui_view).map(|w| w.id))?;
    Some((id, bounds))
}

fn key_origin() -> Option<(f64, f64)> {
    let nodes = ours();
    // Settings is a separate GPUI window. Its coordinates are relative to its
    // own surface, even when the last driven browser is still underneath.
    if let Some(node) = nodes.iter().find(|node| node.focused && node.is_settings()) {
        return Some((node.x, node.y));
    }
    if let Some((id, bounds)) = gpui_linux::shown_keyboard_overlay().and_then(overlay_frame)
        && let Some((_, node)) = browsers(&nodes).into_iter().find(|&(each, _)| each == id)
    {
        let origin = bounds.origin.map(|each| f64::from(each).trunc());
        return Some((node.x + origin.x, node.y + origin.y));
    }
    let focused = nodes.iter().find(|node| node.focused).map(|node| node.id);
    let node = match browsers(&nodes)
        .into_iter()
        .find(|(_, node)| Some(node.id) == focused)
    {
        Some((_, node)) => node,
        None => driven()?.1,
    };
    Some((node.x, node.y))
}

pub(crate) fn keyboard() -> (&'static str, &'static str, bool) {
    let nodes = ours();
    let Some(focused) = nodes.iter().find(|node| node.focused) else {
        return ("none", "none", false);
    };
    if focused.is_settings() {
        return ("GPUIWindow", "GPUIView", true);
    }
    if gpui_linux::shown_keyboard_overlay().is_some() {
        return ("GPUIPanel", "GPUIView", true);
    }
    let Some((id, _)) = browsers(&nodes)
        .into_iter()
        .find(|(_, node)| node.id == focused.id)
    else {
        return ("none", "none", true);
    };
    if unsafe { bc::bc_window_keyboard_in_child(id) } {
        return ("NativeWidgetMacNSWindow", "RenderWidgetHostViewCocoa", true);
    }
    match unsafe { bc::bc_window_keyboard_is_ui(id) } {
        true => ("BrowserCoreNSWindow", "AccessKitSubclassOfGPUIView", true),
        false => ("BrowserCoreNSWindow", "RenderWidgetHostViewCocoa", true),
    }
}

pub(crate) fn sync() {
    SESSION.with_borrow_mut(|session| {
        if let Some(session) = session {
            _ = session.queue.roundtrip(&mut State);
        }
    });
}

fn with_session<R>(f: impl FnOnce(&Session, u32) -> R) -> Option<R> {
    SESSION.with_borrow(|session| {
        let session = session.as_ref()?;
        let time = session.started.elapsed().as_millis() as u32;
        let result = f(session, time);
        _ = session.queue.flush();
        Some(result)
    })
}

fn hold(state: u16) -> Option<()> {
    with_session(|session, _| session.keyboard.modifiers(u32::from(state), 0, 0, 0))
}

fn held() -> u16 {
    FLAGS.get() | KEY_FLAGS.get() & CONTROL
}

fn walk_control(action: &str) -> u16 {
    let kept = matches!(action, "click" | "clickkey") && WALK.get();
    if kept { CONTROL } else { 0 }
}

fn motion(x: f64, y: f64) -> Option<()> {
    if others_at(x, y) {
        log!("browser: drive won't put the pointer at {x:.0},{y:.0}, in another app's window");
        return None;
    }
    with_session(|session, time| {
        let (width, height) = session.extent;
        if !(0. ..width).contains(&x) || !(0. ..height).contains(&y) {
            log!("browser: drive won't put the pointer at {x:.0},{y:.0}, off the screen");
            return None;
        }
        let at = |each: f64| (each * SUBPOINTS).round() as u32;
        let extent = |each: f64| (each * SUBPOINTS) as u32;
        (session.pointer).motion_absolute(time, at(x), at(y), extent(width), extent(height));
        session.pointer.frame();
        POINTER.set(Some((x, y)));
        Some(())
    })?
}

fn others_at(x: f64, y: f64) -> bool {
    let own = u64::from(std::process::id());
    let mut front: Vec<(Node, Option<u64>)> = every_window().into_iter().rev().collect();
    front.sort_by_key(|(node, _)| !node.full_screen);
    front
        .iter()
        .find(|(node, _)| {
            (node.x..node.x + node.width).contains(&x)
                && (node.y..node.y + node.height).contains(&y)
        })
        .is_some_and(|(_, pid)| {
            pid.is_some_and(|pid| pid != own) && !browser::flatpak::in_flatpak()
        })
}

fn button(which: u32, press: bool) -> Option<()> {
    with_session(|session, time| {
        let state = match press {
            true => wl_pointer::ButtonState::Pressed,
            false => wl_pointer::ButtonState::Released,
        };
        session.pointer.button(time, which, state);
        session.pointer.frame();
    })
}

fn first_press(x: f64, y: f64, which: u32, again: bool) {
    if !again
        && let Some((then, last_x, last_y, last_which)) = LAST_CLICK.get()
        && last_which == which
        && (last_x - x).abs() <= 5.
        && (last_y - y).abs() <= 5.
    {
        std::thread::sleep(std::time::Duration::from_millis(550).saturating_sub(then.elapsed()));
    }
    LAST_CLICK.set(Some((Instant::now(), x, y, which)));
}

fn with_modifiers(state: u16, events: impl FnOnce() -> Option<()>) -> Option<()> {
    hold(state | FLAGS.get())?;
    KEY_FLAGS.set(KEY_FLAGS.get() & !CONTROL);
    WALK.set(false);
    let done = events();
    hold(held())?;
    done
}

fn click(x: f64, y: f64, which: u32, state: u16, again: bool) -> Option<()> {
    first_press(x, y, which, again);
    motion(x, y)?;
    with_modifiers(state, || {
        button(which, true)?;
        button(which, false)
    })
}

fn in_driven(x: f64, y: f64) -> Option<(f64, f64)> {
    let (_, node) = driven()?;
    Some((node.x + x, node.y + y))
}

pub(crate) fn in_driven_window(x: f64, y: f64) -> Option<(bc::bc_id, (f64, f64))> {
    let (id, node) = driven()?;
    Some((id, (node.x + x, node.y + y)))
}

pub(crate) fn pointer_to(x: f64, y: f64) -> Option<()> {
    motion(x, y)
}

pub(crate) fn left_button(press: bool) -> Option<()> {
    with_modifiers(0, || button(BTN_LEFT, press))
}

pub(crate) fn output_corner(size: f64) -> Option<(f64, f64)> {
    let outputs = sway(GET_OUTPUTS, "")?;
    let outputs = outputs.as_array()?;
    let output = (outputs.iter())
        .find(|output| output["focused"].as_bool() == Some(true))
        .or(outputs.first())?;
    let rect = &output["rect"];
    let right = number(&rect["x"]) + number(&rect["width"]);
    let bottom = number(&rect["y"]) + number(&rect["height"]);
    Some((right - size / 2., bottom - size / 2.))
}

fn keycode(keysym: u32) -> Option<(u32, bool)> {
    SESSION.with_borrow(|session| {
        let keymap = &session.as_ref()?.keymap;
        let (first, last) = (keymap.min_keycode().raw(), keymap.max_keycode().raw());
        (first..=last).find_map(|code| {
            let key = xkb::Keycode::new(code);
            let levels = keymap.num_levels_for_key(key, 0).min(2);
            let level = (0..levels).find(|&level| {
                (keymap.key_get_syms_by_level(key, 0, level).iter()).any(|sym| sym.raw() == keysym)
            })?;
            Some((code.checked_sub(8)?, level == 1))
        })
    })
}

fn key_events(key: &str, state: u16, kinds: &[bool]) -> Option<()> {
    let (code, shift) = keycode(drive::keysym(key)?)?;
    REPEATED.set(false);
    let state = state | FLAGS.get();
    KEY_FLAGS.set(state & (CONTROL | ALT | SHIFT));
    WALK.set(state & CONTROL != 0 && (key == "tab" || WALK.get()));
    hold(state | if shift { SHIFT } else { 0 })?;
    with_session(|session, time| {
        for &press in kinds {
            session.keyboard.key(time, code, u32::from(press));
        }
    })?;
    hold(held())
}

fn repeat(key: &str) -> Option<()> {
    drive::keysym(key)?;
    let (delay, rate) = repeat_info();
    let interval = 1000 / rate.max(1);
    let wait = if REPEATED.replace(true) { 0 } else { delay } + interval + interval / 2;
    drive::go_on(Box::new(move |done| drive::after(wait, done)));
    Some(())
}

fn repeat_info() -> (u32, u32) {
    let number = |value: &Value| value.as_u64().and_then(|n| u32::try_from(n).ok());
    sway(GET_INPUTS, "")
        .and_then(|inputs| {
            inputs.as_array()?.iter().find_map(|input| {
                Some((
                    number(&input["repeat_delay"])?,
                    number(&input["repeat_rate"])?,
                ))
            })
        })
        .unwrap_or((600, 25))
}

pub(crate) fn ime_surface() -> Option<*mut c_void> {
    let id = focused_browser()?;
    let ui = gpui_linux::shown_keyboard_overlay().is_some()
        || unsafe { bc::bc_window_keyboard_is_ui(id) };
    ui.then_some(())?;
    WINDOWS.with_borrow(|windows| windows.iter().find(|w| w.id == id).map(|w| w.ui_view))
}

fn key(key: &str, state: u16) -> Option<()> {
    if drive::ime_key(key, state | FLAGS.get())? {
        return Some(());
    }
    key_events(key, state, &[true, false])
}

pub(crate) fn input_method() -> Option<()> {
    let made = SESSION.with_borrow_mut(|session| {
        let session = session.as_mut()?;
        if session.input_method.is_none() {
            let Some(manager) = &session.input_methods else {
                return Some(Err("sway offers no zwp_input_method_manager_v2"));
            };
            IM_UNAVAILABLE.set(false);
            IM_FRESH.set(true);
            let handle = session.queue.handle();
            session.input_method = Some(manager.get_input_method(&session.seat, &handle, ()));
        }
        session.queue.roundtrip(&mut State).ok()?;
        if IM_UNAVAILABLE.get() {
            session.input_method.take()?.destroy();
            return Some(Err("the seat has another input method"));
        }
        Some(Ok(()))
    });
    match made? {
        Ok(()) => Some(()),
        Err(why) => {
            log!("browser: drive refuses to be sway's input method: {why}");
            None
        }
    }
}

fn input_method_commit(pending: impl FnOnce(&ZwpInputMethodV2)) -> bool {
    if input_method().is_none() {
        return false;
    }
    if !IM_ACTIVE.get() {
        if !(IM_FRESH.get() && drive::again()) {
            log!("browser: drive's input method isn't active: no text input has the keys");
        }
        return false;
    }
    with_session(|session, _| {
        let input_method = session.input_method.as_ref()?;
        pending(input_method);
        input_method.commit(IM_DONES.get());
        Some(())
    })
    .flatten()
    .is_some()
}

pub(crate) fn compose(text: &str, selected: Option<std::ops::Range<usize>>) -> bool {
    let at = |utf16: usize| {
        let mut units = 0;
        let byte = text.char_indices().find_map(|(byte, c)| {
            let here = units >= utf16;
            units += c.len_utf16();
            here.then_some(byte)
        });
        byte.unwrap_or(text.len()) as i32
    };
    input_method_commit(|input_method| {
        if !text.is_empty() {
            let selected = selected.unwrap_or(text.len()..text.len());
            input_method.set_preedit_string(text.into(), at(selected.start), at(selected.end));
        }
    })
}

pub(crate) fn commit(text: &str) -> bool {
    input_method_commit(|input_method| input_method.commit_string(text.into()))
}

fn insert(text: &str) -> Option<()> {
    commit(text).then_some(())
}

fn wheel(x: f64, y: f64, axis: wl_pointer::Axis, notches: i32, state: u16) -> Option<()> {
    if POINTER.get() != Some((x, y)) {
        motion(x, y)?;
    }
    with_modifiers(state, || {
        with_session(|session, time| {
            for _ in 0..notches.unsigned_abs() {
                session.pointer.axis_source(wl_pointer::AxisSource::Wheel);
                let notch = notches.signum();
                session
                    .pointer
                    .axis_discrete(time, axis, 15. * f64::from(notch), notch);
                session.pointer.frame();
            }
        })
    })
}

fn swipe(x: f64, y: f64, by: (f64, f64), count: u32, rest: u32) -> Option<()> {
    motion(x, y)?;
    fingers(by)?;
    drive::go_on(Box::new(move |done| swiping(by, count - 1, rest, done)));
    Some(())
}

fn swiping(by: (f64, f64), left: u32, rest: u32, done: Box<dyn FnOnce()>) {
    if left > 0 {
        drive::after(
            8,
            Box::new(move || {
                _ = fingers(by);
                swiping(by, left - 1, rest, done);
            }),
        );
        return;
    }
    drive::after(
        rest,
        Box::new(move || {
            _ = with_session(|session, time| {
                for axis in [
                    wl_pointer::Axis::HorizontalScroll,
                    wl_pointer::Axis::VerticalScroll,
                ] {
                    session.pointer.axis_stop(time, axis);
                    session.pointer.axis_source(wl_pointer::AxisSource::Finger);
                }
                session.pointer.frame();
            });
            done();
        }),
    );
}

fn fingers((dx, dy): (f64, f64)) -> Option<()> {
    with_session(|session, time| {
        let axes = [
            (wl_pointer::Axis::HorizontalScroll, dx),
            (wl_pointer::Axis::VerticalScroll, dy),
        ];
        for (axis, points) in axes.into_iter().filter(|&(_, points)| points != 0.) {
            session.pointer.axis(time, axis, -points / 3.);
            session.pointer.axis_source(wl_pointer::AxisSource::Finger);
        }
        session.pointer.frame();
    })
}

fn popups(id: bc::bc_id) -> Vec<bc::bc_rect> {
    let count = unsafe { bc::bc_window_popups(id, std::ptr::null_mut(), 0) };
    let mut frames = vec![
        bc::bc_rect {
            x: 0.,
            y: 0.,
            width: 0.,
            height: 0.,
        };
        count
    ];
    let count = unsafe { bc::bc_window_popups(id, frames.as_mut_ptr(), frames.len()) };
    frames.truncate(count);
    frames
}

fn scales() -> Option<()> {
    let (id, _) = driven()?;
    let ui_view =
        WINDOWS.with_borrow(|windows| windows.iter().find(|w| w.id == id).map(|w| w.ui_view))?;
    let window = gpui_linux::embedder_scale(ui_view)?;
    let drawn: Vec<String> = (drive::overlay_views().into_iter())
        .filter_map(gpui_linux::overlay_first_frame_scale)
        .map(|scale| scale.to_string())
        .collect();
    let drawn = match drawn.is_empty() {
        true => "none".to_string(),
        false => drawn.join(" "),
    };
    log!("browser: scales window {window}, overlays {drawn}");
    Some(())
}

fn layout() -> Option<()> {
    let (id, node) = driven()?;
    let (mut width, mut height) = (0., 0.);
    unsafe { bc::bc_window_wayland_surface(id, &mut width, &mut height) };
    let pages = drive::pages(id, width, height).unwrap_or_default();
    let ring = drive::ring(id, height).unwrap_or_default();
    let size = format!("{width:.0}x{height:.0}");
    log!("browser: layout content {size}, GPUIView 0,0 {size}{pages}{ring}");
    log!(
        "browser: layout buttons {}",
        drive::buttons(id).unwrap_or_default()
    );
    if let Some(dialog) = drive::dialog(id) {
        log!("browser: layout child {dialog}");
    }
    for bc::bc_rect {
        x,
        y,
        width,
        height,
    } in popups(id)
    {
        log!("browser: layout child {x:.0},{y:.0} {width:.0}x{height:.0}");
    }
    for (each, bounds) in drive::overlay_views().into_iter().filter_map(overlay_frame) {
        if each == id {
            let [x, y, width, height] = [
                bounds.origin.x,
                bounds.origin.y,
                bounds.size.width,
                bounds.size.height,
            ]
            .map(f32::from);
            log!("browser: layout child {x:.0},{y:.0} {width:.0}x{height:.0}");
        }
    }
    log!(
        "browser: layout keyboard {}",
        drive::keyboard_page(id, height)
    );
    log!("browser: layout full screen {}", node.full_screen as u8);
    Some(())
}

pub(crate) fn run(action: &str, line: &str) -> Option<Option<()>> {
    let mut words = line.split_whitespace();
    words.next();
    let rest = line.get(action.len() + 1..).unwrap_or("");
    Some(match action {
        "window" => (|| {
            let number: usize = words.next()?.parse().ok()?;
            let index = number.checked_sub(1)?;
            let Some((_, node)) = browser(index) else {
                let unpaired = MADE
                    .with_borrow(|made| made.get(index).copied())
                    .is_none_or(|id| {
                        WINDOWS.with_borrow(|windows| windows.iter().any(|w| w.id == id))
                            && PAIRED
                                .with_borrow(|paired| paired.iter().all(|&(each, _)| each != id))
                    });
                if unpaired {
                    drive::again();
                }
                return None;
            };
            let behind = match words.next() {
                None => false,
                Some("behind") => true,
                Some(_) => return None,
            };
            DRIVEN.set(index);
            log!(
                "browser: drive window {number}{}",
                if behind { " behind" } else { "" }
            );
            if behind {
                return Some(());
            }
            sway_command(&format!("[con_id={}] focus", node.id))
        })(),
        "click" | "rightclick" | "middleclick" | "doubleclick" => (|| {
            let (x, y) = drive::point(&mut words)?;
            let (x, y) = in_driven(x, y)?;
            let which = match action {
                "rightclick" => BTN_RIGHT,
                "middleclick" => BTN_MIDDLE,
                _ => BTN_LEFT,
            };
            click(
                x,
                y,
                which,
                drive::click_modifiers(words) | walk_control(action),
                false,
            )?;
            if action == "doubleclick" {
                click(x, y, BTN_LEFT, 0, true)?;
            }
            Some(())
        })(),
        "sideclick" => (|| {
            let (x, y) = drive::point(&mut words)?;
            let (x, y) = in_driven(x, y)?;
            let which = match words.next()? {
                "back" => BTN_SIDE,
                "forward" => BTN_EXTRA,
                _ => return None,
            };
            click(x, y, which, 0, false)
        })(),
        "clickkey" | "rightclickkey" | "doubleclickkey" => (|| {
            let (x, y) = drive::point(&mut words)?;
            let (left, top) = key_origin()?;
            let which = if action == "rightclickkey" {
                BTN_RIGHT
            } else {
                BTN_LEFT
            };
            let (x, y) = (left + x, top + y);
            click(x, y, which, walk_control(action), false)?;
            if action == "doubleclickkey" {
                click(x, y, BTN_LEFT, 0, true)?;
            }
            Some(())
        })(),
        "drag" => (|| {
            let (x, y) = in_driven_point(&mut words)?;
            let (x2, y2) = in_driven_point(&mut words)?;
            first_press(x, y, BTN_LEFT, false);
            motion(x, y)?;
            with_modifiers(0, || {
                button(BTN_LEFT, true)?;
                motion(x2, y2)?;
                button(BTN_LEFT, false)
            })
        })(),
        "press" | "dragto" | "release" | "rightpress" | "rightdragto" | "rightrelease" => (|| {
            let (x, y) = in_driven_point(&mut words)?;
            let (which, step) = match action.strip_prefix("right") {
                Some(step) => (BTN_RIGHT, step),
                None => (BTN_LEFT, action),
            };
            let keys = drive::click_modifiers(words);
            if step == "press" {
                first_press(x, y, which, false);
            }
            with_modifiers(keys, || {
                motion(x, y)?;
                match step {
                    "press" => button(which, true),
                    "release" => button(which, false),
                    _ => Some(()),
                }
            })
        })(
        ),
        "move" => (|| {
            let (x, y) = in_driven_point(&mut words)?;
            motion(x, y)
        })(),
        "warp" => (|| {
            let mut words = words.peekable();
            words.peek()?;
            let (x, y) = in_driven_point(&mut words)?;
            motion(x, y)
        })()
        .or(Some(())),
        "scroll" => (|| {
            let (x, y) = drive::point(&mut words)?;
            let dy: f64 = words.next()?.parse().ok()?;
            let count: i32 = words.next()?.parse().ok()?;
            let over_page = drive::over_page(driven()?.0, x, y);
            let (x, y) = in_driven(x, y)?;
            if !over_page {
                return swipe(x, y, (0., -dy), count.max(1).unsigned_abs(), 0);
            }
            let notches = count.max(1) * if dy > 0. { 1 } else { -1 };
            wheel(x, y, wl_pointer::Axis::VerticalScroll, notches, 0)
        })(),
        "scrollkey" => (|| {
            let (x, y) = drive::point(&mut words)?;
            let dy: f64 = words.next()?.parse().ok()?;
            let count: i32 = words.next()?.parse().ok()?;
            let (by, count) = ((0., -dy), count.max(1).unsigned_abs());
            let (left, top) = key_origin()?;
            swipe(left + x, top + y, by, count, 0)
        })(),
        "swipe" => (|| {
            let (x, y) = in_driven_point(&mut words)?;
            let dx: f64 = words.next()?.parse().ok()?;
            let dy: f64 = words.next()?.parse().ok()?;
            let count: u32 = words.next()?.parse().ok().filter(|&count| count > 0)?;
            let rest: u32 = words.next().map_or(Some(0), |rest| rest.parse().ok())?;
            swipe(x, y, (dx, dy), count, rest)
        })(),
        "wheel" => (|| {
            let (x, y) = in_driven_point(&mut words)?;
            let dx: f64 = words.next()?.parse().ok()?;
            let notches = (dx.abs().round() as i32).max(1);
            let notches = if dx > 0. { -notches } else { notches };
            wheel(x, y, wl_pointer::Axis::HorizontalScroll, notches, 0)
        })(),
        "key" => (|| {
            let name = words.next()?;
            let words: Vec<_> = words.collect();
            let mut state = drive::modifiers(words.iter().copied());
            if name == "tab" && words.contains(&"ctrl") && !words.contains(&"cmd") {
                let option = if words.contains(&"alt") { ALT } else { 0 };
                state = state & !ALT | CONTROL | option;
            }
            if words.contains(&"again") {
                let name = name.to_owned();
                drive::press_again(Box::new(move || key(&name, state)));
            }
            key(name, state)
        })(),
        "flags" => (|| {
            let to = drive::modifiers(words);
            FLAGS.set(FLAGS.get() | KEY_FLAGS.take());
            WALK.set(false);
            for (mask, code) in MODIFIER_KEYS {
                let held = FLAGS.get();
                let press = match (held & mask != 0, to & mask != 0) {
                    (false, true) => true,
                    (true, false) => false,
                    _ => continue,
                };
                with_session(|session, time| session.keyboard.key(time, code, u32::from(press)))?;
                FLAGS.set(held ^ mask);
                hold(FLAGS.get())?;
            }
            Some(())
        })(),
        "keydown" => (|| {
            let key = words.next()?;
            match words.next() {
                Some("repeat") => repeat(key),
                _ => key_events(key, 0, &[true]),
            }
        })(),
        "keyup" => (|| key_events(words.next()?, 0, &[false]))(),
        "type" => rest.chars().try_for_each(|c| key(&c.to_string(), 0)),
        "insert" => insert(rest),
        "resize" | "place" => (|| {
            let numbers: Vec<f64> = words.map(|w| w.parse().ok()).collect::<Option<_>>()?;
            match numbers[..] {
                [width, height] if action == "resize" => frame(None, width, height),
                [x, y, width, height] if action == "place" => frame(Some((x, y)), width, height),
                _ => None,
            }
        })(),
        "stack" => stack(),
        "order" => {
            let mut order = String::new();
            for (id, node) in stacked() {
                let name = name_of(id);
                order += &format!(" {name}");
                let [x, y, width, height] = [node.x, node.y, node.width, node.height];
                log!("browser: frame {name} {x:.0} {y:.0} {width:.0} {height:.0}");
            }
            let key = focused_browser().map_or("none".to_string(), name_of);
            log!("browser: order{order}, key {key}");
            Some(())
        }
        "front" => {
            let driven = driven_id();
            let describe = |id: Option<bc::bc_id>| match id {
                Some(id) if Some(id) == driven => "driven".to_string(),
                Some(id) => name_of(id),
                None => "none".to_string(),
            };
            let first = describe(stacked().first().map(|&(id, _)| id));
            let key = match focused_browser() {
                Some(id) => describe(Some(id)),
                None => focused_own_window().unwrap_or_else(|| "none".to_string()),
            };
            log!("browser: front {first}, main {key}, key {key}, ax focused {key}, ax main {key}");
            Some(())
        }
        "pageswipe" => (|| {
            let (x, y) = drive::point(&mut words)?;
            let back = match words.next()? {
                "back" => true,
                "forward" => false,
                _ => return None,
            };
            let id = driven_id()?;
            let surface = WINDOWS
                .with_borrow(|windows| windows.iter().find(|w| w.id == id).map(|w| w.ui_view))?;
            crate::swiped(surface, x, y, back);
            Some(())
        })(),
        "dragover" | "dragdrop" => (|| {
            let (x, y) = drive::point(&mut words)?;
            let carried = words.next().map(|kind| {
                let value = line.splitn(5, ' ').nth(4).unwrap_or("");
                (kind, value)
            });
            crate::drive_drags::over(x, y, carried, action == "dragdrop")
        })(),
        "dragleave" => {
            crate::drive_drags::leave();
            Some(())
        }
        "dragkey" => (|| {
            let (x, y) = drive::point(&mut words)?;
            let (x2, y2) = drive::point(&mut words)?;
            let (left, top) = key_origin()?;
            let (x, y, x2, y2) = (left + x, top + y, left + x2, top + y2);
            first_press(x, y, BTN_LEFT, false);
            motion(x, y)?;
            with_modifiers(0, || {
                button(BTN_LEFT, true)?;
                motion((x + x2) / 2., (y + y2) / 2.)?;
                motion(x2, y2)?;
                button(BTN_LEFT, false)
            })
        })(),
        "layout" => layout(),
        "scales" => scales(),
        "pip" => mini_player_command(words),
        "hold" => (|| {
            let step = words.next()?;
            let (x, y) = drive::point(&mut words)?;
            let (_, node) = driven()?;
            hold_window(&node, "held", step, x, y)
        })(),
        "display" => match words.next() {
            Some("add") => {
                (|| display_add(words.next()?.parse().ok()?, words.next()?.parse().ok()?))()
            }
            Some("remove") => display_remove(),
            _ => None,
        },
        _ => return None,
    })
}

fn in_driven_point<'a>(words: &mut impl Iterator<Item = &'a str>) -> Option<(f64, f64)> {
    let (x, y) = drive::point(words)?;
    in_driven(x, y)
}

fn mini_player() -> Option<Node> {
    let nodes = ours();
    let open = browsers(&nodes);
    let found = (nodes.iter())
        .find(|node| !open.iter().any(|(_, each)| each.id == node.id))
        .cloned();
    if found.is_none() {
        describe(&nodes);
    }
    found
}

fn mini_player_command<'a>(mut words: impl Iterator<Item = &'a str>) -> Option<()> {
    let Some(pip) = mini_player() else {
        log!("browser: pip none");
        return Some(());
    };
    let Some(action) = words.next() else {
        log!(
            "browser: pip at {:.0} {:.0} {:.0} {:.0}",
            pip.x,
            pip.y,
            pip.width,
            pip.height
        );
        watch_mini_player(pip.id);
        return Some(());
    };
    let (x, y) = drive::point(&mut words)?;
    if action != "dragto" && action != "release" && !in_front(&pip, pip.x + x, pip.y + y)? {
        log!("browser: pip {action}: another window is over the Mini Player there");
        return Some(());
    }
    match action {
        "doubleclick" => {
            click(pip.x + x, pip.y + y, BTN_LEFT, 0, false)?;
            click(pip.x + x, pip.y + y, BTN_LEFT, 0, true)
        }
        "wheel" => {
            let notches: i32 = words.next()?.parse().ok()?;
            let state = drive::click_modifiers(words);
            let axis = wl_pointer::Axis::VerticalScroll;
            wheel(pip.x + x, pip.y + y, axis, notches, state)
        }
        "press" | "dragto" | "release" => hold_window(&pip, "pip", action, x, y),
        _ => None,
    }
}

fn hold_window(node: &Node, what: &str, action: &str, x: f64, y: f64) -> Option<()> {
    match action {
        "press" => {
            let (at_x, at_y) = (node.x + x, node.y + y);
            first_press(at_x, at_y, BTN_LEFT, false);
            motion(at_x, at_y)?;
            PIP_HELD.set(Some((x, y, [node.x, node.y, node.width, node.height])));
            with_modifiers(0, || button(BTN_LEFT, true))
        }
        "dragto" | "release" => {
            let (held_x, held_y, start) = PIP_HELD.get()?;
            let [left, top, ..] = start;
            let to = (left + x, top + y);
            motion(to.0, to.1)?;
            let frame_of = |node: Node| [node.x, node.y, node.width, node.height];
            let now = || ours().into_iter().find(|each| each.id == node.id);
            let taken = || now().is_none_or(|now| frame_of(now) != start);
            if to != (left + held_x, top + held_y) && !taken() {
                for _ in 0..20 {
                    std::thread::sleep(Duration::from_millis(50));
                    motion(to.0 + 1., to.1)?;
                    let moved = taken();
                    motion(to.0, to.1)?;
                    if moved || taken() {
                        break;
                    }
                }
            }
            if action == "dragto" {
                return Some(());
            }
            PIP_HELD.set(None);
            with_modifiers(0, || button(BTN_LEFT, false))?;
            let [x, y, width, height] = frame_of(now()?);
            log!("browser: {what} at {x:.0} {y:.0} {width:.0} {height:.0}");
            Some(())
        }
        _ => None,
    }
}

fn in_front(pip: &Node, x: f64, y: f64) -> Option<bool> {
    if front_at(x, y) != Some(pip.id) {
        sway_command(&format!("[con_id={}] focus", pip.id))?;
    }
    Some(front_at(x, y) == Some(pip.id))
}

fn front_at(x: f64, y: f64) -> Option<i64> {
    let mut front: Vec<(Node, Option<u64>)> = every_window().into_iter().rev().collect();
    front.sort_by_key(|(node, _)| !node.full_screen);
    front
        .into_iter()
        .find(|(node, _)| {
            (node.x..node.x + node.width).contains(&x)
                && (node.y..node.y + node.height).contains(&y)
        })
        .map(|(node, _)| node.id)
}

fn watch_mini_player(con: i64) {
    static WATCHED: std::sync::Mutex<Option<i64>> = std::sync::Mutex::new(None);
    {
        let mut watched = WATCHED.lock().unwrap_or_else(|e| e.into_inner());
        if *watched == Some(con) {
            return;
        }
        *watched = Some(con);
    }
    std::thread::spawn(move || {
        let frame_of = || {
            (ours().into_iter())
                .find(|node| node.id == con)
                .map(|node| [node.x, node.y, node.width, node.height])
        };
        let mut last = frame_of();
        loop {
            std::thread::sleep(Duration::from_millis(50));
            if *WATCHED.lock().unwrap_or_else(|e| e.into_inner()) != Some(con) {
                return;
            }
            let now = frame_of();
            match now {
                None => {
                    log!("browser: pip gone");
                    *WATCHED.lock().unwrap_or_else(|e| e.into_inner()) = None;
                    return;
                }
                Some([x, y, width, height]) if now != last => {
                    log!("browser: pip at {x:.0} {y:.0} {width:.0} {height:.0}");
                }
                Some(_) => {}
            }
            last = now;
        }
    });
}
