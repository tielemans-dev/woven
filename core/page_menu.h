#ifndef BROWSER_CORE_PAGE_MENU_H_
#define BROWSER_CORE_PAGE_MENU_H_

#include <memory>
#include <utility>
#include <vector>

#include "base/memory/raw_ptr.h"
#include "base/memory/weak_ptr.h"
#include "browser_core/public/browser_core.h"
#include "content/public/browser/web_contents_observer.h"
#include "ui/base/models/menu_model_delegate.h"

class RenderViewContextMenuBase;

namespace gfx {
class Rect;
}

namespace ui {
class MenuModel;
}

namespace browser_core {

class PageMenu : public content::WebContentsObserver, private ui::MenuModelDelegate {
 public:
  static std::unique_ptr<RenderViewContextMenuBase> Show(
      content::WebContents* contents,
      std::unique_ptr<RenderViewContextMenuBase> menu);
  static void Close(bc_id tab, int command);

  PageMenu(const PageMenu&) = delete;
  PageMenu& operator=(const PageMenu&) = delete;
  ~PageMenu() override;

 private:
  PageMenu(content::WebContents* contents, std::unique_ptr<RenderViewContextMenuBase> menu);

  // Windows' spelling suggestions come after the menu is shown, so the menu waits for them.
  void Start(bc_id window, double x, double y, const gfx::Rect& bounds);
  void Report();
  void ReportWaiting();
  void OnIconChanged(int command_id) override {}
  void OnMenuStructureChanged() override;
  void Run(int command);
  void TellClosed();

  void WebContentsDestroyed() override;

  const bc_id tab_;
  std::unique_ptr<RenderViewContextMenuBase> menu_;
  std::vector<std::pair<raw_ptr<ui::MenuModel>, size_t>> rows_;
  std::vector<raw_ptr<ui::MenuModel>> models_;
  bool waiting_ = false;
  bc_id window_ = 0;
  double x_ = 0;
  double y_ = 0;
  bool open_ = false;
  bool told_closed_ = false;
  base::WeakPtrFactory<PageMenu> weak_factory_{this};
};

}

#endif
