#include "browser_core/platform/linux/wayland.h"

#include <unistd.h>
#include <wayland-client-core.h>
#include <wayland-client-protocol.h>
#include <xdg-activation-v1-client-protocol.h>

#include <algorithm>
#include <cmath>
#include <cstring>
#include <memory>
#include <string>

#include "base/auto_reset.h"
#include "base/containers/flat_map.h"
#include "base/functional/bind.h"
#include "base/memory/raw_ptr.h"
#include "base/task/single_thread_task_runner.h"
#include "browser_core/hooks.h"
#include "chrome/browser/shell_integration_linux.h"
#include "ui/aura/window.h"
#include "ui/aura/window_tree_host.h"
#include "ui/aura/window_tree_host_platform.h"
#include "ui/base/hit_test.h"
#include "ui/gfx/geometry/insets.h"
#include "ui/gfx/geometry/point.h"
#include "ui/gfx/geometry/rect_conversions.h"
#include "ui/gfx/geometry/size_conversions.h"
#include "ui/gfx/native_ui_types.h"
#include "ui/ozone/platform/wayland/host/proxy/wayland_proxy.h"
#include "ui/ozone/platform/wayland/host/wayland_window.h"
#include "ui/views/widget/widget_delegate.h"
#include "ui/views/window/frame_view.h"
#include "ui/views/window/native_frame_view.h"

namespace browser_core::platform {

namespace {

constexpr int kResizeEdge = 3;
constexpr int kResizeCorner = 16;

int ResizeEdgeOf(views::Widget* widget) {
  return widget->IsMaximized() || widget->IsFullscreen() ? 0 : kResizeEdge;
}

void (*g_app_dispatched)() = nullptr;

void DispatchApp() {
  static bool dispatching = false;
  if (dispatching) {
    return;
  }
  base::AutoReset<bool> reset(&dispatching, true);
  g_app_dispatched();
}

class ConfigureWatcher : public wl::WaylandProxy::Delegate {
 public:
  static ConfigureWatcher& Get(wl::WaylandProxy* proxy) {
    static ConfigureWatcher* const watcher = [proxy] {
      auto* made = new ConfigureWatcher(proxy);
      proxy->SetDelegate(made);
      return made;
    }();
    return *watcher;
  }

  void Wait(gfx::AcceleratedWidget window, base::OnceClosure done) {
    waiting_[window] = std::move(done);
  }

  void OnWindowAdded(gfx::AcceleratedWidget) override {}
  void OnWindowRemoved(gfx::AcceleratedWidget window) override { waiting_.erase(window); }
  void OnWindowConfigured(gfx::AcceleratedWidget window, bool configured) override {
    if (!configured || !waiting_.contains(window)) {
      return;
    }
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce(&ConfigureWatcher::Answered, base::Unretained(this), window));
  }
  void OnWindowRoleAssigned(gfx::AcceleratedWidget) override {}

 private:
  explicit ConfigureWatcher(wl::WaylandProxy* proxy) : proxy_(proxy) {}

  void Answered(gfx::AcceleratedWidget window) {
    auto waiting = waiting_.find(window);
    if (waiting == waiting_.end() || !proxy_->IsWindowStateConfigured(window)) {
      return;
    }
    base::OnceClosure done = std::move(waiting->second);
    waiting_.erase(waiting);
    std::move(done).Run();
  }

