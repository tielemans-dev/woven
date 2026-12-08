#ifndef BROWSER_CORE_PAGE_DIALOG_TAKE_H_
#define BROWSER_CORE_PAGE_DIALOG_TAKE_H_

#include <algorithm>
#include <cstdint>
#include <optional>
#include <utility>
#include <vector>

namespace browser_core::page_dialog_take {

// Removes the dialog `id` of `tab` from `dialogs` and hands it back, or nothing
// if it isn't there (already answered, withdrawn, or another tab's). The caller
// runs the page's callback after this returns, with the entry already out of
// the list: the page may ask again (growing `dialogs`) or close its tab
// (withdrawing others) and nothing here is left pointing into the list.
template <class Entry>
std::optional<Entry> Take(std::vector<Entry>& dialogs, uint64_t id, uint64_t tab) {
  auto found = std::ranges::find(dialogs, id, &Entry::id);
  if (found == dialogs.end() || found->tab != tab) {
    return std::nullopt;
  }
  Entry taken = std::move(*found);
  dialogs.erase(found);
  return taken;
}

}

#endif
