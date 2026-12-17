#ifndef BROWSER_CORE_AGENT_PAGE_H_
#define BROWSER_CORE_AGENT_PAGE_H_

#include <cstdint>
#include <deque>
#include <map>
#include <memory>
#include <optional>
#include <set>
#include <string>
#include <utility>
#include <vector>

#include "base/functional/callback.h"
#include "base/functional/callback_helpers.h"
#include "base/memory/weak_ptr.h"
#include "base/time/time.h"
#include "base/timer/timer.h"
#include "base/types/expected.h"
#include "base/values.h"
#include "browser_core/agent_file_field_rule.h"
#include "browser_core/agent_permission_rule.h"
#include "browser_core/agent_reply_limit.h"
#include "browser_core/cdp_client.h"
#include "browser_core/public/browser_core.h"
#include "browser_core/secure_connections_rule.h"
#include "browser_core/withheld_fields.h"
#include "content/public/browser/weak_document_ptr.h"
#include "content/public/browser/web_contents_observer.h"
#include "content/public/browser/web_contents_user_data.h"
#include "third_party/skia/include/core/SkBitmap.h"
#include "ui/gfx/geometry/point_f.h"
#include "ui/gfx/geometry/rect.h"
#include "ui/gfx/geometry/rect_f.h"
#include "url/gurl.h"

namespace content {
class NavigationHandle;
class RenderFrameHost;
class ScopedAccessibilityMode;
}

