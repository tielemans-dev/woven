// A page in Safari's engine with no icon of its own shows its site's kept icon (#3500). The core
// asks the profile's favicons with `fallback_to_host` (Tab::FetchSystemPageFavicon), which Chromium
// answers with FaviconDatabase::FindBestPageURLForHost. This locks in what that lookup matches: a
// kept page of the same site on its default port, and not one on another port.

#include <optional>
#include <utility>

#include "base/files/scoped_temp_dir.h"
#include "base/test/task_environment.h"
#include "components/favicon/core/favicon_database.h"
#include "components/favicon_base/favicon_types.h"
#include "testing/gtest/include/gtest/gtest.h"
#include "url/gurl.h"

namespace browser_core {
namespace {

class SystemPageFaviconTest : public testing::Test {
 protected:
  void SetUp() override {
    ASSERT_TRUE(dir_.CreateUniqueTempDir());
    ASSERT_EQ(sql::INIT_OK, db_.Init(dir_.GetPath().AppendASCII("Favicons")));
  }

  // Keeps an icon for `page`, as the core does once a page's icon decodes.
  void Keep(const GURL& page) {
    const favicon_base::FaviconID icon =
        db_.AddFavicon(GURL("http://example.com/icon.png"), favicon_base::IconType::kFavicon);
    ASSERT_NE(0, icon);
    ASSERT_NE(0, db_.AddIconMapping(page, icon, favicon::PageUrlType::kRegular));
  }

  std::optional<std::pair<GURL, favicon::PageUrlType>> Find(const GURL& page) {
    return db_.FindBestPageURLForHost(page, {favicon_base::IconType::kFavicon});
  }

  base::test::TaskEnvironment task_environment_;
  base::ScopedTempDir dir_;
  favicon::FaviconDatabase db_;
};

TEST_F(SystemPageFaviconTest, APageOfTheSiteOnItsDefaultPortFindsTheKeptIcon) {
  Keep(GURL("http://example.com/a"));
  const auto found = Find(GURL("http://example.com/b"));
  ASSERT_TRUE(found.has_value());
  EXPECT_EQ(GURL("http://example.com/a"), found->first);
}

TEST_F(SystemPageFaviconTest, APageOnAnotherPortDoesNotFindTheKeptIcon) {
  Keep(GURL("http://example.com/a"));
  EXPECT_TRUE(!Find(GURL("http://example.com:8080/b")).has_value());
}

}  // namespace
}  // namespace browser_core
