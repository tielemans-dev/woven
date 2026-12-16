#ifndef BROWSER_CORE_WINDOW_H_
#define BROWSER_CORE_WINDOW_H_

#include <map>
#include <memory>
#include <optional>
#include <string>
#include <vector>

#include "base/callback_list.h"
#include "base/containers/span.h"
#include "base/functional/callback.h"
#include "base/memory/raw_ptr.h"
#include "base/memory/weak_ptr.h"
#include "base/observer_list.h"
#include "base/scoped_observation.h"
#include "base/time/time.h"
#include "browser_core/closed_rule.h"
#include "browser_core/overlay_lend.h"
#include "browser_core/public/browser_core.h"
#include "browser_core/session.h"
#include "chrome/browser/ui/tabs/tab_strip_model_observer.h"
#include "components/web_modal/web_contents_modal_dialog_host.h"
#include "ui/gfx/geometry/rect.h"
#include "ui/views/view_tracker.h"
#include "ui/views/widget/widget_observer.h"

class BrowserWindowInterface;
class GURL;
class Profile;
struct NavigateParams;

namespace content {
class SessionStorageNamespaceHandle;
class WebContents;
}

namespace sessions {
class SerializedNavigationEntry;
}

namespace ui {
class SimpleMenuModel;
}

namespace tabs {
class TabDialogManager;
}

namespace views {
class Widget;
class WidgetDelegate;
}

