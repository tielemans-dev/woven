#include "browser_core/split_view.h"

#include <algorithm>
#include <cmath>
#include <numeric>
#include <utility>

namespace browser_core {

namespace {

bool ValidLayout(std::string_view layout, size_t count) {
  if (count < 2 || count > kMaxSplitPanes || layout.size() != count * 2 - 1) {
    return false;
  }
  int waiting = 1;
  for (char c : layout) {
    if (!waiting || (c != '.' && c != 'H' && c != 'V')) {
      return false;
    }
    waiting += c == '.' ? -1 : 1;
  }
  return waiting == 0;
}

size_t LeftCount(std::string_view layout) {
  size_t leaves = 0;
  int waiting = 1;
  for (char c : layout.substr(1)) {
    if (c == '.') {
      ++leaves;
      if (!--waiting) {
        break;
      }
    } else {
      ++waiting;
    }
  }
  return leaves;
}

double Weight(const std::vector<double>& shares, size_t from, size_t to) {
  return std::accumulate(shares.begin() + from, shares.begin() + to, 0.0);
}

void Place(std::string_view layout,
           const std::vector<double>& shares,
           size_t from,
           size_t to,
           bc_rect frame,
           int gap,
           std::vector<bc_rect>& frames) {
  if (to == from + 1) {
    frames.push_back(frame);
    return;
  }
  const bool vertical = layout.front() == 'V';
  const size_t left = LeftCount(layout);
  const size_t mid = from + left;
  const double ratio = shares.empty() ? static_cast<double>(left) / (to - from)
                                      : Weight(shares, from, mid) / Weight(shares, from, to);
  const double length = vertical ? frame.height : frame.width;
  const double edge = std::clamp(std::round((length + gap) * ratio), 0.0, length);
  bc_rect first = frame;
  bc_rect second = frame;
  (vertical ? first.height : first.width) = std::max(0.0, edge - gap);
  (vertical ? second.y : second.x) += edge;
  (vertical ? second.height : second.width) -= edge;
  Place(layout.substr(1, left * 2 - 1), shares, from, mid, first, gap, frames);
  Place(layout.substr(left * 2), shares, mid, to, second, gap, frames);
}

}

std::vector<bc_rect> SplitFrames(std::string_view layout,
                                 const std::vector<double>& shares,
                                 bc_rect frame,
                                 int gap) {
  const size_t count = (layout.size() + 1) / 2;
  std::vector<bc_rect> frames;
  if (ValidLayout(layout, count) && (shares.empty() || shares.size() == count)) {
    frames.reserve(count);
    Place(layout, shares, 0, count, frame, gap, frames);
  }
  return frames;
}

bool SplitView::SetLayout(std::string value) {
  if (!value.empty()) {
    if (!ValidLayout(value, tabs.size())) {
      return false;
    }
    stacked = value.front() == 'V';
  }
  layout = std::move(value);
  return true;
}

void SplitView::RotateTo(bool vertical) {
  if (stacked != vertical) {
    for (char& c : layout) {
      if (c != '.') {
        c = c == 'V' ? 'H' : 'V';
      }
    }
    stacked = vertical;
  }
}

size_t SplitView::Insert(bc_id tab, bc_id with, bool before, std::optional<bool> vertical) {
  expanded = 0;
  if (layout.empty() && (!vertical || *vertical == stacked)) {
    const size_t at = before ? 0 : tabs.size();
    tabs.insert(tabs.begin() + at, tab);
    shares.clear();
    return at;
  }
  if (layout.empty()) {
    for (size_t i = 1; i < tabs.size(); ++i) {
      layout += stacked ? "V." : "H.";
    }
    layout += '.';
  }
  const size_t index = std::ranges::find(tabs, with) - tabs.begin();
  size_t leaf = layout.find('.');
  for (size_t i = 0; i < index; ++i) {
    leaf = layout.find('.', leaf + 1);
  }
  layout.replace(leaf, 1, vertical.value_or(stacked) ? "V.." : "H..");
  if (shares.empty()) {
    shares.assign(tabs.size(), 1.0 / tabs.size());
  }
  const double half = shares[index] *= 0.5;
  shares.insert(shares.begin() + index, half);
  const size_t at = before ? index : index + 1;
  tabs.insert(tabs.begin() + at, tab);
  return at;
}

void SplitView::Remove(bc_id tab) {
  const auto item = std::ranges::find(tabs, tab);
  if (item == tabs.end()) {
    return;
  }
  const size_t index = item - tabs.begin();
  if (!layout.empty() && tabs.size() > 2) {
    size_t from = 0;
    size_t to = tabs.size();
    size_t start = 0;
    for (;;) {
      const size_t left = LeftCount(std::string_view(layout).substr(start));
      const size_t mid = from + left;
      const bool first = index < mid;
      if ((first ? left : to - mid) == 1) {
        if (shares.empty()) {
          shares.assign(tabs.size(), 1.0 / tabs.size());
        }
        const double scale =
            Weight(shares, from, to) / Weight(shares, first ? mid : from, first ? to : mid);
        for (size_t i = from; i < to; ++i) {
          shares[i] *= scale;
        }
        shares.erase(shares.begin() + index);
        layout.erase(start + (first ? 1 : left * 2), 1);
        layout.erase(start, 1);
        stacked = layout.front() == 'V';
        if (layout.find(stacked ? 'H' : 'V') == std::string::npos) {
          layout.clear();
        }
        break;
      }
      if (first) {
        ++start;
        to = mid;
      } else {
        start += left * 2;
        from = mid;
      }
    }
  } else {
    shares.clear();
    layout.clear();
  }
  tabs.erase(item);
  expanded = 0;
  if (focused == tab) {
    focused = 0;
  }
}

SplitView* SplitHolding(std::vector<SplitView>& splits, bc_id tab) {
  auto it = std::ranges::find_if(
      splits, [tab](const SplitView& split) { return std::ranges::contains(split.tabs, tab); });
  return it == splits.end() ? nullptr : &*it;
}

const SplitView* SplitHolding(const std::vector<SplitView>& splits, bc_id tab) {
  auto it = std::ranges::find_if(
      splits, [tab](const SplitView& split) { return std::ranges::contains(split.tabs, tab); });
  return it == splits.end() ? nullptr : &*it;
}

std::optional<std::vector<double>> ScaledShares(std::vector<double> shares, size_t count) {
  if ((!shares.empty() && shares.size() != count) || std::ranges::any_of(shares, [](double share) {
        return !std::isfinite(share) || !(share > 0);
      })) {
    return std::nullopt;
  }
  const double sum = std::accumulate(shares.begin(), shares.end(), 0.0);
  if (!std::isfinite(sum)) {
    return std::nullopt;
  }
  for (double& share : shares) {
    share /= sum;
    if (share < 1e-8) {
      return std::nullopt;
    }
  }
  return shares;
}

namespace {

int64_t KeyOf(const std::map<bc_id, int64_t>& key, bc_id tab) {
  auto it = key.find(tab);
  return it == key.end() ? 0 : it->second;
}

}

std::vector<std::vector<bc_id>> SplitsIn(const std::vector<bc_id>& list,
                                         const std::map<bc_id, int64_t>& key) {
  std::vector<int64_t> order;
  std::map<int64_t, std::vector<bc_id>> tabs;
  for (bc_id tab : list) {
    const int64_t of = KeyOf(key, tab);
    if (!of) {
      continue;
    }
    if (!tabs.contains(of)) {
      order.push_back(of);
    }
    tabs[of].push_back(tab);
  }
  std::vector<std::vector<bc_id>> splits;
  for (int64_t of : order) {
    if (tabs[of].size() > 1) {
      splits.push_back(std::move(tabs[of]));
    }
  }
  return splits;
}

std::vector<bc_id> Gathered(const std::vector<bc_id>& list, const std::map<bc_id, int64_t>& key) {
  std::map<int64_t, std::vector<bc_id>> tabs;
  for (bc_id tab : list) {
    if (const int64_t of = KeyOf(key, tab)) {
      tabs[of].push_back(tab);
    }
  }
  std::vector<bc_id> gathered;
  for (bc_id tab : list) {
    const int64_t of = KeyOf(key, tab);
    if (!of) {
      gathered.push_back(tab);
    } else if (tabs[of].front() == tab) {
      gathered.insert(gathered.end(), tabs[of].begin(), tabs[of].end());
    }
  }
  return gathered;
}

std::vector<FavoriteUnit> MergeUnits(const std::vector<std::vector<FavoriteUnit>>& lists,
                                     std::vector<bc_id>& losers) {
  std::vector<FavoriteUnit> merged;
  std::map<std::pair<std::vector<std::string>, int>, size_t> at;
  for (const std::vector<FavoriteUnit>& list : lists) {
    std::map<std::vector<std::string>, int> counts;
    for (const FavoriteUnit& unit : list) {
      const std::pair<std::vector<std::string>, int> key(unit.urls, counts[unit.urls]++);
      auto [it, fresh] = at.try_emplace(key, merged.size());
      if (fresh) {
        merged.push_back(unit);
      } else if (FavoriteUnit& kept = merged[it->second]; unit.rank > kept.rank) {
        losers.insert(losers.end(), kept.tabs.begin(), kept.tabs.end());
        kept = unit;
      } else {
        losers.insert(losers.end(), unit.tabs.begin(), unit.tabs.end());
      }
    }
  }
  return merged;
}

}
