#ifndef BROWSER_CORE_SIDE_PANEL_H_
#define BROWSER_CORE_SIDE_PANEL_H_

#include <memory>
#include <optional>
#include <string>

#include "chrome/browser/ui/side_panel/side_panel_ui_base.h"
#include "content/public/browser/web_contents_observer.h"
#include "extensions/browser/extension_icon_image.h"

class BrowserWindowInterface;

namespace extensions {
class ExtensionSidePanelManager;
}

namespace views {
class View;
}

namespace browser_core {

class SidePanel : public SidePanelUIBase,
                  public content::WebContentsObserver,
                  public extensions::IconImage::Observer {
 public:
  static SidePanel* From(BrowserWindowInterface* browser);

  explicit SidePanel(BrowserWindowInterface* browser);
  SidePanel(const SidePanel&) = delete;
  SidePanel& operator=(const SidePanel&) = delete;
  ~SidePanel() override;

  content::WebContents* contents() const;
  std::string extension_id() const;
  gfx::Image icon() const;

  int ContentsWidth() const;
  void SaveWidth(int width);

  void OverrideContentsWidth(int width) override;
  void ResetContentsWidthOverride() override;

  using SidePanelUI::Close;
  void Close(SidePanelEntryHideReason reason, bool suppress_animations) override;
  void Toggle(SidePanelEntryKey key, SidePanelOpenTrigger open_trigger) override;
  void ShowFrom(SidePanelEntryKey entry_key, gfx::Rect starting_bounds) override;
  content::WebContents* GetWebContentsForTest(SidePanelEntryId id) override;
  void DisableAnimationsForTesting() override {}
  void SetNoDelaysForTesting(bool no_delays_for_testing) override;

 protected:
  void Show(const UniqueKey& entry,
            std::optional<SidePanelOpenTrigger> open_trigger,
            bool suppress_animations) override;
  void PopulateSidePanel(bool suppress_animations,
                         const UniqueKey& unique_key,
                         std::optional<SidePanelOpenTrigger> open_trigger,
                         SidePanelEntry* entry,
                         std::optional<SidePanelNativeView> content_view) override;
  void MaybeShowEntryOnTabStripModelChanged(SidePanelRegistry* old_contextual_registry,
                                            SidePanelRegistry* new_contextual_registry) override;

 private:
  void TitleWasSet(content::NavigationEntry* entry) override;

  void OnExtensionIconImageChanged(extensions::IconImage* image) override;

  void SetWidthOverride(std::optional<int> width);
  void Changed();

  std::unique_ptr<extensions::ExtensionSidePanelManager> extensions_;
  std::unique_ptr<views::View> view_;
  std::unique_ptr<extensions::IconImage> icon_;
  std::string icon_extension_;
  std::optional<int> width_override_;
};

}

#endif
