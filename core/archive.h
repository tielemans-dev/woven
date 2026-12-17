#ifndef BROWSER_CORE_ARCHIVE_H_
#define BROWSER_CORE_ARCHIVE_H_

#include <optional>
#include <string>
#include <vector>

#include "base/time/time.h"
#include "base/uuid.h"
#include "browser_core/public/browser_core.h"
#include "url/gurl.h"

namespace browser_core {

struct ArchivedTab {
  bc_id id = 0;
  GURL url;
  std::string title;
  base::Time archived;
  bc_id tab = 0;
  bool little = false;
  base::Uuid space;
  bool reopens = false;
  std::string profile;
};

const std::vector<ArchivedTab>& Archived();

void LoadArchive(std::vector<ArchivedTab> archived);

void Archive(bc_id tab,
             const GURL& url,
             const std::string& title,
             const base::Uuid& space,
             bool little,
             bool reopens,
             const std::string& profile);
bool ArchiveHolds(bc_id tab);
std::vector<bc_id> ArchiveWithHistory();

void Unarchive(bc_id tab);

std::optional<ArchivedTab> TakeArchived(bc_id id);

void ClearArchive();

bc_id RemoveArchived(bc_id id);
bc_id RemoveAllArchived();
// Every archived tab of |profile|, as one removal.
bc_id RemoveArchivedOf(bc_id profile);

size_t UndoRemoved(bc_id removal);

}

#endif
