#include "browser_core/page_menu.h"

#include <string>
#include <utility>
#include <vector>

#include "base/functional/bind.h"
#include "base/memory/ptr_util.h"
#include "base/no_destructor.h"
#include "base/strings/string_util.h"
#include "base/strings/utf_string_conversions.h"
#include "base/task/single_thread_task_runner.h"
#include "base/time/time.h"
#include "browser_core/agent_space_page.h"
#include "browser_core/host.h"
#include "browser_core/tab.h"
#include "browser_core/tile.h"
#include "browser_core/platform/window_views.h"
#include "browser_core/window.h"
#include "build/build_config.h"
#include "chrome/app/chrome_command_ids.h"
#include "components/renderer_context_menu/render_view_context_menu_base.h"
#include "content/public/browser/context_menu_params.h"
#include "content/public/browser/render_widget_host_view.h"
#include "content/public/browser/web_contents.h"
#include "ui/base/models/menu_model.h"
#include "ui/gfx/geometry/point.h"
#include "ui/gfx/geometry/point_conversions.h"
#include "ui/gfx/geometry/rect.h"
#include "ui/gfx/geometry/size.h"
#include "ui/gfx/geometry/vector2d.h"
#include "ui/gfx/text_utils.h"
#include "ui/menus/simple_menu_model.h"
#include "ui/views/widget/widget.h"

namespace browser_core {

namespace {

std::unique_ptr<PageMenu>& Current() {
  static base::NoDestructor<std::unique_ptr<PageMenu>> current;
  return *current;
}

struct Row {
  int command = 0;
  std::string title;
  int parent = -1;
  bool enabled = false;
  bool checked = false;
};

// How long a menu waits for Windows' spelling suggestions before showing without them.
constexpr base::TimeDelta kSuggestionsWait = base::Milliseconds(250);

#if BUILDFLAG(IS_MAC)
constexpr char kPreviewLinkTitle[] = "Open Link in Peek";
#else
constexpr char kPreviewLinkTitle[] = "Open link in Peek";
#endif

std::string Title(const std::u16string& label) {
  std::u16string title = gfx::RemoveAccelerator(label);
  base::ReplaceSubstringsAfterOffset(&title, 0, u"...", u"…");
  return base::UTF16ToUTF8(title);
}

void AddRows(ui::MenuModel* model,
             int parent,
             const Row* peek,
             std::vector<Row>& rows,
             std::vector<std::pair<raw_ptr<ui::MenuModel>, size_t>>& from,
             std::vector<raw_ptr<ui::MenuModel>>& models) {
  model->MenuWillShow();
  models.push_back(model);
  bool any = false;
  bool line = false;
  for (size_t i = 0; i < model->GetItemCount(); ++i) {
    if (!model->IsVisibleAt(i)) {
      continue;
    }
    const ui::MenuModel::ItemType type = model->GetTypeAt(i);
    if (type == ui::MenuModel::TYPE_SEPARATOR) {
      line = any;
      continue;
    }
    if (line) {
      rows.push_back({.parent = parent});
      from.emplace_back(nullptr, 0);
      line = false;
    }
    any = true;
    const bool check = type == ui::MenuModel::TYPE_CHECK || type == ui::MenuModel::TYPE_RADIO;
    rows.push_back({
        .command = model->GetCommandIdAt(i),
        .title = Title(model->GetLabelAt(i)),
        .parent = parent,
        .enabled = type != ui::MenuModel::TYPE_TITLE && model->IsEnabledAt(i),
        .checked = check && model->IsItemCheckedAt(i),
    });
    from.emplace_back(model, i);
    if (peek && rows.back().command == IDC_CONTENT_CONTEXT_OPENLINKNEWTAB) {
      rows.push_back(*peek);
      from.emplace_back(nullptr, 0);
    }
    ui::MenuModel* submenu = type == ui::MenuModel::TYPE_SUBMENU ||
                                     type == ui::MenuModel::TYPE_ACTIONABLE_SUBMENU
                                 ? model->GetSubmenuModelAt(i)
                                 : nullptr;
    if (submenu) {
      AddRows(submenu, static_cast<int>(rows.size()) - 1, nullptr, rows, from, models);
    }
  }
}

}

PageMenu::PageMenu(content::WebContents* contents,
                   std::unique_ptr<RenderViewContextMenuBase> menu)
    : content::WebContentsObserver(contents), tab_(Tab::IdOf(contents)), menu_(std::move(menu)) {}

PageMenu::~PageMenu() {
  const_cast<ui::SimpleMenuModel&>(menu_->menu_model()).SetMenuModelDelegate(nullptr);
  if (!open_) {
    TellClosed();
  }
}

std::unique_ptr<RenderViewContextMenuBase> PageMenu::Show(
    content::WebContents* contents,
    std::unique_ptr<RenderViewContextMenuBase> menu) {
  if (Tab::FromWebContents(contents) && tiles::Holds(Tab::IdOf(contents))) {
    return nullptr;
  }
  Window* window = Tab::FromWebContents(contents) ? Window::Showing(Tab::IdOf(contents)) : nullptr;
  content::RenderWidgetHostView* view = contents->GetTopLevelRenderWidgetHostView();
  if (!window || !window->widget() || !view || !Host().tab_page_menu) {
    return menu;
  }
  if (Current() && Current()->open_) {
    return nullptr;
  }
  const gfx::Point screen =
      view->GetViewBounds().origin() + gfx::Vector2d(menu->params().x, menu->params().y);
  const gfx::Point dips = screen - window->widget()->GetClientAreaBoundsInScreen().OffsetFromOrigin();
  const gfx::Point point =
      gfx::ScaleToRoundedPoint(dips, platform::PointsPerDip(window->widget()));
  Current() = base::WrapUnique(new PageMenu(contents, std::move(menu)));
  Current()->Start(window->id(), point.x(), point.y(), gfx::Rect(screen, gfx::Size()));
  return nullptr;
}

void PageMenu::Start(bc_id window, double x, double y, const gfx::Rect& bounds) {
  window_ = window;
  x_ = x;
  y_ = y;
#if BUILDFLAG(IS_WIN)
  // Chrome fetches Windows' spelling suggestions when its own menu is shown, and adds them to the
  // menu after: say so, and show the menu once they are in (or when they are not coming).
  if (!menu_->params().misspelled_word.empty()) {
    waiting_ = true;
    const_cast<ui::SimpleMenuModel&>(menu_->menu_model()).SetMenuModelDelegate(this);
    menu_->NotifyObserversMenuShown(bounds);
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostDelayedTask(
        FROM_HERE,
        base::BindOnce(&PageMenu::ReportWaiting, weak_factory_.GetWeakPtr()),
        kSuggestionsWait);
    return;
  }
#endif
  Report();
}

void PageMenu::OnMenuStructureChanged() {
  if (waiting_) {
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce(&PageMenu::ReportWaiting, weak_factory_.GetWeakPtr()));
  }
}

