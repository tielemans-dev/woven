#ifndef BROWSER_CORE_SESSION_KEEP_RULE_H_
#define BROWSER_CORE_SESSION_KEEP_RULE_H_

namespace browser_core {

// When a regular window closes or the app quits, Spaces.json keeps the session
// as it was before the first tab went, so the next launch brings it all back.
// A close or quit that a page's "Leave site?" calls off leaves the window open,
// and saving has to start again, or every tab after it is lost at the next quit.
class SessionKeepRule {
 public:
  struct Windows {
    bool quitting = false;
    bool regular_closing = false;
    bool regular_open = false;
  };

  bool saves() const { return !kept_; }

  // Returns whether the session is to be written now, before it is kept.
  bool Keep();

  // Returns whether saving starts again, so the session is to be written now
  // with what changed while it was kept. It stays kept while a quit or another
  // regular window's close goes on, and when no regular window is left open: a
  // closed last window takes its tabs out of their Spaces, and the next launch
  // brings them back only from what was kept.
  bool Resume(const Windows& windows);

 private:
  bool kept_ = false;
};

}

#endif
