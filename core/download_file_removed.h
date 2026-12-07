#ifndef BROWSER_CORE_DOWNLOAD_FILE_REMOVED_H_
#define BROWSER_CORE_DOWNLOAD_FILE_REMOVED_H_

namespace download {
class DownloadItem;
}

namespace browser_core {

// Whether a finished download's file was moved or deleted after it completed.
// Reads Chromium's own state, which its file-existence check keeps current, so
// nothing here touches the filesystem.
bool DownloadFileRemoved(const download::DownloadItem& item);

}

#endif