void PageMenu::ReportWaiting() {
  if (std::exchange(waiting_, false)) {
    const_cast<ui::SimpleMenuModel&>(menu_->menu_model()).SetMenuModelDelegate(nullptr);
    Report();
  }
}

void PageMenu::Report() {
  auto& model = const_cast<ui::SimpleMenuModel&>(menu_->menu_model());
  const Row peek = {
      .command = BC_PAGE_MENU_PREVIEW_LINK,
      .title = kPreviewLinkTitle,
      .enabled = true,
  };
  const bool web_link = menu_->params().link_url.SchemeIsHTTPOrHTTPS();
  const bool peeks = Host().tab_link_to_preview &&
                     agent_space_rule::MenuHasLinkPreviewRow(web_link, RuleTabOf(web_contents()));
  std::vector<Row> rows;
  AddRows(&model, -1, peeks ? &peek : nullptr, rows, rows_, models_);
  open_ = true;
  std::vector<bc_page_menu_item> items;
  items.reserve(rows.size());
  for (const Row& row : rows) {
    items.push_back({row.command, row.title.c_str(), row.parent, row.enabled, row.checked});
  }
  Host().tab_page_menu(Host().context, window_, tab_, x_, y_, items.data(), items.size());
}

void PageMenu::Close(bc_id tab, int command) {
  PageMenu* menu = Current().get();
  if (!menu || !menu->open_ || menu->tab_ != tab) {
    return;
  }
  menu->open_ = false;
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(&PageMenu::Run, menu->weak_factory_.GetWeakPtr(), command));
}

void PageMenu::Run(int command) {
  base::WeakPtr<PageMenu> alive = weak_factory_.GetWeakPtr();
  if (command == BC_PAGE_MENU_PREVIEW_LINK && Host().tab_link_to_preview &&
      !RefusesInAgentSpace(agent_space_rule::Ask::kLinkPreview, web_contents())) {
    const content::ContextMenuParams& params = menu_->params();
    const std::string link = params.link_url.spec();
    if (Host().tab_link_to_preview(Host().context, tab_, link.c_str(), params.x, params.y)) {
      if (Tab* tab = Tab::Get(tab_)) {
        tab->link_preview_ask().Keep(link);
      }
    }
  }
  for (auto [model, index] : rows_) {
    if (command && model && model->GetCommandIdAt(index) == command &&
        model->GetTypeAt(index) != ui::MenuModel::TYPE_SUBMENU && model->IsEnabledAt(index)) {
      model->ActivatedAt(index);
      break;
    }
  }
  if (alive) {
    TellClosed();
  }
}

void PageMenu::TellClosed() {
  if (std::exchange(told_closed_, true)) {
    return;
  }
  for (auto it = models_.rbegin(); it != models_.rend(); ++it) {
    (*it)->MenuWillClose();
  }
}

void PageMenu::WebContentsDestroyed() {
  const bool open = open_;
  const bc_id tab = tab_;
  told_closed_ = true;
  Current().reset();
  if (open && Host().tab_page_menu) {
    Host().tab_page_menu(Host().context, 0, tab, 0, 0, nullptr, 0);
  }
}

}
