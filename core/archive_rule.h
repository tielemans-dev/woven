#ifndef BROWSER_CORE_ARCHIVE_RULE_H_
#define BROWSER_CORE_ARCHIVE_RULE_H_

#include <optional>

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

}

#endif