  const raw_ptr<wl::WaylandProxy> proxy_;
  base::flat_map<gfx::AcceleratedWidget, base::OnceClosure> waiting_;
};

gfx::Size ContentSizeOf(views::Widget* widget) {
  return gfx::ScaleToFlooredSize(
      widget->GetNativeWindow()->GetHost()->GetBoundsInPixels().size(),
      1 / widget->GetNativeWindow()->GetHost()->device_scale_factor());
}

wl_compositor* Compositor(wl_display* display) {
  static wl_compositor* const compositor = [display] {
    static const wl_registry_listener listener = {
        .global =
            [](void* data, wl_registry* registry, uint32_t name, const char* interface,
               uint32_t version) {
              auto* found = static_cast<wl_compositor**>(data);
              if (!*found && std::strcmp(interface, wl_compositor_interface.name) == 0) {
                *found = static_cast<wl_compositor*>(wl_registry_bind(
                    registry, name, &wl_compositor_interface, std::min<uint32_t>(version, 4)));
              }
            },
        .global_remove = [](void*, wl_registry*, uint32_t) {},
    };
    wl_event_queue* queue = wl_display_create_queue(display);
    auto* wrapped = static_cast<wl_display*>(wl_proxy_create_wrapper(display));
    wl_proxy_set_queue(reinterpret_cast<wl_proxy*>(wrapped), queue);
    wl_registry* registry = wl_display_get_registry(wrapped);
    wl_proxy_wrapper_destroy(wrapped);
    wl_compositor* found = nullptr;
    wl_registry_add_listener(registry, &listener, &found);
    wl_display_roundtrip_queue(display, queue);
    wl_registry_destroy(registry);
    if (found) {
      wl_proxy_set_queue(reinterpret_cast<wl_proxy*>(found), nullptr);
    }
    wl_event_queue_destroy(queue);
    return found;
  }();
  return compositor;
}

struct ActivationGlobals {
  wl_seat* seat = nullptr;
  xdg_activation_v1* activation = nullptr;
};

struct KeyboardFocus {
  wl_surface* surface = nullptr;
  uint32_t serial = 0;
};

const wl_keyboard_listener kFocusListener = {
    .keymap = [](void*, wl_keyboard*, uint32_t, int32_t fd, uint32_t) { close(fd); },
    .enter =
        [](void* data, wl_keyboard*, uint32_t serial, wl_surface* surface, wl_array*) {
          *static_cast<KeyboardFocus*>(data) = {surface, serial};
        },
    .leave =
        [](void* data, wl_keyboard*, uint32_t, wl_surface*) {
          *static_cast<KeyboardFocus*>(data) = {};
        },
    .key = [](void*, wl_keyboard*, uint32_t, uint32_t, uint32_t, uint32_t) {},
    .modifiers = [](void*, wl_keyboard*, uint32_t, uint32_t, uint32_t, uint32_t, uint32_t) {},
    .repeat_info = [](void*, wl_keyboard*, int32_t, int32_t) {},
};

}

bool IsTiled(views::Widget* widget) {
  if (!OnWayland()) {
    return false;
  }
  auto* host = static_cast<aura::WindowTreeHostPlatform*>(widget->GetNativeWindow()->GetHost());
  if (!host || !host->platform_window()) {
    return false;
  }
  const ui::WindowTiledEdges edges =
      static_cast<ui::WaylandWindow*>(host->platform_window())->applied_state().tiled_edges;
  return edges.left || edges.right || edges.top || edges.bottom;
}

bool OnWayland() {
  return wl::WaylandProxy::GetInstance() != nullptr;
}

void* JoinWaylandDisplay(void (*dispatched)()) {
  wl::WaylandProxy* proxy = wl::WaylandProxy::GetInstance();
  if (!proxy) {
    return nullptr;
  }
  g_app_dispatched = dispatched;
  g_browser_core_wayland_dispatched = dispatched ? &DispatchApp : nullptr;
  return wl_proxy_get_display(reinterpret_cast<wl_proxy*>(proxy->GetRegistry()));
}

void AfterStateConfigured(views::Widget* widget, base::OnceClosure done) {
  wl::WaylandProxy* proxy = wl::WaylandProxy::GetInstance();
  const gfx::AcceleratedWidget window =
      widget->GetNativeWindow()->GetHost()->GetAcceleratedWidget();
  if (!proxy) {
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(FROM_HERE, std::move(done));
    return;
  }
  ConfigureWatcher::Get(proxy).Wait(window, std::move(done));
}

