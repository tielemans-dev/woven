#ifndef BROWSER_CORE_ARCHIVE_RULE_H_
#define BROWSER_CORE_ARCHIVE_RULE_H_

#include <algorithm>
#include <cstddef>
#include <optional>
#include <utility>
#include <vector>

#include "base/time/time.h"

namespace browser_core::archive_rule {

inline constexpr double kNever = -1;
inline constexpr base::TimeDelta kShownElsewhereFor = base::Days(30);

struct Activity {
  bool edited = false;
  bool asks_before_leaving = false;
  bool in_call = false;
  bool recording = false;
  bool audible = false;
  bool picture_in_picture = false;
  bool held = false;
};

bool CanArchive(const Activity& activity);

std::optional<base::TimeDelta> FromPref(double seconds, base::TimeDelta fallback);

std::optional<base::Time> DueAt(base::Time last_seen, std::optional<base::TimeDelta> after);
std::optional<base::TimeDelta> InSpace(bool agent, std::optional<base::TimeDelta> after);
std::optional<base::Time> ShownElsewhere(std::optional<base::Time> due,
                                         std::optional<base::Time> since);

// Takes what |picked| chooses out of |items|, each with the place it had, in order. PutBack puts
// all of them back in one step.
template <typename T, typename Pick>
std::vector<std::pair<size_t, T>> TakeOut(std::vector<T>& items, Pick picked) {
  std::vector<std::pair<size_t, T>> taken;
  std::vector<T> kept;
  for (size_t index = 0; index < items.size(); ++index) {
    if (picked(items[index])) {
      taken.emplace_back(index, std::move(items[index]));
    } else {
      kept.push_back(std::move(items[index]));
    }
  }
  items = std::move(kept);
  return taken;
}

template <typename T>
void PutBack(std::vector<T>& items, std::vector<std::pair<size_t, T>> taken) {
  for (auto& [index, item] : taken) {
    items.insert(items.begin() + std::min(index, items.size()), std::move(item));
  }
}

}

#endif
