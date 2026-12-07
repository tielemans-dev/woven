#include "browser_core/download_file_removed.h"

#include "components/download/public/common/mock_download_item.h"
#include "testing/gmock/include/gmock/gmock.h"
#include "testing/gtest/include/gtest/gtest.h"

namespace browser_core {
namespace {

using ::testing::NiceMock;
using ::testing::Return;

TEST(DownloadFileRemovedTest, AFinishedDownloadWhoseFileWentIsRemoved) {
  NiceMock<download::MockDownloadItem> item;
  EXPECT_CALL(item, GetState()).WillRepeatedly(Return(download::DownloadItem::COMPLETE));
  EXPECT_CALL(item, GetFileExternallyRemoved()).WillRepeatedly(Return(true));
  EXPECT_TRUE(DownloadFileRemoved(item));
}

TEST(DownloadFileRemovedTest, AFinishedDownloadWhoseFileIsThereIsNot) {
  NiceMock<download::MockDownloadItem> item;
  EXPECT_CALL(item, GetState()).WillRepeatedly(Return(download::DownloadItem::COMPLETE));
  EXPECT_CALL(item, GetFileExternallyRemoved()).WillRepeatedly(Return(false));
  EXPECT_FALSE(DownloadFileRemoved(item));
}

TEST(DownloadFileRemovedTest, OnlyAFinishedDownloadCanBeRemoved) {
  for (auto state : {download::DownloadItem::IN_PROGRESS, download::DownloadItem::CANCELLED,
                     download::DownloadItem::INTERRUPTED}) {
    NiceMock<download::MockDownloadItem> item;
    EXPECT_CALL(item, GetState()).WillRepeatedly(Return(state));
    EXPECT_CALL(item, GetFileExternallyRemoved()).WillRepeatedly(Return(true));
    EXPECT_FALSE(DownloadFileRemoved(item));
  }
}

}
}
