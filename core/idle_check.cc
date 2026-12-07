#include "browser_core/idle_check.h"

#include <algorithm>
#include <utility>

#include "base/functional/bind.h"

namespace browser_core {

bool MayUnload(const UnloadFacts& tab) {
  if (tab.closing || tab.shown || tab.private_window || tab.agents || tab.system_page) {
    return false;
  }
  if (!tab.has_page) {
    return true;
  }
  return !tab.devtools_open && !tab.asks_before_leaving && !tab.in_call && !tab.chrome_keeps;
}

bool UnloadsUnderPressure(base::MemoryPressureLevel level) {
  return level == base::MEMORY_PRESSURE_LEVEL_CRITICAL;
}

std::optional<uint64_t> PickUnderPressure(
    std::vector<std::pair<uint64_t, base::Time>> tabs,
    base::FunctionRef<UnloadFacts(uint64_t)> facts) {
  std::stable_sort(tabs.begin(), tabs.end(),
                   [](const auto& a, const auto& b) { return a.second < b.second; });
  for (const auto& [tab, last_seen] : tabs) {
    const UnloadFacts known = facts(tab);
    if (known.has_page && MayUnload(known)) {
      return tab;
    }
  }
  return std::nullopt;
}

IdleCheck::IdleCheck(Host& host, base::TimeDelta after) : host_(host), after_(after) {}

IdleCheck::~IdleCheck() = default;

void IdleCheck::Ask() {
  if (state_ == State::kIdle) {
    state_ = State::kPosted;
    host_->Post(base::BindOnce(&IdleCheck::Start, base::Unretained(this)));
  } else if (state_ == State::kRunning) {
    again_ = true;
  }
}

void IdleCheck::Start() {
  state_ = State::kRunning;
  again_ = false;
  unchecked_.clear();
  if (host_->On()) {
    const base::Time now = base::Time::Now();
    for (uint64_t tab : host_->Tabs()) {
      std::optional<base::Time> seen = host_->LastSeen(tab);
      if (seen && now - *seen >= after_) {
        unchecked_.push_back(tab);
      }
    }
  }
  Next();
}

void IdleCheck::Next() {
  if (!unchecked_.empty() && host_->On()) {
    const uint64_t tab = unchecked_.back();
    unchecked_.pop_back();
    std::optional<base::Time> seen = host_->LastSeen(tab);
    if (seen && base::Time::Now() - *seen >= after_) {
      host_->Unload(tab);
    }
    host_->Post(base::BindOnce(&IdleCheck::Next, base::Unretained(this)));
    return;
  }
  unchecked_.clear();
  state_ = State::kIdle;
  if (again_) {
    again_ = false;
    Ask();
    return;
  }
  host_->Checked();
}

}