namespace browser_core {

struct ArchivedTab;
class SidePanel;
class Space;
class Suggestions;
class WindowActions;

void HandoverClicked();
void LogHandover(const char* stage, const std::string& detail);
std::optional<base::TimeDelta> SinceHandoverClicked(base::TimeTicks at);

class Window : public web_modal::WebContentsModalDialogHost,
               public TabStripModelObserver,
               public views::WidgetObserver {
 public:
  static Window* Open(const gfx::Rect& bounds, void* ui_view, bool behind = false);
  static Window* OpenOwn(const gfx::Rect& bounds, void* ui_view, Profile* profile, Space::Own own);
  static Window* FromId(bc_id id);
  static std::vector<Window*> All();
  static Window* ForBrowser(const BrowserWindowInterface* browser);
  static Space* SpaceOf(content::WebContents* contents);
  static void CloseAll();
  static Window* Showing(bc_id tab);
  static void GiveAgentPageItsSize(content::WebContents* contents);
  static void GiveAgentPagesTheirSize();
  static Window* MiniPlayerTookKeyboard();
  static Window* Front();
  static Window* Picturing(bc_id tab);
  static void AdoptFreedPages();
  static Window* Holding(bc_id tab);
  static content::WebContents* PageOf(bc_id tab);
  static void PanesChanged();
  static bool SplitTogether(content::WebContents* contents, content::WebContents* other);
  static void LayOutShowing(bc_id tab);
  static void PageViewChanged(bc_id tab);
  static void OnPageClicked(bc_id tab);
  static void PagePressed(content::WebContents* contents);
  static void DialogPressed(views::Widget* window, views::Widget* dialog);
  static tabs::TabDialogManager* DialogsOf(content::WebContents* contents);
  static views::Widget* TabDialog(content::WebContents* contents);
  static bool ActivateContents(content::WebContents* contents);
  static void PageCommittedInNewView(bc_id tab);
  static void AdjustNavigate(NavigateParams& params);
  static Window* ForUnplaced(const NavigateParams& params);
  static bool CanDockDevTools(BrowserWindowInterface* browser);
  static void UpdateDevTools(BrowserWindowInterface* browser, content::WebContents* inspected);
  static void ShowDevTools(BrowserWindowInterface* browser, content::WebContents* inspected);
  static void TrimPageMenu(BrowserWindowInterface* browser, ui::SimpleMenuModel& menu);
  static void OnTabClosing(bc_id tab);
  static void Unload(bc_id tab, bool split);
  static void MoveToFavorites(bc_id tab, size_t index);
  static void MoveSplitToFavorites(bc_id tab, size_t index);
  static void Unfavorite(bc_id tab, bool pinned, bc_id folder, size_t index);
  static bc_id GiveFavorite(bc_id tab, bc_id space);
  static bool ReturnFavorite(bc_id tab, bc_id keeper);
  static void GiveBack(bc_id tab);
  static bool DeleteSpace(bc_id space);
  static void SetSpaceProfile(bc_id space, const std::string& profile);
  static void HiddenFavoritesGone();
  static void TabsArrived(const std::vector<bc_id>& tabs);
  static void CloseTab(bc_id tab, bool discard = false);
  static void ClosingKept(bc_id tab);
  static void CloseForArchive(bc_id tab);
  static const SavedTab* ClosedHistory(bc_id tab, size_t* index);
  static void LoadClosedHistory(const ArchivedTab& row, size_t index, SavedTab saved);
  static void ForgetPage(bc_id tab, const GURL& url);
  static void CloseBelow(bc_id tab);
  static void MoveToSpace(bc_id tab, bc_id space, bool to_agent = false, bool follows = true);
  static void MoveFolderToSpace(bc_id folder, bc_id space);
  bc_id TakeTab(bc_id tab);

  Window(const Window&) = delete;
  Window& operator=(const Window&) = delete;
  ~Window() override;

  bc_id id() const { return id_; }
  views::Widget* widget() const { return widget_.get(); }
  bc_id space() const { return space_; }
  bc_id selected() const { return selected_; }
  bool off_the_record() const { return off_the_record_; }
  bool own_space() const { return own_space_; }
  bool little() const;
  bool active() const;
  bool closing() const { return closing_; }
  base::Time inactive_since() const { return inactive_since_; }
  void set_inactive_since(base::Time since) { inactive_since_ = since; }
  bool KeepsBrowsers() const;
  bool FullScreenForPage() const;
  void LeaveFullScreen();

  void ShowSpace(bc_id space, bool page = true);
  void KeepWayBack(const Space& left) const;
  bc_id SelectedIn(bc_id space) const;
  bc_id TabToShowIn(bc_id space) const;
  void SetSelectedIn(bc_id space, bc_id tab);
  double sidebar_width() const { return sidebar_width_; }
  gfx::Rect RestoredFrame() const;
  void SetSidebarWidth(double width);
  const std::string& kept() const { return kept_; }
  void SetKept(std::string text);
  void RestoreKept(std::string text) { kept_ = std::move(text); }
  void SetPageFrame(const gfx::Rect& frame, double corner_radius);
  void SetAgentPageSize(const gfx::Size& size);
  gfx::Size AgentPageSize() const {
    return agent_page_size_.IsEmpty() ? page_frame_.size() : agent_page_size_;
  }
  void SetFocusColor(uint32_t color);
  void SetPageColor(uint32_t color);
  void SetPageMoving(bool moving);
  void SetPageScale(double scale);
  void Select(bc_id tab);
  void ShowEmptyPage() { ShowNothing(); }
  void GiveKeyboardToPage();
  void GiveKeyboardToPageEnd(bool last);
  void OverlayTakesKeyboard(bool takes);
  void UIAsksForKeyboard() { overlay_lend_.UIAsked(); }

  bc_id Clear();
  size_t UndoClear(bc_id clear);
  bc_id UndoDeleteSpace(bc_id space);
  bc_id ReopenClosedTab();
  bc_closed_next ClosedNext() const;
  bc_id ReopenClosed(bc_id id, bool show);
  bc_id RestoreArchived(bc_id id);
  bool RunExtension(const std::string& id, const gfx::Rect& anchor);
  void ShowEveryExtensionAction(bool every);
  bool RunExtensionCommand(const std::string& id, const std::string& name);
  void SetSidePanelFrame(const gfx::Rect& frame);
  void CloseSidePanel();
  bool HasSidePanel(const std::string& id);
  void ToggleSidePanel(const std::string& id);
  void SetSidePanelWidth(int width);
  void SidePanelChanged(BrowserWindowInterface* browser);
  void ReportSidePanelSoon();
  bc_id Duplicate(bc_id tab);
  bc_id OpenHistory(bc_id tab, int offset);

  void Suggest(Profile* profile,
               const std::u16string& keyword,
               const std::u16string& text,
               bool complete);

  bc_id RemoveSuggestion(const GURL& url);
  bool UndoRemoveSuggestion(bc_id removal);
  bool RedoRemoveSuggestion(bc_id removal);
  bc_id RemoveHistory(Profile* profile, const GURL& url, base::Time begin, base::Time end);
  bc_id ClearHistory(Profile* profile, base::Time begin, base::Time end);
  static void LetProfileGo(Profile* profile);

  content::WebContents* OpenTab(Profile* profile,
                                const GURL& url,
                                bool when_shown,
                                bool typed_http);
  content::WebContents* OpenHeld(Space& space, Profile* profile, const GURL& url, int64_t* load);
  content::WebContents* OpenFromPinned(bc_id pinned, const GURL& url, bool typed_http);

  content::WebContents* OpenPreview(content::WebContents& opener,
                                    const GURL& url,
                                    const gfx::Size& size);
  content::WebContents* RestoreTab(Profile* profile,
                                   base::span<const sessions::SerializedNavigationEntry> history,
                                   int current,
                                   content::SessionStorageNamespaceHandle* storage = nullptr);

  void Show(content::WebContents* contents, const gfx::Rect& frame);

  void Close();
  void CloseUnused();

  void OnBrowserGone(BrowserWindowInterface* browser);

  void AskAboutDownloads(int count, bool last_private, base::OnceCallback<void(bool)> answer);
  void AnswerDownloads(bool cancel);

  gfx::NativeView GetHostView() const override;
  gfx::Point GetDialogPosition(const gfx::Size& size) override;
  gfx::Size GetMaximumDialogSize() override;
  bool ShouldConstrainDialogBoundsByHost() override;
  void AddObserver(web_modal::ModalDialogHostObserver* observer) override;
  void RemoveObserver(web_modal::ModalDialogHostObserver* observer) override;

  void OnTabStripModelChanged(TabStripModel* tab_strip_model,
                              const TabStripModelChange& change,
                              const TabStripSelectionChange& selection) override;

  void OnWidgetActivationChanged(views::Widget* widget, bool active) override;
  void OnWidgetVisibilityChanged(views::Widget* widget, bool visible) override;
  void OnWidgetBoundsChanged(views::Widget* widget, const gfx::Rect& new_bounds) override;

 private:
  std::optional<closed_rule::Closed> NextClosed() const;
  class ClientView;
  struct Held {
    raw_ptr<BrowserWindowInterface> browser;
  };
  struct Cleared {
    bc_id tab;
    size_t index;
    bool split;
    bool selected;
    int folder = -1;
  };
  struct ClearedTabs {
    bc_id id;
    std::vector<Cleared> tabs;
    std::vector<SavedFolder> folders;
  };
  Window(bc_id id, const gfx::Rect& bounds, void* ui_view, bool behind);

  BrowserWindowInterface* BrowserFor(Profile* profile);

  bc_id Reopen(bc_id space, size_t index, const SavedTab& saved);
  bc_id CloneInto(BrowserWindowInterface& browser, content::WebContents& contents);
  void ReportTabOpened(bc_id tab,
                       bc_id opener,
                       bool foreground,
                       bc_id split_with,
                       std::optional<bc_rect> popup,
                       bool popup_placed,
                       bc_id made_for);
  Space* SpaceForOpened(content::WebContents* contents, bc_id opener, bc_id made_for) const;
  void ForgetNextTabsOpenerSoon();
  void ForgetNextTabsOpener();
  content::WebContents* OpenBehind(NavigateParams& params);
  void Adopt(bc_id tab);
  void LetGo(bool tell = true);
  void HoldPictured();
  void SetLetGo(bool let_go);
  void HandOver(Window& to, bool others_only = false);
  bool ShownElsewhere(bc_id tab) const;
  void Pick(bc_id tab);
  static void FollowMove(bc_id tab,
                         bc_id moved,
                         bc_id from,
                         bc_id space,
                         bc_id next,
                         bool follows = true);
  void SelectAfterClosing();
  void OnCloseStopped(bool closing);
  void ShowNothing();
  void LayOutPage();
  SidePanel* ShownSidePanel() const;
  void ReportSidePanel();
  void ReportSelected();
  void ReportActiveBrowser();
  void CheckLeft();
  void ActivateSpaceBrowser();
  void MarkActive(BrowserWindowInterface* shown);

  void FocusPageSoon();
  void FocusPage();

  void Destroy();

  const bc_id id_;
  std::unique_ptr<views::WidgetDelegate> delegate_;
  std::unique_ptr<views::Widget> widget_;
  base::ScopedObservation<views::Widget, views::WidgetObserver> widget_observation_{this};
  base::WeakPtr<content::WebContents> shown_;
  std::vector<bc_id> panes_;
  bool stacked_ = false;
  std::string split_layout_;
  std::vector<double> shares_;
  bc_id expanded_ = 0;
  uint32_t focus_color_ = 0;
  std::optional<uint32_t> page_color_;
  bc_id space_ = 0;
  bc_id selected_ = 0;
  bc_id waiting_ = 0;
  bc_id next_after_closing_ = 0;
  bool selecting_after_closing_ = false;
  std::map<bc_id, bc_id> selected_in_space_;
  gfx::Rect page_frame_;
  gfx::Size agent_page_size_;
  gfx::Rect focused_frame_;
  double page_corner_radius_ = 0;
  bool page_moving_ = false;
  double sidebar_width_;
  std::string kept_;
  std::vector<gfx::Rect> normal_frames_;
  std::map<Profile*, Held> browsers_;
  std::vector<ClearedTabs> cleared_;
  std::unique_ptr<Suggestions> suggestions_;
  bool closing_ = false;
  base::Time inactive_since_ = base::Time::Now();
  bool left_ = false;
  base::CallbackListSubscription close_stopped_;
  bool off_the_record_ = false;
  bool own_space_ = false;
  bool let_go_ = false;
  bool opening_tab_ = false;
  bool page_had_keyboard_ = false;
  base::WeakPtr<content::WebContents> devtools_to_show_;
  base::WeakPtr<content::WebContents> devtools_to_focus_;
  OverlayLend overlay_lend_;
  base::OnceCallback<void(bool)> downloads_answer_;
  bc_id split_with_ = 0;
  bc_id agent_opener_ = 0;
  bc_id agents_source_ = 0;
  std::optional<bc_rect> popup_;
  bool popup_placed_ = false;
  base::ObserverList<web_modal::ModalDialogHostObserver> dialog_observers_;
  views::ViewTracker popup_anchor_;
  std::unique_ptr<WindowActions> actions_;
  struct ToldSidePanel {
    std::string extension;
    std::string title;
    std::vector<uint8_t> icon;
    int width;
    friend bool operator==(const ToldSidePanel&, const ToldSidePanel&) = default;
  };
  gfx::Rect side_panel_frame_;
  base::WeakPtr<content::WebContents> side_panel_laid_out_;
  std::optional<ToldSidePanel> side_panel_told_;
  bool side_panel_report_posted_ = false;
  base::WeakPtrFactory<Window> weak_factory_{this};
};

}

#endif
