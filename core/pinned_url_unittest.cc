#include "browser_core/pinned_url.h"

#include <cstdint>
#include <string>
#include <string_view>
#include <vector>

#include "base/strings/utf_string_conversions.h"
#include "components/sessions/core/serialized_navigation_entry.h"
#include "testing/gtest/include/gtest/gtest.h"
#include "url/gurl.h"

namespace browser_core {
namespace {

constexpr char kPinned[] = "https://mail.example.org/";
constexpr char kLanded[] = "https://mail.example.org/u/0/inbox";
constexpr char kSignIn[] = "https://accounts.example.org/signin?continue=mail";
constexpr char kElsewhere[] = "https://example.org/news";

bool Home(const char* url, const char* requested) {
  return AtPinnedUrl(GURL(kPinned), GURL(url), GURL(requested));
}

TEST(PinnedUrl, AtThePinnedUrlIsHome) {
  EXPECT_TRUE(Home(kPinned, kPinned));
}

TEST(PinnedUrl, WhereThePinnedUrlRedirectsIsHome) {
  EXPECT_TRUE(Home(kLanded, kPinned));
  EXPECT_TRUE(Home(kSignIn, kPinned));
}

TEST(PinnedUrl, TheRedirectsPageReachedAnotherWayIsAway) {
  EXPECT_FALSE(Home(kLanded, kLanded));
}

TEST(PinnedUrl, GoneElsewhereIsAwayAndBackIsHome) {
  EXPECT_FALSE(Home(kElsewhere, kElsewhere));
  EXPECT_FALSE(Home(kLanded, kElsewhere));
  EXPECT_TRUE(Home(kLanded, kPinned));
  EXPECT_TRUE(Home(kPinned, kPinned));
}

TEST(PinnedUrl, APageThatReplacedItsOwnAddressIsStillHome) {
  EXPECT_TRUE(Home("https://mail.example.org/#inbox", kPinned));
}

TEST(PinnedUrl, APageWhoseAddressFailedToParseIsNotHomeThoughItReadsTheSame) {
  const GURL page("about://a b/~");
  const GURL pinned(page.possibly_invalid_spec());
  ASSERT_FALSE(page.is_valid());
  ASSERT_TRUE(pinned.is_valid());
  EXPECT_FALSE(AtPinnedUrl(pinned, page, page));
  EXPECT_FALSE(AtPinnedUrl(pinned, page, GURL()));
  EXPECT_TRUE(AtPinnedUrl(pinned, page, pinned));
}

TEST(PinnedUrl, NoPinnedUrlOrNoPageIsNeverHome) {
  EXPECT_FALSE(AtPinnedUrl(GURL(), GURL(), GURL()));
  EXPECT_FALSE(AtPinnedUrl(GURL(), GURL(kPinned), GURL(kPinned)));
  EXPECT_FALSE(Home("", ""));
}

class Dice {
 public:
  explicit Dice(uint64_t seed) : seed_(seed) {}

  uint64_t Next() {
    uint64_t z = (seed_ += 0x9e3779b97f4a7c15u);
    z = (z ^ (z >> 30)) * 0xbf58476d1ce4e5b9u;
    z = (z ^ (z >> 27)) * 0x94d049bb133111ebu;
    return z ^ (z >> 31);
  }

  size_t Below(size_t n) { return n ? static_cast<size_t>(Next() % n) : 0; }

  template <typename T>
  const T& Pick(const std::vector<T>& from) {
    return from[Below(from.size())];
  }

