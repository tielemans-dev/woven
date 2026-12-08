#ifndef BROWSER_CORE_PINNED_URL_H_
#define BROWSER_CORE_PINNED_URL_H_

#include <vector>

#include "components/sessions/core/serialized_navigation_entry.h"

class GURL;

namespace browser_core {

bool AtPinnedUrl(const GURL& pinned, const GURL& url, const GURL& requested);

// Puts a closed pinned tab's saved history back to its pinned address alone,
// with no wander behind it. Returns false and leaves `history` as it was when
// the tab is already at the address (or `history` is empty or `pinned` is not
// valid). An entry already holding the address keeps its title.
bool ResetToPinnedUrl(std::vector<sessions::SerializedNavigationEntry>& history,
                      int& current,
                      const GURL& pinned);

}

#endif
