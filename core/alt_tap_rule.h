#ifndef BROWSER_CORE_ALT_TAP_RULE_H_
#define BROWSER_CORE_ALT_TAP_RULE_H_

#include <utility>

namespace browser_core::alt_tap_rule {

enum class Up { kNothing, kTap, kWaitForPage };

template <class Window>
class AltTaps {
 public:
  void KeyDown(Window root, bool alt, bool repeat, bool chord) {
    if (!alt) {
      pressed_ = Window();
      waiting_ = Window();
    } else if (!repeat) {
      pressed_ = chord ? Window() : root;
    }
  }

  Up KeyUp(Window root, bool alt, bool in_ui) {
    if (!alt || !root || std::exchange(pressed_, Window()) != root) {
      return Up::kNothing;
    }
    if (in_ui) {
      return Up::kTap;
    }
    waiting_ = root;
    return Up::kWaitForPage;
  }

  void Pointer() {
    pressed_ = Window();
    waiting_ = Window();
  }

  void Deactivated(Window root) {
    if (pressed_ == root) {
      pressed_ = Window();
    }
    if (waiting_ == root) {
      waiting_ = Window();
    }
  }

  bool PageLeftAlt(Window root) { return root && std::exchange(waiting_, Window()) == root; }

 private:
  Window pressed_ = Window();
  Window waiting_ = Window();
};

}

#endif