void* WaylandSurfaceOf(views::Widget* widget, gfx::Size* size) {
  wl::WaylandProxy* proxy = wl::WaylandProxy::GetInstance();
  if (!proxy) {
    return nullptr;
  }
  *size = ContentSizeOf(widget);
  return proxy->GetWlSurfaceForAcceleratedWidget(
      widget->GetNativeWindow()->GetHost()->GetAcceleratedWidget());
}

void ComposeThroughWindow(void* surface, views::Widget* widget) {
  wl::WaylandProxy* proxy = wl::WaylandProxy::GetInstance();
  if (!proxy) {
    return;
  }
  proxy->SetEmbedderTextInputSurface(
      static_cast<wl_surface*>(surface),
      widget ? widget->GetNativeWindow()->GetHost()->GetAcceleratedWidget()
             : gfx::kNullAcceleratedWidget);
}

bool TakeKeyboardBack(views::Widget* widget) {
  gfx::Size size;
  auto* surface = static_cast<wl_surface*>(WaylandSurfaceOf(widget, &size));
  if (!surface) {
    return false;
  }
  wl_display* display = wl_proxy_get_display(reinterpret_cast<wl_proxy*>(surface));
  static const wl_registry_listener listener = {
      .global =
          [](void* data, wl_registry* registry, uint32_t name, const char* interface,
             uint32_t version) {
            auto* found = static_cast<ActivationGlobals*>(data);
            if (!found->seat && std::strcmp(interface, wl_seat_interface.name) == 0) {
              found->seat = static_cast<wl_seat*>(
                  wl_registry_bind(registry, name, &wl_seat_interface,
                                   std::min<uint32_t>(version, WL_SEAT_RELEASE_SINCE_VERSION)));
            } else if (!found->activation &&
                       std::strcmp(interface, xdg_activation_v1_interface.name) == 0) {
              found->activation = static_cast<xdg_activation_v1*>(
                  wl_registry_bind(registry, name, &xdg_activation_v1_interface, 1));
            }
          },
      .global_remove = [](void*, wl_registry*, uint32_t) {},
  };
  static const xdg_activation_token_v1_listener token_listener = {
      .done =
          [](void* data, xdg_activation_token_v1*, const char* token) {
            *static_cast<std::string*>(data) = token;
          },
  };
  wl_event_queue* queue = wl_display_create_queue(display);
  auto* wrapped = static_cast<wl_display*>(wl_proxy_create_wrapper(display));
  wl_proxy_set_queue(reinterpret_cast<wl_proxy*>(wrapped), queue);
  wl_registry* registry = wl_display_get_registry(wrapped);
  wl_proxy_wrapper_destroy(wrapped);
  ActivationGlobals globals;
  wl_registry_add_listener(registry, &listener, &globals);
  wl_display_roundtrip_queue(display, queue);
  bool asked = false;
  if (globals.seat && globals.activation) {
    KeyboardFocus focus;
    wl_keyboard* keyboard = wl_seat_get_keyboard(globals.seat);
    wl_keyboard_add_listener(keyboard, &kFocusListener, &focus);
    wl_display_roundtrip_queue(display, queue);
    if (focus.surface) {
      std::string token;
      xdg_activation_token_v1* request = xdg_activation_v1_get_activation_token(globals.activation);
      xdg_activation_token_v1_add_listener(request, &token_listener, &token);
      xdg_activation_token_v1_set_serial(request, focus.serial, globals.seat);
      xdg_activation_token_v1_set_surface(request, focus.surface);
      xdg_activation_token_v1_commit(request);
      wl_display_roundtrip_queue(display, queue);
      xdg_activation_token_v1_destroy(request);
      if (!token.empty()) {
        xdg_activation_v1_activate(globals.activation, token.c_str(), surface);
        asked = true;
      }
    }
    if (wl_keyboard_get_version(keyboard) >= WL_KEYBOARD_RELEASE_SINCE_VERSION) {
      wl_keyboard_release(keyboard);
    } else {
      wl_keyboard_destroy(keyboard);
    }
  }
  if (globals.seat) {
    if (wl_seat_get_version(globals.seat) >= WL_SEAT_RELEASE_SINCE_VERSION) {
      wl_seat_release(globals.seat);
    } else {
      wl_seat_destroy(globals.seat);
    }
  }
  if (globals.activation) {
    xdg_activation_v1_destroy(globals.activation);
  }
  wl_registry_destroy(registry);
  wl_display_flush(display);
  wl_event_queue_destroy(queue);
  return asked;
}

