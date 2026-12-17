use std::ffi::c_void;
use std::rc::Rc;

use gpui::{
    AnyElement, AnyWindowHandle, App, AsyncApp, Bounds, Global, Pixels, Point, Size, Window,
    WindowHandle, point, px,
};
use woven_ui::woven_primitives as wp;
use wp::foundation::overlay::{
    AnchorSource, InWindowHost, OverlayFrame, OverlayHost, OverlayKind, OverlaySpec, OverlaySurface,
};
use wp::foundation::window_ui::WindowUi;

use crate::menu::{self, ContextMenu, GuestView};

pub type Prepare = dyn Fn(*mut c_void, &mut App) -> Bounds<Pixels>;

struct Bridge(Rc<Prepare>);

impl Global for Bridge {}

pub fn bridge(prepare: impl Fn(*mut c_void, &mut App) -> Bounds<Pixels> + 'static, cx: &mut App) {
    cx.set_global(Bridge(Rc::new(prepare)));
}

pub fn install(window: &Window, ui_view: *mut c_void, cx: &mut App) -> bool {
    let Some(prepare) = cx.try_global::<Bridge>().map(|bridge| bridge.0.clone()) else {
        return false;
    };
    let host = Rc::new(AddOverHost::new(ui_view, prepare));
    WindowUi::of(window, cx).update(cx, |ui, _| ui.set_host(host));
    true
}

pub fn reach() -> Pixels {
    px(menu::MAX_WIDTH + crate::elevation::menu_reach().sides)
}

pub fn surface_frame(viewport: Size<Pixels>, area: Bounds<Pixels>) -> Bounds<Pixels> {
    let reach = reach();
    let wide = Bounds::from_corners(
        point(-reach, px(0.)),
        point(viewport.width + reach, viewport.height),
    );
    let kept = wide.intersect(&area);
    match kept.size.width > px(0.) && kept.size.height > px(0.) {
        true => kept,
        false => wide,
    }
}

pub struct AddOverHost {
    ui_view: *mut c_void,
    prepare: Rc<Prepare>,
}

impl AddOverHost {
    pub fn new(ui_view: *mut c_void, prepare: Rc<Prepare>) -> Self {
        Self { ui_view, prepare }
    }

    fn windowed(
        &self,
        spec: &OverlaySpec,
        owner: &mut Window,
        cx: &mut App,
    ) -> Option<AddOverSurface> {
        if spec.kind != OverlayKind::Popup || matches!(spec.anchor, AnchorSource::Viewport) {
            return None;
        }
        let handle = owner.window_handle();
        let inside =
            |cx: &App| menu::window(cx).is_some_and(|menu| AnyWindowHandle::from(menu) == handle);
        if inside(cx) {
            return None;
        }
        let area = (self.prepare)(self.ui_view, cx);
        let menu = menu::window(cx).filter(|_| !inside(cx))?;
        let frame = surface_frame(owner.viewport_size(), area);
        let ui = WindowUi::of(owner, cx);
        let lease = menu
            .update(cx, |menu, window, cx| {
                menu.lease(handle, &ui, frame, window, cx)
            })
            .ok()?;
        Some(AddOverSurface {
            menu,
            lease,
            offset: frame.origin,
            async_cx: cx.to_async(),
            ended: false,
        })
    }
}

impl OverlayHost for AddOverHost {
    fn open(
        &self,
        spec: &OverlaySpec,
        owner: &mut Window,
        cx: &mut App,
    ) -> Box<dyn OverlaySurface> {
        match self.windowed(spec, owner, cx) {
            Some(surface) => Box::new(surface),
            None => InWindowHost.open(spec, owner, cx),
        }
    }
}

pub struct AddOverSurface {
    menu: WindowHandle<ContextMenu>,
    lease: u64,
    offset: Point<Pixels>,
    async_cx: AsyncApp,
    ended: bool,
}

impl AddOverSurface {
    fn end(&mut self, cx: &mut App) {
        if std::mem::replace(&mut self.ended, true) {
            return;
        }
        let lease = self.lease;
        (self.menu)
            .update(cx, |menu, window, cx| menu.end_lease(lease, window, cx))
            .ok();
    }
}

impl OverlaySurface for AddOverSurface {
    fn frame(
        &mut self,
        frame: OverlayFrame<'_>,
        _: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        if self.ended {
            return None;
        }
        let view = GuestView {
            spec: frame.spec.clone(),
            content: frame.content.clone(),
            close: frame.close.clone(),
            progress: frame.progress,
            placed: frame.placed.clone(),
            bounds: frame.bounds.clone(),
        };
        let lease = self.lease;
        (self.menu)
            .update(cx, |menu, _, cx| menu.host_guest(lease, view, cx))
            .ok();
        None
    }

    fn close(mut self: Box<Self>, _: &mut Window, cx: &mut App) {
        self.end(cx);
    }

    fn window(&self) -> Option<AnyWindowHandle> {
        Some(self.menu.into())
    }

    fn handles_window_blur(&self) -> bool {
        cfg!(any(target_os = "macos", target_os = "linux"))
    }

    fn offset(&self) -> Point<Pixels> {
        self.offset
    }
}

impl Drop for AddOverSurface {
    fn drop(&mut self) {
        if std::mem::replace(&mut self.ended, true) {
            return;
        }
        let (menu, lease) = (self.menu, self.lease);
        (self.async_cx)
            .spawn(async move |cx| {
                cx.update(|cx| {
                    menu.update(cx, |menu, window, cx| menu.end_lease(lease, window, cx))
                        .ok()
                });
            })
            .detach();
    }
}

#[cfg(test)]
mod tests;
