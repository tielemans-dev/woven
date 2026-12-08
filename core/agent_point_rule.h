#ifndef BROWSER_CORE_AGENT_POINT_RULE_H_
#define BROWSER_CORE_AGENT_POINT_RULE_H_

#include <cstddef>
#include <cstdint>
#include <optional>
#include <string>
#include <string_view>
#include <vector>

#include "base/values.h"

namespace browser_core::agent_point_rule {

// An agent acts by position only where the page's outline has no usable element: a point in its
// latest screenshot of the tab, in that picture's pixels. Every such act is still checked on the
// element found there, so the core hit-tests the point and names what it finds first.

struct Point {
  double x = 0;
  double y = 0;
};

// What the app sends with a position act: |count| numbers on the first line (x y, or x y x y for a
// drag, then any element ids the act was checked on), and for typing the text after a newline.
// Nothing when the numbers aren't all there, aren't finite, or a pixel is negative.
struct Pointed {
  Pointed();
  ~Pointed();
  Pointed(Pointed&&);
  Pointed& operator=(Pointed&&);
  std::vector<double> numbers;
  std::string text;
};
std::optional<Pointed> Parse(std::string_view text, size_t count);

// A screenshot pixel as a point in the page's viewport, in CSS pixels: the picture is the view at
// |scale| device pixels a DIP, and the page is zoomed by |zoom|. Nothing when it's outside the
// view, |width| by |height| DIPs, as the picture shows it.
std::optional<Point> InPage(Point pixel, double scale, double zoom, double width, double height);

// The square the trace pictures for a position act: |side| CSS pixels around the point, kept
// inside the view.
struct Square {
  double x = 0;
  double y = 0;
  double side = 0;
};
Square Around(Point at, double side, double width, double height);

// The element an act at a point is checked on: the nearest element at or above the hit node that
// the outline would give a ref to. |node| is the DOM node's backend id in its frame.
struct Named {
  int node = 0;
  std::string role;
  std::string name;
};
struct Hit {
  // An extension's control is at the point: agents never act on one.
  bool extension = false;
  // Nothing that can be named, such as a canvas or a map: the act counts as a plain act.
  std::optional<Named> named;
};
// |nodes| are Accessibility.getPartialAXTree's nodes for the hit node, with its relatives.
Hit HitOf(const base::ListValue& nodes, int node);

bool IsActable(std::string_view role);

}

#endif
