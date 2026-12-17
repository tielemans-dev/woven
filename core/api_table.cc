#include <algorithm>
#include <cstring>

#include "base/compiler_specific.h"
#include "browser_core/api_internal.h"
#include "browser_core/host.h"
#include "browser_core/public/browser_core.h"

namespace browser_core {

bc_host CopyHost(const bc_host* host) {
  bc_host out{};
  if (!host) {
    return out;
  }
  const size_t given = host->size ? std::min<size_t>(host->size, sizeof(bc_host)) : sizeof(bc_host);
  UNSAFE_BUFFERS(memcpy(&out, host, given));
  out.size = sizeof(bc_host);
  return out;
}

}

const bc_api* bc_get_api(uint32_t* size) {
  static const bc_api kApi = {
      .profile_search_url = &bc_profile_search_url,
      .window_is_tiled = &browser_core::api::WindowIsTiled,
      .kept = &browser_core::api::Kept,
      .keep = &browser_core::api::Keep,
      .node_key = &browser_core::api::NodeKey,
      .key_node = &browser_core::api::KeyNode,
      .profile_app_opens = &browser_core::api::AppOpens,
      .profile_forget_app_open = &browser_core::api::ForgetAppOpen,
      .profile_zoomed_sites = &browser_core::api::ZoomedSites,
      .profile_reset_zoom = &browser_core::api::ResetZoom,
      .tab_zoom_percent = &browser_core::api::TabZoomPercent,
      .cookie_notices_hidden = &bc_cookie_notices_hidden,
      .set_cookie_notices_hidden = &bc_set_cookie_notices_hidden,
      .agent_page_tools = &browser_core::api::AgentPageTools,
      .agent_use_page_tool = &browser_core::api::AgentUsePageTool,
      .restore_pinned_urls = &browser_core::api::RestorePinnedUrls,
      .set_restore_pinned_urls = &browser_core::api::SetRestorePinnedUrls,
      .tab_split_layout = &browser_core::api::TabSplitLayout,
      .tab_set_split_layout = &browser_core::api::TabSetSplitLayout,
      .tab_split_beside = &browser_core::api::TabSplitBeside,
      .tab_menu_selection = &browser_core::api::TabMenuSelection,
      .page_protections = []() -> uint32_t {
        return BC_PAGE_SIGN_IN_DOCUMENT | BC_PAGE_ARCHIVE_KEEPS_EDITS | BC_PAGE_FIELD_FOCUS;
      },
      .agent_page_cancel = &browser_core::api::AgentPageCancel,
      .archive_clear_profile = &browser_core::api::ArchiveClearProfile,
  };
  if (size) {
    *size = sizeof(kApi);
  }
  return &kApi;
}
