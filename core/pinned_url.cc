#include "browser_core/pinned_url.h"

#include <utility>

#include "base/time/time.h"
#include "ui/base/page_transition_types.h"
#include "url/gurl.h"

namespace browser_core {

bool AtPinnedUrl(const GURL& pinned, const GURL& url, const GURL& requested) {
  return pinned.is_valid() && ((url.is_valid() && url == pinned) ||
                               (requested.is_valid() && requested == pinned));
}

bool ResetToPinnedUrl(std::vector<sessions::SerializedNavigationEntry>& history,
                      int& current,
                      const GURL& pinned) {
  if (!pinned.is_valid() || history.empty() || current < 0 ||
      current >= static_cast<int>(history.size())) {
    return false;
  }
  const sessions::SerializedNavigationEntry& now = history[current];
  if (AtPinnedUrl(pinned, now.virtual_url(), now.original_request_url())) {
    return false;
  }
  sessions::SerializedNavigationEntry page;
  for (const sessions::SerializedNavigationEntry& entry : history) {
    if (AtPinnedUrl(pinned, entry.virtual_url(), entry.original_request_url())) {
      page = entry;
      break;
    }
  }
  if (!page.virtual_url().is_valid()) {
    page.set_virtual_url(pinned);
    page.set_original_request_url(pinned);
    page.set_transition_type(ui::PAGE_TRANSITION_AUTO_BOOKMARK);
    page.set_timestamp(base::Time::Now());
  }
  page.set_index(0);
  history.clear();
  history.push_back(std::move(page));
  current = 0;
  return true;
}

}