 private:
  uint64_t seed_;
};

std::string Typed(Dice& dice) {
  static const std::vector<std::string> kSchemes = {
      "https", "http", "HTTPS", "HtTp", "ftp", "file", "about", "data", "javascript",
      "chrome", "blob:https", "filesystem:http", "ws", "mailto", "", "1http", "ht tp"};
  static const std::vector<std::string> kSeparators = {"://", ":", ":/", ":///", "//", "", ":\\"};
  static const std::vector<std::string> kHosts = {
      "mail.example.org", "MAIL.Example.ORG", "mail.example.org.", "xn--bcher-kva.example",
      "b\xc3\xbc" "cher.example", "127.0.0.1", "0x7f.1", "2130706433", "[::1]", "[0:0::1]",
      "[::ffff:127.0.0.1]", "localhost", "a b", "%41.example", "", "user:pass@mail.example.org",
      "@", "[", "]", "exa\tmple.org", "\xe2\x80\x8b" "zero.example", "\xff\xfe"};
  static const std::vector<std::string> kPorts = {"", ":", ":80", ":443", ":8080", ":0",
                                                  ":65535", ":65536", ":-1", ":x", ":0080"};
  static const std::vector<std::string> kPaths = {
      "", "/", "/u/0/inbox", "/U/0/INBOX", "/a/../b", "/./", "//", "/%7e", "/~", "/%2F",
      "/a b", "/\xc3\xa9", "\\x", "/%", "/%zz", std::string("/\0x", 3)};
  static const std::vector<std::string> kQueries = {"", "?", "?a=1", "?a=1&b=2", "?b=2&a=1",
                                                    "?%20", "? "};
  static const std::vector<std::string> kFragments = {"", "#", "#inbox", "#%20", "# x"};
  static const std::vector<std::string> kAround = {"", " ", "\t", "\n", "\x0b", std::string(1, '\0')};
  if (dice.Below(8) == 0) {
    std::string bytes;
    const size_t length = dice.Below(24);
    for (size_t i = 0; i < length; ++i) {
      bytes.push_back(static_cast<char>(dice.Below(256)));
    }
    return bytes;
  }
  return dice.Pick(kAround) + dice.Pick(kSchemes) + dice.Pick(kSeparators) + dice.Pick(kHosts) +
         dice.Pick(kPorts) + dice.Pick(kPaths) + dice.Pick(kQueries) + dice.Pick(kFragments) +
         dice.Pick(kAround);
}

std::vector<GURL> Urls(uint64_t seed, size_t count) {
  Dice dice(seed);
  std::vector<GURL> urls = {GURL(), GURL(kPinned), GURL(kLanded), GURL(kSignIn), GURL(kElsewhere)};
  while (urls.size() < count) {
    urls.emplace_back(Typed(dice));
  }
  return urls;
}

TEST(PinnedUrl, AValidPinnedUrlIsHomeWhicheverWayItIsReachedAndNothingElseIs) {
  const std::vector<GURL> urls = Urls(1, 160);
  size_t homes = 0;
  for (const GURL& pinned : urls) {
    for (const GURL& url : urls) {
      for (const GURL& requested : urls) {
        const bool home = AtPinnedUrl(pinned, url, requested);
        EXPECT_EQ(home, AtPinnedUrl(pinned, requested, url));
        if (!pinned.is_valid()) {
          EXPECT_FALSE(home) << pinned.possibly_invalid_spec();
          continue;
        }
        const bool url_home = AtPinnedUrl(pinned, url, url);
        const bool requested_home = AtPinnedUrl(pinned, requested, requested);
        EXPECT_EQ(home, url_home || requested_home);
        EXPECT_EQ(url_home, url.is_valid() && url.spec() == pinned.spec());
        homes += home;
      }
      EXPECT_TRUE(AtPinnedUrl(pinned, pinned, url) || !pinned.is_valid());
    }
  }
  EXPECT_GT(homes, 0u);
}

TEST(PinnedUrl, APageThatFailedToParseIsNeverHome) {
  size_t invalid = 0;
  for (const GURL& page : Urls(2, 200000)) {
    if (page.is_valid()) {
      continue;
    }
    ++invalid;
    const GURL pinned(page.possibly_invalid_spec());
    EXPECT_FALSE(AtPinnedUrl(pinned, page, page))
        << page.possibly_invalid_spec() << pinned.possibly_invalid_spec();
  }
  EXPECT_GT(invalid, 1000u);
}

TEST(PinnedUrl, HomeIsTheSameUrlHoweverItIsWritten) {
  const GURL pinned(kPinned);
  const std::vector<std::string_view> same = {
      "https://mail.example.org/", "HTTPS://MAIL.EXAMPLE.ORG/", "https://mail.example.org",
      "https://mail.example.org:443/", " https://mail.example.org/ ",
      "https://mail.example.org/./", "https://mail.example.org/a/..",
      "https://mail.ex\tample.org/", "https:mail.example.org/", "https:\\\\mail.example.org\\"};
  for (std::string_view each : same) {
    EXPECT_TRUE(AtPinnedUrl(pinned, GURL(each), GURL())) << each;
  }
  const std::vector<std::string_view> other = {
      "http://mail.example.org/",  "https://mail.example.org:8443/", "https://mail.example.org/?",
      "https://mail.example.org./", "https://user@mail.example.org/", "https://mail.example.org/U",
      "https://mail.example.org/#"};
  for (std::string_view each : other) {
    EXPECT_FALSE(AtPinnedUrl(pinned, GURL(each), GURL())) << each;
  }
}

TEST(PinnedUrl, RewritingAUrlFromItsOwnSpecKeepsItHome) {
  for (const GURL& url : Urls(3, 20000)) {
    if (!url.is_valid()) {
      continue;
    }
    const GURL again(url.spec());
    EXPECT_TRUE(again.is_valid()) << url.spec();
    EXPECT_TRUE(AtPinnedUrl(url, again, GURL())) << url.spec();
    EXPECT_TRUE(AtPinnedUrl(again, url, GURL())) << url.spec();
  }
}


sessions::SerializedNavigationEntry Entry(const char* url, const char* title) {
  sessions::SerializedNavigationEntry entry;
  entry.set_virtual_url(GURL(url));
  entry.set_original_request_url(GURL(url));
  entry.set_title(base::UTF8ToUTF16(title));
  return entry;
}

TEST(PinnedUrl, AClosedTabAwayFromItsAddressIsResetToItAlone) {
  std::vector<sessions::SerializedNavigationEntry> history = {
      Entry(kPinned, "Mail"), Entry(kElsewhere, "News"), Entry(kSignIn, "Sign in")};
  int current = 2;
  EXPECT_TRUE(ResetToPinnedUrl(history, current, GURL(kPinned)));
  ASSERT_EQ(history.size(), 1u);
  EXPECT_EQ(current, 0);
  EXPECT_EQ(history[0].virtual_url(), GURL(kPinned));
  EXPECT_EQ(history[0].index(), 0);
  EXPECT_EQ(history[0].title(), u"Mail");
}

TEST(PinnedUrl, AResetWithNoEntryAtTheAddressMakesOne) {
  std::vector<sessions::SerializedNavigationEntry> history = {Entry(kElsewhere, "News")};
  int current = 0;
  EXPECT_TRUE(ResetToPinnedUrl(history, current, GURL(kPinned)));
  ASSERT_EQ(history.size(), 1u);
  EXPECT_EQ(history[0].virtual_url(), GURL(kPinned));
  EXPECT_EQ(history[0].original_request_url(), GURL(kPinned));
}

TEST(PinnedUrl, ATabAlreadyAtItsAddressIsLeftAlone) {
  std::vector<sessions::SerializedNavigationEntry> history = {Entry(kElsewhere, "News"),
                                                              Entry(kPinned, "Mail")};
  int current = 1;
  EXPECT_FALSE(ResetToPinnedUrl(history, current, GURL(kPinned)));
  EXPECT_EQ(history.size(), 2u);
  EXPECT_EQ(current, 1);
}

TEST(PinnedUrl, NothingToToResetToOrFromIsLeftAlone) {
  std::vector<sessions::SerializedNavigationEntry> history = {Entry(kElsewhere, "News")};
  int current = 0;
  EXPECT_FALSE(ResetToPinnedUrl(history, current, GURL()));
  EXPECT_EQ(history.size(), 1u);
  std::vector<sessions::SerializedNavigationEntry> none;
  int zero = 0;
  EXPECT_FALSE(ResetToPinnedUrl(none, zero, GURL(kPinned)));
}

}
}