void SetInputRegionNow(views::Widget* widget, const std::vector<gfx::Rect>& region, float scale) {
  gfx::Size size;
  auto* surface = static_cast<wl_surface*>(WaylandSurfaceOf(widget, &size));
  if (!surface) {
    return;
  }
  wl_display* display = wl_proxy_get_display(reinterpret_cast<wl_proxy*>(surface));
  wl_compositor* compositor = Compositor(display);
  if (!compositor) {
    return;
  }
  wl_region* input = nullptr;
  if (!region.empty()) {
    input = wl_compositor_create_region(compositor);
    for (const gfx::Rect& rect : region) {
      const gfx::Rect dips = gfx::ScaleToEnclosingRect(rect, 1 / scale);
      wl_region_add(input, dips.x(), dips.y(), dips.width(), dips.height());
    }
  }
  wl_surface_set_input_region(surface, input);
  if (input) {
    wl_region_destroy(input);
  }
  wl_surface_commit(surface);
  wl_display_flush(display);
}

void SetUpWindow(views::Widget::InitParams& params, views::WidgetDelegate& delegate) {
  if (OnWayland()) {
    params.opacity = views::Widget::InitParams::WindowOpacity::kTranslucent;
  }
  params.remove_standard_frame = true;
  params.wm_class_name = shell_integration_linux::GetProgramClassName();
  params.wm_class_class = shell_integration_linux::GetProgramClassClass();
  params.wayland_app_id = params.wm_class_class;
  delegate.SetFrameViewFactory(
      base::BindRepeating([](views::Widget* widget) -> std::unique_ptr<views::FrameView> {
        auto frame = std::make_unique<views::NativeFrameView>(widget);
        frame->set_non_client_hit_test_callback(base::BindRepeating(
            [](views::FrameView* frame, views::Widget* widget, const gfx::Point& point) {
              const int edge = ResizeEdgeOf(widget);
              if (!edge) {
                return static_cast<int>(HTNOWHERE);
              }
              return frame->GetHTComponentForFrame(point, gfx::Insets(edge), kResizeCorner,
                                                   kResizeCorner,
                                                   widget->widget_delegate()->CanResize());
            },
            base::Unretained(frame.get()), base::Unretained(widget)));
        return frame;
      }));
}

std::vector<gfx::Rect> ResizeBandsOf(views::Widget* widget, const gfx::Size& pixels, float scale) {
  const int edge = static_cast<int>(std::lround(ResizeEdgeOf(widget) * scale));
  if (!edge) {
    return {};
  }
  const int w = pixels.width();
  const int h = pixels.height();
  const int corner =
      std::clamp(static_cast<int>(std::lround(kResizeCorner * scale)), edge, std::max(edge, h / 2));
  return {
      gfx::Rect(0, 0, w, edge),
      gfx::Rect(0, h - edge, w, edge),
      gfx::Rect(0, edge, edge, corner - edge),
      gfx::Rect(0, h - corner, edge, corner - edge),
      gfx::Rect(w - edge, edge, edge, corner - edge),
      gfx::Rect(w - edge, h - corner, edge, corner - edge),
  };
}

}
