#ifndef BROWSER_CORE_SITE_CONTROLS_H_
#define BROWSER_CORE_SITE_CONTROLS_H_

#include <memory>
#include <string>

#include "base/memory/weak_ptr.h"
#include "base/scoped_observation.h"
#include "browser_core/public/browser_core.h"
#include "chrome/browser/extensions/extension_action_dispatcher.h"
#include "components/page_info/page_info.h"
#include "components/page_info/page_info_ui.h"
#include "content/public/browser/web_contents_observer.h"
#include "url/gurl.h"

class ChromePageInfoUiDelegate;
class Profile;

namespace browser_core {

class SiteControls : public PageInfoUI,
                     public content::WebContentsObserver,
                     public extensions::ExtensionActionDispatcher::Observer {
 public:
  static void Open(bc_id tab);
  static void Close();
  static void SetPermission(bc_id tab, int type, int value);
  static void Reset(bc_id tab);
  static void RemoveDevice(bc_id tab, size_t index);
  static void SetAdBlocking(bc_id tab, bool on);
  static void PictureInPicture(bc_id tab);
  static void ShowCertificate(bc_id tab);
  static void PageChanged(bc_id tab);
  static void PopupsChanged(content::WebContents* contents);
  static void LoginsChanged(Profile* profile);

  SiteControls(const SiteControls&) = delete;
  SiteControls& operator=(const SiteControls&) = delete;
  ~SiteControls() override;

 private:
  explicit SiteControls(content::WebContents* contents);

  void Read();

  void SetPermissionInfo(const PermissionInfoList& permission_info_list,
                         ChosenObjectInfoList chosen_object_info_list) override;
  void SetIdentityInfo(const IdentityInfo& identity_info) override;

  void PrimaryPageChanged(content::Page& page) override;
  void MediaStartedPlaying(const MediaPlayerInfo& info, const content::MediaPlayerId& id) override;
  void MediaStoppedPlaying(const MediaPlayerInfo& info,
                           const content::MediaPlayerId& id,
                           MediaStoppedReason reason) override;
  void MediaPictureInPictureChanged(bool is_picture_in_picture) override;
  void WebContentsDestroyed() override;

  void OnExtensionActionUpdated(extensions::ExtensionAction* action,
                                content::WebContents* contents,
                                content::BrowserContext* context) override;
  void OnShuttingDown() override;

  void NativeAdBlocked(int blocked);

  void Changed();
  void Report();

  const bc_id tab_;
  bc_id window_ = 0;
  std::unique_ptr<ChromePageInfoUiDelegate> ui_delegate_;
  std::unique_ptr<PageInfo> page_info_;
  PermissionInfoList permissions_;
  ChosenObjectInfoList devices_;
  GURL url_;
  std::string site_;
  int connection_ = BC_CONNECTION_NOT_SECURE;
  std::u16string connection_summary_;
  bool system_engine_ = false;
  bool system_engine_offered_ = false;
  bool reporting_ = false;
  int native_blocked_ = -1;
  base::ScopedObservation<extensions::ExtensionActionDispatcher,
                          extensions::ExtensionActionDispatcher::Observer>
      actions_{this};
  base::WeakPtrFactory<SiteControls> weak_factory_{this};
};

}

#endif