namespace browser_core {

class AgentPage : public content::WebContentsObserver,
                  public content::WebContentsUserData<AgentPage> {
 public:
  AgentPage(const AgentPage&) = delete;
  AgentPage& operator=(const AgentPage&) = delete;
  ~AgentPage() override;

  void Act(std::string agent, uint64_t request, int action, int64_t element, std::string text);

  using Lands = base::OnceCallback<bool(const FileFieldNow& now)>;
  void Fill(int64_t element,
            std::vector<std::string> files,
            Lands lands,
            base::OnceCallback<void(bool)> put);

  static void Asked(content::WebContents* contents, int64_t load, bool opened);
  // A certificate or Safe Browsing warning has the tab: an agent may look, never get past it.
  static bool ShowsInterstitial(content::WebContents* contents);
  // The refusal's trace line and activity-log entry, shared by every way an agent might try.
  static void RefuseOnInterstitial(const char* agent, bc_id tab, const char* action, const std::string& why);
  static void PageTaken(bc_id tab, int64_t load);
  static void ClosingNotSecure(bc_id tab, bool closing);

  static void SessionEnded(bc_id tab);
  // Never answers a request it stops; a sign-in it stops empties what it filled.
  static bool Cancel(bc_id tab, const std::string& agent, uint64_t request);

  static void AppRefused(content::WebContents* contents, const GURL& url);
  static uint64_t TakeJob(content::WebContents* contents);
  static void DialogShown(bc_id tab, int kind);

  using Pictured = base::OnceCallback<void(base::expected<SkBitmap, std::string>)>;
  using Hatched = browser_core::Hatched;
  static void Picture(content::WebContents& contents,
                      std::optional<gfx::Rect> area,
                      Hatched hatched,
                      Pictured done);

 private:
  friend class content::WebContentsUserData<AgentPage>;

  struct SignInTarget {
    content::WeakDocumentPtr document;
    GURL url;
    std::vector<int64_t> fields;
    bool submitted = false;

    bool Current() const;
  };

  struct Job {
    uint64_t request;
    int action;
    int64_t element;
    std::string text;
    int64_t named = 0;
    base::TimeTicks deadline;
    bool busy = false;
    bool requests = false;
    agent_permission_rule::ShutField shut = agent_permission_rule::ShutField::kNone;
    std::vector<std::string> files;
    Lands lands;
    base::OnceCallback<void(bool)> put;
    secure_connections_rule::Asked asked;
    bool sent = false;
    std::string agent;
    std::unique_ptr<SignInTarget> sign_in;
  };
  using Reply = base::OnceCallback<void(const base::DictValue* result)>;
  using Then = base::OnceCallback<void(std::optional<gfx::RectF>)>;
  using Boxes = std::map<int64_t, gfx::RectF>;
  struct Frame {
    std::string id;
    int slot;
    size_t parent;
    base::ListValue nodes;
  };
  struct Target {
    std::string frame;
    std::string session;
    bool logging = false;
  };
  enum class Choosing { kNo, kOptions, kOpened, kChosen };
  class WheelWatch;
  struct Withholding {
    Withholding();
    ~Withholding();
    std::vector<Frame> frames;
    std::vector<std::pair<int, std::string>> unread;
    std::vector<std::pair<int64_t, FieldFacts>> fields;
    Hatched hatched = Hatched::kWithheld;
    Boxes boxes;
    base::OnceCallback<void(std::optional<Boxes>)> then;
  };
  struct Segments {
    Segments();
    ~Segments();
    int64_t field = 0;
    std::vector<int64_t> ids;
    std::vector<int64_t> holders;
    std::vector<std::vector<base::DictValue>> keys;
    size_t next = 0;
    bool submit = false;
  };

  explicit AgentPage(content::WebContents* contents);

  void Next();
  void Run();
  bool StillTheAgents();
  bool IsWebPage();
  void FailNotWebPage();
  void AfterLoad(base::OnceClosure then);

  void Ready(bool enabled, Then then);
  void Look(bool enabled, std::optional<gfx::RectF> last, int still, Then then);
  void Listen(base::OnceClosure then);
  void Log(int slot, base::OnceClosure then);
  void Logged(base::OnceClosure then);
  void Unlisten();
  void Heard(const std::string& session, const std::string& method, const base::DictValue& event);
  void Settle();
  void Quiet();
  void Still(std::vector<base::ListValue> last);
  using TreesRead = base::OnceCallback<void(std::vector<Frame> frames,
                                             std::optional<std::vector<base::ListValue>> trees)>;
  void ReadTrees(uint64_t request, std::vector<Frame> frames, TreesRead then);

  void Click();
  void CheckShut(base::OnceClosure then);
  void Press(bool focused);
  void PressInView();
  void ClickAt(int slot, gfx::PointF at, size_t step);
  void Mouse(const char* type,
             gfx::PointF at,
             int slot,
             base::OnceClosure then,
             bool held = false);
  void Choose(const base::ListValue& nodes, const std::vector<std::string>& frames);
  void ChooseNative(const std::vector<std::string>& frames,
                    size_t frame,
                    const base::DictValue& option);
  bool Shows(const base::ListValue& nodes);
  void EndChoosing();
  void Type(bool submit);
  void TypeInCombobox(bool password, bool submit);
  void TryField(std::vector<std::pair<int64_t, bool>> fields, size_t next, bool submit);
  void TypeField(int64_t field, bool password, bool submit);
  void FailPassword();
  void Focus(int64_t element, bool submit);
  void FieldFocused(int64_t element, bool submit, const base::DictValue& field);
  void CheckField(int64_t element, base::OnceCallback<void(const base::DictValue&)> then);
  void HasKeyboard(std::vector<int64_t> holders, base::OnceClosure then, size_t at = 0);
  void TypeText(int64_t field, std::vector<base::DictValue> keys, bool submit);
  void SendKeys(std::vector<int64_t> holders,
                std::vector<base::DictValue> keys,
                size_t next,
                base::OnceClosure then);
  void Typed(bool submit);
  void TypeDate(int64_t element, bool submit);
  void TypeSegments(std::unique_ptr<Segments> segments);
  void SegmentFocused(std::unique_ptr<Segments> segments, const base::DictValue& field);
  void TypeSegment(std::unique_ptr<Segments> segments);
  void PressKey(const std::string& key, base::OnceClosure then);
  void Scroll(bool down);
  void TurnWheel(bool down);
  void Wheel(const gfx::RectF& area, bool down);
  void TurnWheelAt(gfx::PointF at, bool down, float height);
  void Scrolled(bool down);
  void ScrollTo();
  void History(bool forward);
  void Screenshot();
  void Draw(std::optional<gfx::Rect> area, Hatched hatched, Pictured done);
  void Attach(size_t slot, base::OnceClosure then);
  void Copy(std::optional<gfx::Rect> area,
            Hatched hatched,
            Pictured done,
            std::optional<Boxes> before);
  void Paint(gfx::Rect source,
             Pictured done,
             Boxes before,
             SkBitmap bitmap,
             std::optional<Boxes> after);
  void Rest();
  void WithheldBoxes(Hatched hatched, base::OnceCallback<void(std::optional<Boxes>)> then);
  void ReadFields(std::unique_ptr<Withholding> withholding, size_t next);
  void Cover(std::unique_ptr<Withholding> withholding, size_t next);
  void NextField(std::unique_ptr<Withholding> withholding, size_t next);
  void DescribeField(int64_t element, Reply then);
  void Withhold(std::unique_ptr<Withholding> withholding,
                size_t next,
                const base::DictValue* described);
  void Lift(int slot, gfx::RectF box, Then then);
  void Keep(std::unique_ptr<Withholding> withholding,
            int slot,
            int64_t element,
            std::optional<gfx::RectF> box,
            void (AgentPage::*go_on)(std::unique_ptr<Withholding>, size_t),
            size_t next);
  void KeepTyped(int64_t element, std::u16string sent);

  void Snapshot();
  void Read(std::vector<Frame> read, std::vector<base::ListValue> trees);
  std::vector<Frame> Frames();
  void ReadTree(size_t next);
  void StitchTree();
  void Stitch(uint64_t request, std::vector<std::pair<size_t, std::optional<int>>> owners);
  struct Choice {
    std::string role;
    bool checked;
  };
  using ChoiceThen = base::OnceCallback<void(std::optional<Choice>)>;
  void CheckLabels(base::ListValue nodes,
                   std::vector<int64_t> fields,
                   std::vector<int64_t> labels,
                   std::map<int64_t, Choice> choices,
                   std::map<int, int> documents);
  void ChoiceOf(int64_t label, int document, ChoiceThen then);
  void FindChoice(int slot, int scope, std::optional<std::string> id, size_t kind, ChoiceThen then);
  void CheckPasswords(base::ListValue nodes,
                      std::vector<int64_t> fields,
                      std::set<int64_t> passwords,
                      std::map<int64_t, SecretKind> secrets,
                      std::map<int64_t, base::DictValue> described);
  void ReadContents(base::ListValue nodes,
                    std::set<int64_t> passwords,
                    std::vector<std::pair<int64_t, FieldFacts>> filled,
                    std::map<int64_t, base::DictValue> described,
                    size_t next);
  void Answer(std::string text, bool error, bc_agent_failure failure = BC_AGENT_FAILURE_NONE);
  void Fail(std::string why, bc_agent_failure failure = BC_AGENT_FAILURE_NONE);
  void Owe(Job& job,
           const std::string& why,
           bc_agent_failure failure = BC_AGENT_FAILURE_NONE);

  void FileField();
  void FillField();
  void SignIn();
  void SubmitSignIn(uint64_t request, int64_t password);
  void FailSignIn();
  using FieldRead = base::OnceCallback<void(std::optional<FileFieldNow> now, std::string label)>;
  void ReadField(int slot, int node, FieldRead then);
  content::RenderFrameHost* FrameById(const std::string& id);
  void EndWaiting(std::string why, std::optional<std::string> unstarted);
  void AnswerHeld();

  void Center(Then then);
  void Locate(Then then);
  void ScrollParams(int slot, int element, base::OnceCallback<void(base::DictValue)> then);
  void Measure(int slot, int element, Then then);
  void Offset(int slot, gfx::RectF box, Then then);
  void Point(const gfx::RectF& box);
  void HideSuggestions();
  void Covered(gfx::PointF at, base::OnceCallback<void(bool)> then);
  // What a point of the page holds: the DOM node there, in the deepest frame agents may use, or
  // that it's in a frame they may not (foreign).
  struct Spot {
    bool foreign = false;
    int slot = 0;
    int node = 0;
  };
  using Spotted = base::OnceCallback<void(Spot)>;
  void SpotIn(int slot, gfx::PointF at, int depth, Spotted then);
  void SpotBy(int slot,
              gfx::PointF at,
              int depth,
              int node,
              Spotted then,
              const base::DictValue* described);
  // The element an act at a point is checked on, as the outline would name it: element 0 where
  // nothing there can be named.
  struct Found {
    bool extension = false;
    int64_t element = 0;
    std::string role;
    std::string name;
    bool password = false;
  };
  using FoundThen = base::OnceCallback<void(Found)>;
  void HitAt(gfx::PointF at, FoundThen then);
  std::optional<gfx::PointF> PagePoint(double x, double y);
  void FailOutside();
  void Hit();
  void HitNext(std::vector<gfx::PointF> points, base::ListValue found);
  void AtPoint();
  void AtPointFound(gfx::PointF at, std::optional<gfx::PointF> to, int64_t to_element, Found found);
  void PointAround(gfx::PointF at);
  void DragAt(gfx::PointF from, gfx::PointF to, int step);
  bool KeysInExtension();
  void RefuseExtension(std::string why);

  int SlotOf(content::RenderFrameHost* frame);
  content::RenderFrameHost* FrameOf(int slot);

  void Send(const char* method, base::DictValue params, Reply reply, int slot = 0);
  void Replied(Reply reply, const base::DictValue* result);
  void AutoAttach(int slot);
  void Detach();
  void LetGo();

  void Dispatched(const std::string& method,
                  const base::DictValue& params,
                  const std::string& from);
  void Closed();
  void Attached(const std::string& session, const base::DictValue& event);
  void Detached(const std::string& session);

  void DidStopLoading() override;
  void DidFinishNavigation(content::NavigationHandle* navigation) override;
  void WebContentsDestroyed() override;

  const bc_id tab_;
  std::deque<Job> jobs_;
  std::optional<Job> job_;
  bool taken_ = false;
  secure_connections_rule::Asked asked_;
  bool closing_not_secure_ = false;
  struct Held {
    uint64_t request;
    std::string text;
    bool error;
    bc_agent_failure failure;
  };
  std::optional<Held> held_;
  base::OneShotTimer download_starting_;
  base::OnceClosure loaded_;
  base::OneShotTimer wait_;
  base::OneShotTimer rest_;
  CdpClient client_;
  AgentReplyLimit limit_{base::BindRepeating(&AgentPage::EndWaiting, base::Unretained(this))};
  std::vector<Target> targets_;
  std::vector<Frame> frames_;
  std::map<int64_t, std::u16string> typed_;
  bool listening_ = false;
  bool keys_refused_ = false;
  bool settling_ = false;
  std::set<std::string> requests_;
  std::set<std::string> streams_;
  base::TimeTicks last_request_;
  Choosing choosing_ = Choosing::kNo;
  std::set<int64_t> shown_;
  int64_t field_ = 0;
  int64_t chosen_ = 0;
  std::string chosen_name_;
  bool shows_ = false;
  std::unique_ptr<content::ScopedAccessibilityMode> accessibility_;
  std::unique_ptr<WheelWatch> wheel_;
  base::ScopedClosureRunner drawing_;
  base::ScopedClosureRunner working_;
  bool acted_ = false;
  int pictures_ = 0;
  std::optional<GURL> app_link_;
  std::u16string app_name_;
  base::WeakPtrFactory<AgentPage> weak_factory_{this};

  WEB_CONTENTS_USER_DATA_KEY_DECL();
};

base::ScopedClosureRunner LiftWhileWorking(content::WebContents& contents);

bool IsWebFrame(content::RenderFrameHost* frame);

struct FieldShown {
  Seen seen = Seen::kFilled;
  std::string value;
  bool secret = false;
  bool autofilled = false;
  SecretKind kind = SecretKind::kNone;
};

base::ListValue AgentTree(base::ListValue nodes,
                          const std::set<int64_t>& passwords,
                          const std::map<int64_t, FieldShown>& contents);

std::vector<int64_t> UnnamedLabels(const base::ListValue& nodes, size_t most);

}

#endif
