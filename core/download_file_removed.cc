#include "browser_core/download_file_removed.h"

#include "components/download/public/common/download_item.h"

namespace browser_core {

bool DownloadFileRemoved(const download::DownloadItem& item) {
  return item.GetState() == download::DownloadItem::COMPLETE && item.GetFileExternallyRemoved();
}

}
