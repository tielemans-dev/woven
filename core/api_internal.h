#ifndef BROWSER_CORE_API_INTERNAL_H_
#define BROWSER_CORE_API_INTERNAL_H_

#include <cstddef>
#include <cstdint>
#include <string>

#include "browser_core/public/browser_core.h"
#include "ui/base/page_transition_types.h"
#include "ui/gfx/geometry/rect.h"

class GURL;
class Profile;

namespace content {
class WebContents;
}

namespace views {
class Widget;
}

namespace browser_core {
class Space;
class Window;
}

namespace browser_core::api {

bool WindowIsTiled(bc_id window);
size_t Kept(bc_id window, char* out, size_t capacity);
void Keep(bc_id window, const char* text);
size_t NodeKey(bc_id id, char* out, size_t capacity);
bc_id KeyNode(const char* key);
size_t AppOpens(bc_id profile, char* out, size_t capacity);
void ForgetAppOpen(bc_id profile, const char* origin, const char* scheme);
size_t ZoomedSites(bc_id profile, char* out, size_t capacity);
void ResetZoom(bc_id profile, const char* host);
int TabZoomPercent(bc_id tab);
size_t AgentPageTools(const char* agent, bc_id tab, char* out, size_t capacity);
bool AgentUsePageTool(const char* agent,
                      bc_id tab,
                      const char* name,
                      const char* input,
                      void (*done)(void* context, const char* answer),
                      void* context);
bool RestorePinnedUrls();
void SetRestorePinnedUrls(bool restore);
size_t TabSplitLayout(bc_id tab, char* out, size_t capacity);
bool TabSetSplitLayout(bc_id tab, const char* layout);
bool TabSplitBeside(bc_id tab, bc_id with, bool before, bool stacked);
size_t TabMenuSelection(bc_id tab, char* out, size_t capacity);
bool AgentPageCancel(const char* agent, bc_id tab, uint64_t request);
bc_id ArchiveClearProfile(bc_id profile);

void ClosePictureInPicture(content::WebContents* contents);
gfx::Rect ToRect(bc_rect rect);
views::Widget* OpenWidget(bc_id id);
size_t CopyString(const std::string& text, char* to, size_t capacity);
GURL PageUrlOf(bc_id id);
void SplitMoved(Space& space, bc_id id);
Profile* ProfileOf(const Window& window);
int64_t LoadInTab(bc_id id,
                  const GURL& url,
                  ui::PageTransition transition,
                  bool typed_http,
                  bool new_group = false);
bool FollowInTab(bc_id id, const GURL& url, bool new_group, int64_t* load = nullptr);
Profile* LoadedProfile(bc_id profile_id);

}

#endif
