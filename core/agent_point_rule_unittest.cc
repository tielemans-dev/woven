#include "browser_core/agent_point_rule.h"

#include "testing/gtest/include/gtest/gtest.h"

namespace browser_core::agent_point_rule {
namespace {

base::DictValue Node(std::string id,
                     std::string parent,
                     int backend,
                     std::string role,
                     std::string name = std::string()) {
  base::DictValue node = base::DictValue()
                             .Set("nodeId", std::move(id))
                             .Set("backendDOMNodeId", backend)
                             .Set("role", base::DictValue().Set("value", std::move(role)))
                             .Set("name", base::DictValue().Set("value", std::move(name)));
  if (!parent.empty()) {
    node.Set("parentId", std::move(parent));
  }
  return node;
}

base::DictValue FromExtension(base::DictValue node) {
  node.Set("properties",
           base::ListValue().Append(base::DictValue()
                                        .Set("name", "fromExtension")
                                        .Set("value", base::DictValue().Set("value", true))));
  return node;
}

TEST(AgentPointRuleTest, APointIsTwoFiniteNumbersAndADragIsFour) {
  const std::optional<Pointed> click = Parse("120 340", 2);
  ASSERT_TRUE(click);
  EXPECT_EQ(click->numbers, (std::vector<double>{120, 340}));
  EXPECT_TRUE(click->text.empty());

  const std::optional<Pointed> drag = Parse("10.5 20 300 400 4294967303", 5);
  ASSERT_TRUE(drag);
  EXPECT_EQ(drag->numbers.back(), 4294967303.0);

  EXPECT_FALSE(Parse("120", 2));
  EXPECT_FALSE(Parse("120 340 7", 2));
  EXPECT_FALSE(Parse("", 2));
  EXPECT_FALSE(Parse("x 340", 2));
  EXPECT_FALSE(Parse("nan 340", 2));
  EXPECT_FALSE(Parse("inf 340", 2));
}

TEST(AgentPointRuleTest, TypingKeepsEverythingAfterTheFirstLineAsItsText) {
  const std::optional<Pointed> typed = Parse("12 34 0\nfirst line\nsecond 5 6", 3);
  ASSERT_TRUE(typed);
  EXPECT_EQ(typed->numbers, (std::vector<double>{12, 34, 0}));
  EXPECT_EQ(typed->text, "first line\nsecond 5 6");
}

TEST(AgentPointRuleTest, AScreenshotPixelIsAPointInThePageScaledAndZoomed) {
  // A 2x screen: the picture of an 800 x 600 DIP view is 1600 x 1200 pixels.
  const std::optional<Point> at = InPage({400, 300}, 2, 1, 800, 600);
  ASSERT_TRUE(at);
  EXPECT_DOUBLE_EQ(at->x, 200);
  EXPECT_DOUBLE_EQ(at->y, 150);

  // Zoomed to 125%, the same pixel is fewer CSS pixels in.
  const std::optional<Point> zoomed = InPage({500, 250}, 1, 1.25, 800, 600);
  ASSERT_TRUE(zoomed);
  EXPECT_DOUBLE_EQ(zoomed->x, 400);
  EXPECT_DOUBLE_EQ(zoomed->y, 200);
}

TEST(AgentPointRuleTest, APointOutsideThePictureIsRefused) {
  EXPECT_TRUE(InPage({0, 0}, 1, 1, 800, 600));
  EXPECT_TRUE(InPage({799, 599}, 1, 1, 800, 600));
  EXPECT_FALSE(InPage({800, 10}, 1, 1, 800, 600));
  EXPECT_FALSE(InPage({10, 600}, 1, 1, 800, 600));
  EXPECT_FALSE(InPage({-1, 10}, 1, 1, 800, 600));
  EXPECT_FALSE(InPage({1599, 10}, 1, 1, 800, 600));
  EXPECT_TRUE(InPage({1599, 10}, 2, 1, 800, 600));
  EXPECT_FALSE(InPage({10, 10}, 0, 1, 800, 600));
  EXPECT_FALSE(InPage({10, 10}, 1, 0, 800, 600));
  EXPECT_FALSE(InPage({10, 10}, 1, 1, 0, 600));
}

TEST(AgentPointRuleTest, TheTracesSquareStaysInsideTheView) {
  const Square middle = Around({400, 300}, 120, 800, 600);
  EXPECT_DOUBLE_EQ(middle.x, 340);
  EXPECT_DOUBLE_EQ(middle.y, 240);
  EXPECT_DOUBLE_EQ(middle.side, 120);

  const Square corner = Around({5, 595}, 120, 800, 600);
  EXPECT_DOUBLE_EQ(corner.x, 0);
  EXPECT_DOUBLE_EQ(corner.y, 480);

  const Square small = Around({50, 20}, 120, 100, 40);
  EXPECT_DOUBLE_EQ(small.side, 40);
  EXPECT_DOUBLE_EQ(small.y, 0);
}

TEST(AgentPointRuleTest, TheHitIsNamedByTheNearestElementTheOutlineWouldGiveARef) {
  base::ListValue nodes;
  nodes.Append(Node("1", "", 1, "RootWebArea", "Shop"));
  nodes.Append(Node("2", "1", 2, "button", "Pay now"));
  nodes.Append(Node("3", "2", 3, "generic"));
  nodes.Append(Node("4", "3", 4, "StaticText", "Pay now"));
  const Hit hit = HitOf(nodes, 4);
  ASSERT_TRUE(hit.named);
  EXPECT_EQ(hit.named->node, 2);
  EXPECT_EQ(hit.named->role, "button");
  EXPECT_EQ(hit.named->name, "Pay now");
  EXPECT_FALSE(hit.extension);
}

TEST(AgentPointRuleTest, ACanvasOrAMapHoldsNothingThatCanBeNamed) {
  base::ListValue nodes;
  nodes.Append(Node("1", "", 1, "RootWebArea", "Map"));
  nodes.Append(Node("2", "1", 2, "main"));
  nodes.Append(Node("3", "2", 3, "canvas", "Street map"));
  const Hit hit = HitOf(nodes, 3);
  EXPECT_FALSE(hit.named);
  EXPECT_FALSE(hit.extension);

  // A node the tree doesn't have is no element either.
  EXPECT_FALSE(HitOf(nodes, 99).named);
  EXPECT_FALSE(HitOf(base::ListValue(), 3).named);
}

TEST(AgentPointRuleTest, AnIgnoredNodeIsNeverTheNamedOne) {
  base::ListValue nodes;
  nodes.Append(Node("1", "", 1, "RootWebArea"));
  nodes.Append(Node("2", "1", 2, "link", "Home"));
  base::DictValue hidden = Node("3", "2", 3, "button", "Hidden");
  hidden.Set("ignored", true);
  nodes.Append(std::move(hidden));
  const Hit hit = HitOf(nodes, 3);
  ASSERT_TRUE(hit.named);
  EXPECT_EQ(hit.named->node, 2);
  EXPECT_EQ(hit.named->role, "link");
}

TEST(AgentPointRuleTest, AFieldIsNamedSoTypingIsCheckedOnIt) {
  base::ListValue nodes;
  nodes.Append(Node("1", "", 1, "RootWebArea"));
  nodes.Append(Node("2", "1", 7, "textbox", "Message"));
  const Hit hit = HitOf(nodes, 7);
  ASSERT_TRUE(hit.named);
  EXPECT_EQ(hit.named->node, 7);
  EXPECT_EQ(hit.named->role, "textbox");
}

TEST(AgentPointRuleTest, AnExtensionsControlAnywhereAboveThePointIsSeen) {
  base::ListValue nodes;
  nodes.Append(Node("1", "", 1, "RootWebArea"));
  nodes.Append(FromExtension(Node("2", "1", 2, "dialog")));
  nodes.Append(Node("3", "2", 3, "button", "Allow"));
  const Hit hit = HitOf(nodes, 3);
  EXPECT_TRUE(hit.extension);
}

TEST(AgentPointRuleTest, ALoopInABrokenTreeEnds) {
  base::ListValue nodes;
  nodes.Append(Node("1", "2", 1, "generic"));
  nodes.Append(Node("2", "1", 2, "generic"));
  EXPECT_FALSE(HitOf(nodes, 1).named);
}

TEST(AgentPointRuleTest, TheActableRolesAreTheOutlinesRefRoles) {
  for (std::string_view role : {"button", "link", "textbox", "combobox", "checkbox", "option",
                                "menuitem", "tab", "slider", "ColorWell"}) {
    EXPECT_TRUE(IsActable(role)) << role;
  }
  for (std::string_view role : {"generic", "canvas", "image", "StaticText", "RootWebArea", "main",
                                "paragraph", ""}) {
    EXPECT_FALSE(IsActable(role)) << role;
  }
}

}
}
