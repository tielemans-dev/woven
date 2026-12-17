#ifndef BROWSER_CORE_PAGE_IN_FIELD_RULE_H_
#define BROWSER_CORE_PAGE_IN_FIELD_RULE_H_

#include <optional>

namespace browser_core {

// Whether the user is typing in a page's field, said for every tab as it changes, and said again
// while it holds when the tab moves in or out of an Agent Space, so the host can tell agents' tabs
// from the user's.
class PageInField {
 public:
  struct Now {
    bool agents = false;
    bool editable = false;
    bool focused = false;
    bool key = false;
  };

  std::optional<bool> Update(const Now& now);
  std::optional<bool> Closed();

 private:
  bool said_ = false;
  bool agents_ = false;
};

void PageInFieldsSpacesChanged();

}

#endif
