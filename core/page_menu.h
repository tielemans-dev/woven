#ifndef BROWSER_CORE_PAGE_MENU_H_
#define BROWSER_CORE_PAGE_MENU_H_

#include <memory>
#include <utility>
#include <vector>

#include "base/memory/raw_ptr.h"
#include "base/memory/weak_ptr.h"
#include "browser_core/public/browser_core.h"
#include "content/public/browser/web_contents_observer.h"

class RenderViewContextMenuBase;

namespace ui {
class MenuModel;
}

namespace browser_core {

class PageMenu : public content::WebContentsObserver {
 public:
  static std::unique_ptr<RenderViewContextMenuBase> Show(
      content::WebContents* contents,
      std::unique_ptr<RenderViewContextMenuBase> menu);
  static void Close(bc_id tab, int command);
  static size_t Selection(bc_id tab, char* out, size_t capacity);

  PageMenu(const PageMenu&) = delete;
  PageMenu& operator=(const PageMenu&) = delete;
  ~PageMenu() override;

 private:
  PageMenu(content::WebContents* contents, std::unique_ptr<RenderViewContextMenuBase> menu);

  void Report(bc_id window, double x, double y);
  void Run(int command);
  void TellClosed();

  void WebContentsDestroyed() override;

  const bc_id tab_;
  std::unique_ptr<RenderViewContextMenuBase> menu_;
  std::vector<std::pair<raw_ptr<ui::MenuModel>, size_t>> rows_;
  std::vector<raw_ptr<ui::MenuModel>> models_;
  bool open_ = false;
  bool told_closed_ = false;
  base::WeakPtrFactory<PageMenu> weak_factory_{this};
};

}

#endif
