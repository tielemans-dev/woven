#include "browser_core/archive_rule.h"

#include <algorithm>

namespace browser_core::archive_rule {

bool CanArchive(const Activity& activity) {
  return !activity.edited && !activity.asks_before_leaving && !activity.in_call &&
         !activity.recording && !activity.audible && !activity.picture_in_picture && !activity.held;
}

std::optional<base::TimeDelta> FromPref(double seconds, base::TimeDelta fallback) {
  if (seconds == kNever) {
    return std::nullopt;
  }
  return seconds > 0 ? base::Seconds(seconds) : fallback;
}

std::optional<base::Time> DueAt(base::Time last_seen, std::optional<base::TimeDelta> after) {
  if (!after) {
    return std::nullopt;
  }
  if (after->is_max()) {
    return base::Time::Max();
  }
  return last_seen + *after;
}

std::optional<base::TimeDelta> InSpace(bool agent, std::optional<base::TimeDelta> after) {
  if (agent) {
    return std::nullopt;
  }
  return after;
}

std::optional<base::Time> ShownElsewhere(std::optional<base::Time> due,
                                         std::optional<base::Time> since) {
  if (!due || !since) {
    return due;
  }
  return std::max(*due, *since + kShownElsewhereFor);
}

}
