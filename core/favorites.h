#ifndef BROWSER_CORE_FAVORITES_H_
#define BROWSER_CORE_FAVORITES_H_

#include <string>
#include <vector>

#include "browser_core/public/browser_core.h"
#include "browser_core/split_view.h"
#include "url/gurl.h"

namespace browser_core {

class Space;

class Favorites {
 public:
  Favorites() = delete;

  static int scope();
  static void SetScope(int scope);

  static std::vector<bc_id> All();
  static std::vector<bc_id> Of(const std::string& profile);
  static std::vector<bc_id> In(const Space& space);
  static std::vector<bc_id> OwnedBy(bc_id space);
  static bool ShownIn(bc_id tab, const Space& space);
  static std::string ProfileOf(bc_id tab);
  static bc_id SpaceOf(bc_id tab);
  static int SiteOf(bc_id tab);
  static bool Has(bc_id tab);
  static GURL Url(bc_id tab);

  static void Add(bc_id tab, GURL url, size_t index, bc_id space);
  static void Restore(bc_id tab, GURL url, bc_id space, int site);
  static void SetUrl(bc_id tab, GURL url);
  static void Move(bc_id tab, size_t index);
  static void Remove(bc_id tab);
  static void Unfavorite(bc_id tab);
  static bc_id StandIn(bc_id tab);
  static bool Replace(bc_id tab, bc_id with);
  static void SpaceMoved(bc_id space);
  static void SpaceDeleting(bc_id space);
  static void ProfileDeleting(const std::string& profile);
  static void Complete();

  static std::vector<bc_id> Panes(bc_id tab);
  static const SplitView* SplitOf(bc_id tab);
  static bc_id Focused(bc_id tab);
  static void SetFocused(bc_id tab);
  static void Separate(bc_id tab);
  static bool MoveInSplit(bc_id tab, size_t index);
  static bool SetStacked(bc_id tab, bool stacked);
  static bool SetSplitLayout(bc_id tab, std::string layout);
  static bool SetShares(bc_id tab, std::vector<double> shares);
  static bool SetExpanded(bc_id tab, bool expanded);
  static void AddSplit(SplitView split, const std::vector<GURL>& urls, size_t index, bc_id space);
  static void RestoreSplit(SplitView split);
};

}

#endif
