#include "browser_core/agent_page.h"

#include <algorithm>
#include <deque>
#include <functional>
#include <iterator>
#include <map>
#include <string_view>
#include <utility>
#include <vector>

#include "base/barrier_callback.h"
#include "base/base64.h"
#include "base/barrier_closure.h"
#include "base/containers/adapters.h"
#include "base/containers/span.h"
#include "base/functional/bind.h"
#include "base/i18n/case_conversion.h"
#include "base/json/json_writer.h"
#include "base/logging.h"
#include "base/strings/strcat.h"
#include "base/scoped_multi_source_observation.h"
#include "base/strings/string_number_conversions.h"
#include "base/strings/string_util.h"
#include "base/strings/stringprintf.h"
#include "base/strings/utf_string_conversions.h"
#include "base/task/bind_post_task.h"
#include "base/task/single_thread_task_runner.h"
#include "base/task/thread_pool.h"
#include "base/time/time.h"
#include "browser_core/agent_autofill.h"
#include "browser_core/agent_file_field.h"
#include "browser_core/agent_interstitial_rule.h"
#include "browser_core/agent_job_voter.h"
#include "browser_core/agent_permissions.h"
#include "browser_core/agent_point_rule.h"
#include "browser_core/agent_session.h"
#include "browser_core/agent_sign_in_rule.h"
#include "browser_core/agent_space_page.h"
#include "browser_core/agent_splash_rule.h"
#include "browser_core/ax_text.h"
#include "browser_core/cdp_values.h"
#include "browser_core/handed.h"
#include "browser_core/host.h"
#include "browser_core/platform/window_views.h"
#include "browser_core/select_choices.h"
#include "browser_core/space.h"
#include "browser_core/tab.h"
#include "browser_core/typing_keys.h"
#include "browser_core/window.h"
#include "build/build_config.h"
#include "chrome/browser/shell_integration.h"
#include "components/autofill/content/browser/content_autofill_client.h"
#include "components/autofill/core/browser/filling/filling_product.h"
#include "components/autofill/core/browser/suggestions/suggestion_hiding_reason.h"
#include "components/performance_manager/public/performance_manager.h"
#include "components/security_interstitials/content/security_interstitial_tab_helper.h"
#include "content/public/browser/browser_accessibility_state.h"
#include "components/viz/common/frame_sinks/copy_output_result.h"
#include "mojo/public/cpp/bindings/callback_helpers.h"
#include "content/public/browser/navigation_controller.h"
#include "content/public/browser/navigation_entry.h"
#include "content/public/browser/navigation_handle.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/scoped_accessibility_mode.h"
#include "content/public/browser/render_widget_host.h"
#include "content/public/browser/render_widget_host_observer.h"
#include "content/public/browser/render_widget_host_view.h"
#include "content/public/browser/web_contents.h"
#include "third_party/blink/public/common/input/web_input_event.h"
#include "ui/accessibility/ax_action_data.h"
#include "ui/accessibility/ax_enums.mojom.h"
#include "ui/accessibility/ax_mode.h"
#include "third_party/blink/public/mojom/input/input_event_result.mojom-shared.h"
#include "ui/gfx/geometry/point_f.h"
#include "ui/gfx/geometry/rect.h"
#include "third_party/skia/include/core/SkBitmap.h"
#include "ui/gfx/codec/jpeg_codec.h"
#include "ui/gfx/geometry/size.h"
#include "url/gurl.h"
#include "url/origin.h"
#include "url/url_constants.h"

namespace browser_core {

static_assert(static_cast<int>(SecretKind::kCard) == BC_SECRET_KIND_CARD);
static_assert(static_cast<int>(SecretKind::kCode) == BC_SECRET_KIND_CODE);
static_assert(static_cast<int>(SecretKind::kOther) == BC_SECRET_KIND_OTHER);

namespace {

constexpr base::TimeDelta kLoadTimeout = base::Seconds(15);
constexpr base::TimeDelta kBusy = base::Seconds(5);
constexpr base::TimeDelta kQuiet = base::Milliseconds(500);
constexpr base::TimeDelta kFrame = base::Hertz(60);
constexpr base::TimeDelta kSplashLook = base::Milliseconds(100);
constexpr base::TimeDelta kSettle = base::Milliseconds(400);
constexpr int kComboboxDepth = 8;
constexpr char kExtensionCovers[] =
    "An extension's control covers that spot on the page, and agents can't act on an "
    "extension's controls. Ask the user if it's in the way.";
constexpr char kExtensionKeyboard[] =
    "An extension's control has the keyboard in this tab, and agents can't act on an "
    "extension's controls. Click the page outside it first, or ask the user.";
constexpr char kKeyboardMoved[] =
    "The page moved the keyboard away from the field, so typing stopped there. Take a new "
    "snapshot.";
constexpr char kKeyRefused[] = "An agent's key was refused: a password field has the keyboard.";
constexpr char kPointChanged[] =
    "The page changed at that point since the act was checked. Take a new screenshot.";
constexpr char kPointUnread[] =
    "A point is two numbers, x and y, in pixels of the tab's latest screenshot.";
constexpr char kNothingTakesTyping[] =
    "Nothing at that point takes typing. Give a point on a field in the tab's latest screenshot.";
// The trace pictures the square around a point acted at, this many CSS pixels a side.
constexpr double kPointSquare = 120;
constexpr int kDragSteps = 10;
constexpr base::TimeDelta kRest = base::Seconds(30);
constexpr base::TimeDelta kDownloadStart = base::Seconds(5);

#if BUILDFLAG(IS_MAC)
constexpr int kSelectAllModifier = 4;
#else
constexpr int kSelectAllModifier = 2;
#endif

std::vector<base::DictValue> SelectAllKeys() {
  const base::DictValue select = base::DictValue()
                                     .Set("key", "a")
                                     .Set("code", "KeyA")
                                     .Set("windowsVirtualKeyCode", 65)
                                     .Set("modifiers", kSelectAllModifier);
  std::vector<base::DictValue> keys;
  keys.push_back(select.Clone()
                     .Set("type", "rawKeyDown")
                     .Set("commands", base::ListValue().Append("selectAll")));
  keys.push_back(select.Clone().Set("type", "keyUp"));
  return keys;
}

struct Key {
  std::string_view name;
  int code;
  std::string_view text;
};
constexpr Key kKeys[] = {
    {"Enter", 13, "\r"},   {"Tab", 9, ""},         {"Escape", 27, ""},  {"Backspace", 8, ""},
    {"Delete", 46, ""},    {"Space", 32, " "},     {"ArrowUp", 38, ""}, {"ArrowDown", 40, ""},
    {"ArrowLeft", 37, ""}, {"ArrowRight", 39, ""}, {"PageUp", 33, ""},  {"PageDown", 34, ""},
    {"Home", 36, ""},      {"End", 35, ""},
};

bool IsDisabled(const base::Value& node) {
  const base::DictValue* dict = node.GetIfDict();
  const base::ListValue* properties = dict ? dict->FindList("properties") : nullptr;
  if (!properties) {
    return false;
  }
  for (const base::Value& property : *properties) {
    const base::DictValue* each = property.GetIfDict();
    const std::string* name = each ? each->FindString("name") : nullptr;
    if (name && *name == "disabled") {
      return each->FindBoolByDottedPath("value.value").value_or(false);
    }
  }
  return false;
}

std::string NameOf(const base::DictValue& node) {
  const std::string* name = node.FindStringByDottedPath("name.value");
  return name ? OneSpaced(*name) : std::string();
}

std::u16string Folded(std::string_view name) {
  return base::i18n::FoldCase(base::UTF8ToUTF16(name));
}

std::optional<std::string> AttributeOf(const base::DictValue& node, std::string_view name) {
  return CdpAttributeAnyCase(node, name);
}

std::string ChildText(const base::DictValue& node) {
  std::string text;
  if (const base::ListValue* children = node.FindList("children")) {
    for (const base::Value& child : *children) {
      const base::DictValue* dict = child.GetIfDict();
      const std::string* value = dict ? dict->FindString("nodeValue") : nullptr;
      if (value && dict->FindInt("nodeType") == 3) {
        text += *value;
      }
    }
  }
  return text;
}

std::u16string LabelOf(const base::DictValue& option) {
  const std::optional<std::string> label = AttributeOf(option, "label");
  return OneSpaced(base::UTF8ToUTF16(label && !label->empty() ? *label : ChildText(option)));
}

std::optional<std::u16string> MarkupOf(const base::DictValue& node) {
  const std::string* name = node.FindString("nodeName");
  if (!name || *name != "SELECT") {
    return std::nullopt;
  }
  std::vector<const base::DictValue*> options;
  const auto add = [&options](const base::DictValue& parent, const auto& add) -> void {
    const base::ListValue* children = parent.FindList("children");
    for (size_t i = 0; children && i < children->size(); ++i) {
      const base::DictValue* child = (*children)[i].GetIfDict();
      const std::string* tag = child ? child->FindString("nodeName") : nullptr;
      if (tag && *tag == "OPTION") {
        options.push_back(child);
      } else if (tag && *tag == "OPTGROUP") {
        add(*child, add);
      }
    }
  };
  add(node, add);
  if (options.empty()) {
    return std::nullopt;
  }
  for (const base::DictValue* option : options) {
    if (AttributeOf(*option, "selected")) {
      return LabelOf(*option);
    }
  }
  return LabelOf(*options.front());
}

void AddDescribed(FieldFacts& facts, const base::DictValue* described) {
  const base::DictValue* node = described ? described->FindDict("node") : nullptr;
  if (!node) {
    facts.secret = true;
    facts.kind = SecretKind::kOther;
    return;
  }
  const std::optional<std::string> type = AttributeOf(*node, "type");
  const std::optional<std::string> autocomplete = AttributeOf(*node, "autocomplete");
  const FieldKind kind = KindOf(type, autocomplete);
  if (kind.secret && !facts.secret) {
    facts.secret = true;
    facts.kind = kind.kind;
  }
  facts.markup = MarkupOf(*node);
  const std::string* name = node->FindString("nodeName");
  if (name && *name == "SELECT") {
    facts.value = OneSpaced(facts.value);
  }
}

constexpr size_t kMostDescribed = 64;

void Bound(std::vector<std::pair<int64_t, FieldFacts>>& fields) {
  size_t described = 0;
  for (auto& [element, facts] : fields) {
    if (Described(facts) && ++described > kMostDescribed) {
      AddDescribed(facts, nullptr);
    }
  }
}

base::DictValue Hearing() {
  return base::DictValue()
      .Set("maxTotalBufferSize", 0)
      .Set("maxResourceBufferSize", 0)
      .Set("maxPostDataSize", 0);
}

bool IsRole(const base::DictValue& node, std::string_view role) {
  const std::string* value = node.FindStringByDottedPath("role.value");
  return value && *value == role;
}

bool IsTextField(const base::DictValue& node) {
  return IsRole(node, "textbox") || IsRole(node, "searchbox");
}

bool IsPassword(const base::DictValue& node) {
  return KindOf(AttributeOf(node, "type"), AttributeOf(node, "autocomplete")).password;
}

bool IsInput(const base::DictValue& node) {
  const std::string* name = node.FindString("nodeName");
  return name && base::EqualsCaseInsensitiveASCII(*name, "input");
}

bool FocusesASegment(const base::DictValue& node) {
  static constexpr std::string_view kSegmented[] = {"date", "datetime-local", "month", "week",
                                                    "time"};
  const std::string type = base::ToLowerASCII(AttributeOf(node, "type").value_or(""));
  return IsInput(node) && std::ranges::contains(kSegmented, std::string_view(type));
}

bool FromExtension(const base::ListValue& nodes) {
  for (const base::Value& node : nodes) {
    const base::DictValue* dict = node.GetIfDict();
    if (dict && Has(*dict, "fromExtension")) {
      return true;
    }
  }
  return false;
}

bool TakesTyping(const base::ListValue& nodes) {
  const base::DictValue* field = nodes.empty() ? nullptr : nodes.front().GetIfDict();
  return field && !field->FindBool("ignored").value_or(false) && !IsDisabled(nodes.front()) &&
         !Has(*field, "readonly") && !FromExtension(nodes);
}

int64_t ElementId(int slot, int node) {
  return (int64_t{slot} << 32) | static_cast<uint32_t>(node);
}
int SlotOfElement(int64_t element) {
  return static_cast<int>(element >> 32);
}
int NodeOfElement(int64_t element) {
  return static_cast<int>(element & 0xffffffff);
}

std::optional<int64_t> ElementOf(const base::DictValue& node) {
  const std::optional<double> id = node.FindDouble("backendDOMNodeId");
  return id ? std::optional<int64_t>(static_cast<int64_t>(*id)) : std::nullopt;
}

base::ListValue Tagged(base::ListValue nodes, const std::string& prefix, int slot) {
  for (base::Value& node : nodes) {
    base::DictValue* dict = node.GetIfDict();
    if (!dict) {
      continue;
    }
    for (const char* key : {"nodeId", "parentId"}) {
      if (const std::string* id = dict->FindString(key)) {
        dict->Set(key, prefix + *id);
      }
    }
    if (base::ListValue* children = dict->FindList("childIds")) {
      for (base::Value& child : *children) {
        if (const std::string* id = child.GetIfString()) {
          child = base::Value(prefix + *id);
        }
      }
    }
    if (const std::optional<int> backend = dict->FindInt("backendDOMNodeId")) {
      dict->Set("backendDOMNodeId", static_cast<double>(ElementId(slot, *backend)));
    }
  }
  return nodes;
}

constexpr char kNoPicture[] = "The page couldn't be pictured.";
constexpr char kPictureChanged[] = "The page changed while it was pictured. Try again.";

base::DictValue AutoAttaching() {
  return base::DictValue()
      .Set("autoAttach", true)
      .Set("waitForDebuggerOnStart", false)
      .Set("flatten", true)
      .Set("filter", base::ListValue().Append(base::DictValue().Set("type", "iframe")));
}

constexpr size_t kLabelsAsked = 20;
constexpr std::string_view kChoiceKinds[] = {"radio", "checkbox"};

std::string ChoiceSelector(std::string_view kind, const std::optional<std::string>& id) {
  std::string selector = base::StrCat({"input[type=", kind, "]"});
  if (!id) {
    return selector;
  }
  selector += "[id=\"";
  for (const char each : *id) {
    if (each == '"' || each == '\\') {
      selector += '\\';
      selector += each;
    } else if (static_cast<unsigned char>(each) < 0x20 || each == 0x7f) {
      selector += base::StringPrintf("\\%x ", static_cast<unsigned char>(each));
    } else {
      selector += each;
    }
  }
  selector += "\"]";
  return selector;
}

constexpr int kFill = -1;

const char* ActionName(int action) {
  switch (action) {
    case BC_AGENT_PAGE_CLICK:
    case BC_AGENT_PAGE_CLICK_AT:
      return "click";
    case BC_AGENT_PAGE_TYPE:
    case BC_AGENT_PAGE_TYPE_SUBMIT:
    case BC_AGENT_PAGE_TYPE_AT:
    case BC_AGENT_PAGE_TYPE_AT_SUBMIT:
    case kFill:
      return "type";
    case BC_AGENT_PAGE_DRAG:
      return "drag";
    case BC_AGENT_PAGE_KEY:
      return "press_key";
    case BC_AGENT_PAGE_SCROLL_DOWN:
    case BC_AGENT_PAGE_SCROLL_UP:
    case BC_AGENT_PAGE_SCROLL_TO:
      return "scroll";
    case BC_AGENT_PAGE_SELECT:
      return "select_option";
    case BC_AGENT_PAGE_FILE_FIELD:
      return "upload";
    case BC_AGENT_PAGE_SIGN_IN:
      return "sign_in";
    default:
      return "act";
  }
}

bool Types(int action) {
  return action == BC_AGENT_PAGE_TYPE || action == BC_AGENT_PAGE_TYPE_SUBMIT ||
         action == BC_AGENT_PAGE_TYPE_AT || action == BC_AGENT_PAGE_TYPE_AT_SUBMIT;
}

constexpr char kFieldGone[] = "The element isn't on the page any more. Take a new snapshot.";

void Report(bc_id tab, uint64_t request, std::string text, bool error, bc_agent_failure failure) {
  if (Host().agent_page_done) {
    Host().agent_page_done(Host().context, tab, request, text.c_str(), error, failure);
  }
}

}

base::ScopedClosureRunner LiftWhileWorking(content::WebContents& contents) {
  return AgentJobVoter::Lift(
      performance_manager::PerformanceManager::GetPrimaryPageNodeForWebContents(&contents));
}

bool IsWebFrame(content::RenderFrameHost* frame) {
  const std::string& scheme =
      frame->GetLastCommittedOrigin().GetTupleOrPrecursorTupleIfOpaque().scheme();
  return scheme == url::kHttpScheme || scheme == url::kHttpsScheme;
}

base::ListValue AgentTree(base::ListValue nodes,
                          const std::set<int64_t>& passwords,
                          const std::map<int64_t, FieldShown>& contents) {
  std::map<std::string, std::vector<std::string>> choices = SelectChoices(nodes);
  std::map<std::string, const base::DictValue*> by_id;
  for (const base::Value& node : nodes) {
    const base::DictValue* dict = node.GetIfDict();
    const std::string* id = dict ? dict->FindString("nodeId") : nullptr;
    if (id) {
      by_id[*id] = dict;
    }
  }
  std::set<std::string> under_fields;
  std::vector<std::string> steps;
  const auto children_of = [&steps](const base::DictValue& node) {
    if (const base::ListValue* children = node.FindList("childIds")) {
      for (const base::Value& child : *children) {
        if (const std::string* id = child.GetIfString()) {
          steps.push_back(*id);
        }
      }
    }
  };
  std::map<std::string, base::ListValue> lists;
  for (const auto& [id, node] : by_id) {
    const base::ListValue* children = IsField(*node) ? node->FindList("childIds") : nullptr;
    if (!children) {
      continue;
    }
    for (const base::Value& child : *children) {
      const std::string* each = child.GetIfString();
      if (!each) {
        continue;
      }
      const auto found = by_id.find(*each);
      if (IsRole(*node, "combobox") && found != by_id.end() && IsRole(*found->second, "listbox")) {
        lists[id].Append(*each);
      } else {
        steps.push_back(*each);
      }
    }
  }
  while (!steps.empty()) {
    const std::string id = std::move(steps.back());
    steps.pop_back();
    if (!under_fields.insert(id).second) {
      continue;
    }
    if (auto found = by_id.find(id); found != by_id.end()) {
      children_of(*found->second);
    }
  }
  by_id.clear();
  base::ListValue kept;
  for (base::Value& node : nodes) {
    base::DictValue* dict = node.GetIfDict();
    const std::string* id = dict ? dict->FindString("nodeId") : nullptr;
    if (!id || under_fields.contains(*id) || Has(*dict, "fromExtension")) {
      continue;
    }
    dict->Remove("value");
    const std::optional<int64_t> backend = ElementOf(*dict);
    if (const auto field = backend ? contents.find(*backend) : contents.end();
        field != contents.end()) {
      switch (field->second.seen) {
        case Seen::kValue:
          dict->Set("holds", field->second.value);
          break;
        case Seen::kEmpty:
          dict->Set("contents", "empty");
          break;
        case Seen::kFilled:
          dict->Set("contents", "filled");
          break;
        case Seen::kChanged:
          dict->Set("contents", "changed");
          break;
      }
      if (IsTextField(*dict) || IsRole(*dict, "combobox")) {
        TellKinds(*dict, field->second.secret, field->second.autofilled, field->second.kind);
      }
    }
    if (IsField(*dict)) {
      if (auto list = lists.find(*id); list != lists.end()) {
        dict->Set("childIds", std::move(list->second));
      } else {
        dict->Remove("childIds");
      }
    }
    if (auto select = choices.find(*id); select != choices.end() && !select->second.empty()) {
      base::ListValue names;
      for (std::string& name : select->second) {
        names.Append(std::move(name));
      }
      dict->Set("choices", std::move(names));
    }
    if (base::ListValue* properties = dict->FindList("properties")) {
      properties->EraseIf([](const base::Value& property) {
        const base::DictValue* each = property.GetIfDict();
        const std::string* name = each ? each->FindString("name") : nullptr;
        return !name || *name == "valuetext";
      });
    }
    if (backend && passwords.contains(*backend)) {
      dict->Set("password", true);
    }
    kept.Append(std::move(node));
  }
  return kept;
}

std::vector<int64_t> UnnamedLabels(const base::ListValue& nodes, size_t most) {
  std::set<int64_t> named;
  for (const base::Value& node : nodes) {
    const base::DictValue* dict = node.GetIfDict();
    const std::optional<int64_t> element = dict ? ElementOf(*dict) : std::nullopt;
    const base::ListValue* sources = element ? dict->FindListByDottedPath("name.sources") : nullptr;
    if (!sources) {
      continue;
    }
    for (const base::Value& source : *sources) {
      const base::DictValue* each = source.GetIfDict();
      const base::ListValue* related =
          each ? each->FindListByDottedPath("nativeSourceValue.relatedNodes") : nullptr;
      if (!related) {
        continue;
      }
      for (const base::Value& label : *related) {
        const base::DictValue* label_dict = label.GetIfDict();
        if (const std::optional<int> id =
                label_dict ? label_dict->FindInt("backendDOMNodeId") : std::nullopt) {
          named.insert(ElementId(SlotOfElement(*element), *id));
        }
      }
    }
  }
  std::vector<int64_t> labels;
  for (const base::Value& node : nodes) {
    const base::DictValue* dict = node.GetIfDict();
    const std::optional<int64_t> element = dict ? ElementOf(*dict) : std::nullopt;
    if (element && IsRole(*dict, "LabelText") && !named.contains(*element) &&
        labels.size() < most) {
      labels.push_back(*element);
    }
  }
  return labels;
}

class AgentPage::WheelWatch : public content::RenderWidgetHost::InputEventObserver,
                              public content::RenderWidgetHostObserver {
 public:
  explicit WheelWatch(content::WebContents& contents) {
    contents.GetPrimaryMainFrame()->ForEachRenderFrameHost(
        [this](content::RenderFrameHost* frame) {
          content::RenderWidgetHost* widget = frame->GetRenderWidgetHost();
          if (widget && !acks_.IsObservingSource(widget)) {
            acks_.AddObservation(widget);
            gone_.AddObservation(widget);
          }
        });
  }

  bool moved() const { return moved_; }

 private:
  void OnInputEventAck(const content::RenderWidgetHost&,
                       blink::mojom::InputEventResultSource,
                       blink::mojom::InputEventResultState state,
                       const blink::WebInputEvent& event) override {
    const blink::WebInputEvent::Type type = event.GetType();
    if (state == blink::mojom::InputEventResultState::kConsumed &&
        (type == blink::WebInputEvent::Type::kGestureScrollUpdate ||
         type == blink::WebInputEvent::Type::kMouseWheel)) {
      moved_ = true;
    }
  }

  void RenderWidgetHostDestroyed(content::RenderWidgetHost* widget) override {
    acks_.RemoveObservation(widget);
    gone_.RemoveObservation(widget);
  }

  bool moved_ = false;
  base::ScopedMultiSourceObservation<content::RenderWidgetHost,
                                     content::RenderWidgetHost::InputEventObserver>
      acks_{this};
  base::ScopedMultiSourceObservation<content::RenderWidgetHost, content::RenderWidgetHostObserver>
      gone_{this};
};

AgentPage::AgentPage(content::WebContents* contents)
    : content::WebContentsObserver(contents),
      content::WebContentsUserData<AgentPage>(*contents),
      tab_(Tab::IdOf(contents)),
      client_(*contents) {
  client_.SetEventCallback(base::BindRepeating(&AgentPage::Dispatched, base::Unretained(this)));
  client_.SetClosedCallback(base::BindRepeating(&AgentPage::Closed, base::Unretained(this)));
}

AgentPage::~AgentPage() {
  Detach();
}

void AgentPage::Act(std::string agent,
                    uint64_t request,
                    int action,
                    int64_t element,
                    std::string text) {
  acted_ = true;
  Job job{request, action, element, std::move(text)};
  if (action == BC_AGENT_PAGE_SIGN_IN) {
    auto* frame = GetWebContents().GetPrimaryMainFrame();
    job.sign_in = std::make_unique<SignInTarget>();
    job.sign_in->document = frame->GetWeakDocumentPtr();
    job.sign_in->url = frame->GetLastCommittedURL();
  }
  job.agent = std::move(agent);
  job.asked = secure_connections_rule::TakenBy(asked_, action == BC_AGENT_PAGE_QUIET);
  jobs_.push_back(std::move(job));
  Next();
}

void AgentPage::Fill(int64_t element,
                     std::vector<std::string> files,
                     Lands lands,
                     base::OnceCallback<void(bool)> put) {
  Job job{0, kFill, element, std::string()};
  job.files = std::move(files);
  job.lands = std::move(lands);
  job.put = std::move(put);
  jobs_.push_back(std::move(job));
  Next();
}

void AgentPage::Asked(content::WebContents* contents, int64_t load, bool opened) {
  if (!contents) {
    return;
  }
  CreateForWebContents(contents);
  FromWebContents(contents)->asked_ = {.load = load, .opened = opened};
}

void AgentPage::PageTaken(bc_id tab, int64_t load) {
  content::WebContents* contents = Tab::FromId(tab);
  AgentPage* page = contents ? FromWebContents(contents) : nullptr;
  if (!page) {
    return;
  }
  const auto asked = [load](const Job& job) {
    return secure_connections_rule::AskedFor(job.asked, load);
  };
  if (page->job_ && asked(*page->job_)) {
    page->Fail(secure_connections_rule::NotOpened(page->job_->asked.opened),
               BC_AGENT_FAILURE_NOT_SECURE);
    return;
  }
  const auto queued = std::ranges::find_if(page->jobs_, asked);
  if (queued != page->jobs_.end()) {
    Job job = std::move(*queued);
    page->jobs_.erase(queued);
    page->Owe(job, secure_connections_rule::NotOpened(job.asked.opened),
              BC_AGENT_FAILURE_NOT_SECURE);
  }
}

void AgentPage::ClosingNotSecure(bc_id tab, bool closing) {
  content::WebContents* contents = Tab::FromId(tab);
  if (AgentPage* page = contents ? FromWebContents(contents) : nullptr) {
    page->closing_not_secure_ = closing;
  }
}

void AgentPage::SessionEnded(bc_id tab) {
  content::WebContents* contents = Tab::FromId(tab);
  if (AgentPage* page = contents ? AgentPage::FromWebContents(contents) : nullptr) {
    page->LetGo();
  }
}

bool AgentPage::Cancel(bc_id tab, const std::string& agent, uint64_t request) {
  content::WebContents* contents = Tab::FromId(tab);
  AgentPage* page = contents ? FromWebContents(contents) : nullptr;
  if (!page || !request) {
    return false;
  }
  const auto mine = [&](const Job& job) { return job.request == request && job.agent == agent; };
  const auto queued = std::ranges::find_if(page->jobs_, mine);
  const bool running = page->job_ && mine(*page->job_) && !page->taken_;
  const bool submitted = running && page->job_->sign_in && page->job_->sign_in->submitted;
  const PageCancel cancel = CancelPage(queued != page->jobs_.end(), running, submitted);
  if (cancel == PageCancel::kDropQueued) {
    std::ranges::fill(queued->text, '\0');
    page->jobs_.erase(queued);
    return true;
  }
  if (cancel != PageCancel::kStopRunning) {
    return false;
  }
  std::ranges::fill(page->job_->text, '\0');
  // A taken job answers nothing: the host already told its agent.
  page->taken_ = true;
  if (page->job_->sign_in) {
    page->FailSignIn();
  } else {
    page->Fail("The request was cancelled.");
  }
  return true;
}

uint64_t AgentPage::TakeJob(content::WebContents* contents) {
  AgentPage* page = AgentPage::FromWebContents(contents);
  if (!page) {
    return 0;
  }
  page->download_starting_.Stop();
  if (page->held_) {
    return std::exchange(page->held_, std::nullopt)->request;
  }
  if (page->job_ && !page->taken_) {
    page->taken_ = true;
    return page->job_->request;
  }
  return 0;
}

void AgentPage::Next() {
  if (job_ || jobs_.empty()) {
    return;
  }
  job_ = std::move(jobs_.front());
  jobs_.pop_front();
  limit_.Started();
  rest_.Stop();
  working_ = LiftWhileWorking(GetWebContents());
  if (!drawing_) {
    drawing_ = GetWebContents().IncrementCapturerCount(gfx::Size(), true,
                                                       false,
                                                       false);
  }
  AfterLoad(base::BindOnce(&AgentPage::Run, weak_factory_.GetWeakPtr()));
}

bool AgentPage::IsWebPage() {
  return GetWebContents().GetLastCommittedURL().SchemeIsHTTPOrHTTPS();
}

void AgentPage::FailNotWebPage() {
  content::WebContents& contents = GetWebContents();
  const content::NavigationEntry* pending = contents.GetController().GetPendingEntry();
  const GURL loading = pending ? pending->GetURL() : GURL();
  if (contents.IsLoading() && loading.SchemeIsHTTPOrHTTPS()) {
    std::string_view site = loading.host();
    if (base::StartsWith(site, "www.")) {
      site.remove_prefix(4);
    }
    Fail(base::StrCat({site, " is still loading after ",
                       base::NumberToString(kLoadTimeout.InSeconds()), " s. Wait, or try again."}),
         BC_AGENT_FAILURE_LOADING);
    return;
  }
  Fail("The tab's page isn't an http or https page, the only pages agents may use.",
       BC_AGENT_FAILURE_NOT_WEB_PAGE);
}

bool AgentPage::StillTheAgents() {
  return job_->agent.empty() ? IsAgentTab(&GetWebContents())
                             : Space::AgentMayAct(job_->agent, tab_);
}

void AgentPage::Run() {
  if (IsHeld(tab_)) {
    Fail("The user has this tab until they hand it back. Ask for it with ask_for_tab.",
         BC_AGENT_FAILURE_HELD);
    return;
  }
  if (!StillTheAgents()) {
    Fail("The tab isn't in the agent's own Space.", BC_AGENT_FAILURE_NOT_ITS_SPACE);
    return;
  }
  const int action = job_->action;
  const bool history = action == BC_AGENT_PAGE_BACK || action == BC_AGENT_PAGE_FORWARD;
  if (!history && !IsWebPage()) {
    FailNotWebPage();
    return;
  }
  const bool looks = action == BC_AGENT_PAGE_SNAPSHOT || action == BC_AGENT_PAGE_SCREENSHOT ||
                     action == BC_AGENT_PAGE_QUIET || action == BC_AGENT_PAGE_BACK ||
                     action == BC_AGENT_PAGE_HIT;
  if (std::optional<std::string> why =
          InterstitialRefusal(ShowsInterstitial(&GetWebContents()),
                              looks ? InterstitialAct::kLook : InterstitialAct::kInput)) {
    const Space* space = Space::Holding(tab_);
    RefuseOnInterstitial(space && space->agent() ? space->agent()->id.c_str() : job_->agent.c_str(),
                         tab_, ActionName(action), *why);
    Fail(*std::move(why));
    return;
  }
  const int slot = SlotOfElement(job_->element);
  content::RenderFrameHost* frame = slot ? FrameOf(slot) : nullptr;
  if (slot && (!frame || !IsWebFrame(frame))) {
    Fail("The element isn't on the page any more. Take a new snapshot.");
    return;
  }
  HideSuggestions();
  switch (action) {
    case BC_AGENT_PAGE_SNAPSHOT:
      Snapshot();
      return;
    case BC_AGENT_PAGE_CLICK:
      Click();
      return;
    case BC_AGENT_PAGE_TYPE:
    case BC_AGENT_PAGE_TYPE_SUBMIT:
      Type(action == BC_AGENT_PAGE_TYPE_SUBMIT);
      return;
    case BC_AGENT_PAGE_KEY:
      Listen(base::BindOnce(
          [](base::WeakPtr<AgentPage> page) {
            if (page) {
              page->PressKey(page->job_->text, base::BindOnce(&AgentPage::Settle, page));
            }
          },
          weak_factory_.GetWeakPtr()));
      return;
    case BC_AGENT_PAGE_SCROLL_DOWN:
    case BC_AGENT_PAGE_SCROLL_UP:
      Scroll(action == BC_AGENT_PAGE_SCROLL_DOWN);
      return;
    case BC_AGENT_PAGE_SCROLL_TO:
      ScrollTo();
      return;
    case BC_AGENT_PAGE_BACK:
    case BC_AGENT_PAGE_FORWARD:
      Listen(base::BindOnce(&AgentPage::History, weak_factory_.GetWeakPtr(),
                            action == BC_AGENT_PAGE_FORWARD));
      return;
    case BC_AGENT_PAGE_SCREENSHOT:
      Screenshot();
      return;
    case BC_AGENT_PAGE_QUIET:
      if (listening_) {
        job_->deadline = base::TimeTicks::Now() + kBusy;
        Settle();
        return;
      }
      Listen(base::BindOnce(&AgentPage::Settle, weak_factory_.GetWeakPtr()));
      return;
    case BC_AGENT_PAGE_SELECT:
      if (!job_->element || job_->text.empty()) {
        Fail("Choosing needs an element and an option.");
        return;
      }
      field_ = job_->element;
      choosing_ = Choosing::kOptions;
      Snapshot();
      return;
    case BC_AGENT_PAGE_FILE_FIELD:
      FileField();
      return;
    case BC_AGENT_PAGE_HIT:
      Hit();
      return;
    case BC_AGENT_PAGE_CLICK_AT:
    case BC_AGENT_PAGE_TYPE_AT:
    case BC_AGENT_PAGE_TYPE_AT_SUBMIT:
    case BC_AGENT_PAGE_DRAG:
      AtPoint();
      return;
    case kFill:
      FillField();
      return;
    case BC_AGENT_PAGE_SIGN_IN:
      SignIn();
      return;
  }
  Fail("There's no such action.");
}

void AgentPage::AfterLoad(base::OnceClosure then) {
  if (!GetWebContents().IsLoading()) {
    std::move(then).Run();
    return;
  }
  loaded_ = std::move(then);
  wait_.Start(FROM_HERE, kLoadTimeout,
              base::BindOnce(&AgentPage::DidStopLoading, base::Unretained(this)));
}

void AgentPage::Ready(bool enabled, Then then) {
  job_->deadline = base::TimeTicks::Now() + kBusy;
  Look(enabled, std::nullopt, 0, std::move(then));
}

void AgentPage::Look(bool enabled, std::optional<gfx::RectF> last, int still, Then then) {
  const int64_t element = job_->element;
  Send("Accessibility.getPartialAXTree",
       base::DictValue().Set("backendNodeId", NodeOfElement(element)).Set("fetchRelatives", false),
       base::BindOnce(
           [](base::WeakPtr<AgentPage> page, bool enabled, std::optional<gfx::RectF> last,
              int still, Then then, const base::DictValue* result) {
             if (!page || !page->job_) {
               return;
             }
             const base::ListValue* nodes = result ? result->FindList("nodes") : nullptr;
             if (!nodes || nodes->empty()) {
               page->Fail("The element isn't on the page any more. Take a new snapshot.");
               return;
             }
             const bool disabled = enabled && IsDisabled(nodes->front());
             page->Center(base::BindOnce(
                 [](base::WeakPtr<AgentPage> page, bool enabled, bool disabled,
                    std::optional<gfx::RectF> last, int still, Then then,
                    std::optional<gfx::RectF> box) {
                   if (!page || !page->job_) {
                     return;
                   }
                   still = box && box == last ? still + 1 : 0;
                   if (still >= 2 && !disabled) {
                     std::move(then).Run(box);
                     return;
                   }
                   if (base::TimeTicks::Now() >= page->job_->deadline) {
                     if (disabled) {
                       page->Fail(
                           "The element is still disabled after 5 s: the page may want something "
                           "else first. Take a new snapshot.");
                       return;
                     }
                     std::move(then).Run(box);
                     return;
                   }
                   page->wait_.Start(FROM_HERE, kFrame,
                                     base::BindOnce(&AgentPage::Look, page, enabled, box, still,
                                                    std::move(then)));
                 },
                 page, enabled, disabled, last, still, std::move(then)));
           },
           weak_factory_.GetWeakPtr(), enabled, last, still, std::move(then)),
       SlotOfElement(element));
}

void AgentPage::Listen(base::OnceClosure then) {
  job_->deadline = base::TimeTicks::Now() + kBusy;
  last_request_ = base::TimeTicks::Now();
  listening_ = true;
  for (size_t slot = 1; slot < targets_.size(); ++slot) {
    if (!targets_[slot].session.empty()) {
      Send("Network.enable", Hearing(), base::DoNothing(), static_cast<int>(slot));
    }
  }
  Send("Network.enable", Hearing(),
       base::BindOnce(
           [](base::WeakPtr<AgentPage> page, base::OnceClosure then, const base::DictValue*) {
             if (!page) {
               return;
             }
             page->Logged(base::BindOnce(
                 [](base::WeakPtr<AgentPage> page, base::OnceClosure then) {
                   if (!page) {
                     return;
                   }
                   page->keys_refused_ = false;
                   std::move(then).Run();
                 },
                 page, std::move(then)));
           },
           weak_factory_.GetWeakPtr(), std::move(then)));
}

void AgentPage::Log(int slot, base::OnceClosure then) {
  Send("Log.enable", base::DictValue(),
       base::BindOnce(
           [](base::WeakPtr<AgentPage> page, int slot, std::string session,
              base::OnceClosure then, const base::DictValue* enabled) {
             if (!page) {
               return;
             }
             if (enabled && static_cast<size_t>(slot) < page->targets_.size() &&
                 page->targets_[slot].session == session) {
               page->targets_[slot].logging = true;
             }
             std::move(then).Run();
           },
           weak_factory_.GetWeakPtr(), slot,
           static_cast<size_t>(slot) < targets_.size() ? targets_[slot].session : std::string(),
           std::move(then)),
       slot);
}

void AgentPage::Logged(base::OnceClosure then) {
  std::vector<int> slots = {0};
  for (size_t slot = 1; slot < targets_.size(); ++slot) {
    if (!targets_[slot].session.empty()) {
      slots.push_back(static_cast<int>(slot));
    }
  }
  base::RepeatingClosure each = base::BarrierClosure(slots.size(), std::move(then));
  for (int slot : slots) {
    Log(slot, each);
  }
}

void AgentPage::Unlisten() {
  if (!listening_) {
    return;
  }
  listening_ = false;
  settling_ = false;
  requests_.clear();
  streams_.clear();
  if (!client_.attached()) {
    return;
  }
  for (size_t slot = 0; slot < targets_.size(); ++slot) {
    if (slot == 0 || !targets_[slot].session.empty()) {
      Send("Network.disable", base::DictValue(), base::DoNothing(), static_cast<int>(slot));
    }
  }
}

void AgentPage::Heard(const std::string& session,
                      const std::string& method,
                      const base::DictValue& event) {
  const std::string* id = event.FindString("requestId");
  if (!id) {
    return;
  }
  const std::string request = session + " " + *id;
  if (method == "Network.requestWillBeSent") {
    const std::string* type = event.FindString("type");
    (type && *type == "EventSource" ? streams_ : requests_).insert(request);
  } else if (method == "Network.loadingFinished" || method == "Network.loadingFailed") {
    requests_.erase(request);
  } else if (method != "Network.responseReceived") {
    return;
  }
  if (streams_.contains(request)) {
    return;
  }
  last_request_ = base::TimeTicks::Now();
  if (settling_) {
    Quiet();
  }
}

void AgentPage::Settle() {
  settling_ = true;
  last_request_ = base::TimeTicks::Now();
  Quiet();
}

void AgentPage::Quiet() {
  const base::TimeTicks now = base::TimeTicks::Now();
  base::TimeTicks next = job_->deadline;
  if (now >= next) {
    settling_ = false;
    if (GetWebContents().IsLoading()) {
      job_->busy = true;
    } else {
      job_->requests = true;
    }
    Still({});
    return;
  }
  if (!GetWebContents().IsLoading() && requests_.empty()) {
    if (now >= last_request_ + kQuiet) {
      settling_ = false;
      Still({});
      return;
    }
    next = std::min(next, last_request_ + kQuiet);
  }
  wait_.Start(FROM_HERE, next - now, base::BindOnce(&AgentPage::Quiet, base::Unretained(this)));
}

void AgentPage::Still(std::vector<base::ListValue> last) {
  if (job_->sign_in && !job_->sign_in->fields.empty()) {
    const uint64_t request = job_->request;
    EmptySignIn(job_->sign_in->document, std::exchange(job_->sign_in->fields, {}),
                base::BindOnce(
                    [](base::WeakPtr<AgentPage> page, uint64_t request,
                       std::vector<base::ListValue> last, bool left) {
                      if (!page || !page->job_ || page->job_->request != request) {
                        return;
                      }
                      if (left) {
                        page->FailSignIn();
                        return;
                      }
                      page->Still(std::move(last));
                    },
                    weak_factory_.GetWeakPtr(), request, std::move(last)));
    return;
  }
  if (!IsWebPage()) {
    Fail("The tab's page isn't an http or https page, the only pages agents may use.",
         BC_AGENT_FAILURE_NOT_WEB_PAGE);
    return;
  }
  const uint64_t request = job_->request;
  ReadTrees(
      request, Frames(),
      base::BindOnce(
          [](base::WeakPtr<AgentPage> page, uint64_t request, std::vector<base::ListValue> last,
             std::vector<Frame> frames, std::optional<std::vector<base::ListValue>> trees) {
            if (!page || !page->job_ || page->job_->request != request) {
              return;
            }
            if (!trees) {
              page->Fail("The page's tree couldn't be read.");
              return;
            }
            const bool same = *trees == last;
            const bool splash = IsSplash(*trees);
            const bool early = base::TimeTicks::Now() < page->job_->deadline;
            if ((!same && (last.empty() || early)) || (splash && early)) {
              page->wait_.Start(FROM_HERE, same ? kSplashLook : kFrame,
                                base::BindOnce(&AgentPage::Still, page, std::move(*trees)));
              return;
            }
            page->job_->busy |= !same || splash;
            page->Read(std::move(frames), std::move(*trees));
          },
          weak_factory_.GetWeakPtr(), request, std::move(last)));
}

void AgentPage::ReadTrees(uint64_t request, std::vector<Frame> frames, TreesRead then) {
  using Tree = std::pair<size_t, std::optional<base::ListValue>>;
  std::vector<std::pair<std::string, int>> asked;
  for (const Frame& frame : frames) {
    asked.emplace_back(asked.empty() ? std::string() : frame.id, frame.slot);
  }
  const auto read = base::BarrierCallback<Tree>(
      asked.size(),
      base::BindOnce(
          [](base::WeakPtr<AgentPage> page, uint64_t request, std::vector<Frame> frames,
             TreesRead then, std::vector<Tree> read) {
            if (!page || !page->job_ || page->job_->request != request) {
              return;
            }
            std::ranges::sort(read, std::ranges::less(), &Tree::first);
            if (!read.front().second) {
              std::move(then).Run(std::move(frames), std::nullopt);
              return;
            }
            std::vector<base::ListValue> trees;
            for (Tree& tree : read) {
              trees.push_back(std::move(tree.second).value_or(base::ListValue()));
            }
            std::move(then).Run(std::move(frames), std::move(trees));
          },
          weak_factory_.GetWeakPtr(), request, std::move(frames), std::move(then)));
  for (size_t next = 0; next < asked.size(); ++next) {
    base::DictValue params;
    if (next) {
      params.Set("frameId", asked[next].first);
    }
    Send("Accessibility.getFullAXTree", std::move(params),
         base::BindOnce(
             [](base::RepeatingCallback<void(Tree)> read, size_t next,
                const base::DictValue* result) {
               const base::ListValue* nodes = result ? result->FindList("nodes") : nullptr;
               read.Run({next, nodes ? std::optional<base::ListValue>(nodes->Clone())
                                     : std::nullopt});
             },
             read, next),
         asked[next].second);
  }
}

void AgentPage::Click() {
  CheckShut(base::BindOnce(&AgentPage::Press, weak_factory_.GetWeakPtr(), false));
}

void AgentPage::CheckShut(base::OnceClosure then) {
  const bool window = RefusesPagePopup(&GetWebContents(), /*system_menu=*/false,
                                       /*users_press=*/false);
  const bool system_menu = RefusesPagePopup(&GetWebContents(), /*system_menu=*/true,
                                            /*users_press=*/false);
  if ((!window && !system_menu) || !job_->element) {
    std::move(then).Run();
    return;
  }
  Send("DOM.describeNode", base::DictValue().Set("backendNodeId", NodeOfElement(job_->element)),
       base::BindOnce(
           [](base::WeakPtr<AgentPage> page, bool window, bool system_menu,
              base::OnceClosure then, const base::DictValue* described) {
             if (!page || !page->job_) {
               return;
             }
             if (const base::DictValue* node = described ? described->FindDict("node") : nullptr) {
               const std::string* tag = node->FindString("nodeName");
               const std::optional<std::string> type = AttributeOf(*node, "type");
               const std::optional<std::string> size = AttributeOf(*node, "size");
               using agent_permission_rule::ShutField;
               const ShutField field = agent_permission_rule::ShutFieldOf(
                   {.tag = tag ? *tag : std::string_view(),
                    .type = type ? *type : std::string_view(),
                    .multiple = AttributeOf(*node, "multiple").has_value(),
                    .size = size ? *size : std::string_view()});
               const bool refused = field == ShutField::kSelect ? system_menu : window;
               page->job_->shut = refused ? field : ShutField::kNone;
             }
             std::move(then).Run();
           },
           weak_factory_.GetWeakPtr(), window, system_menu, std::move(then)),
       SlotOfElement(job_->element));
}

void AgentPage::Press(bool focused) {
  Ready(true,
        base::BindOnce(
            [](base::WeakPtr<AgentPage> page, bool focused, std::optional<gfx::RectF> ready) {
              if (!page) {
                return;
              }
              if (!ready) {
                page->Fail(
                    "The element isn't on the page any more, or is hidden. Take a new snapshot.");
                return;
              }
              page->Send(
                  "Page.getLayoutMetrics", base::DictValue(),
                  base::BindOnce(
                      [](base::WeakPtr<AgentPage> page, bool focused, gfx::RectF ready,
                         const base::DictValue* metrics) {
                        if (!page || !page->job_) {
                          return;
                        }
                        const base::DictValue* viewport =
                            metrics ? metrics->FindDict("cssLayoutViewport") : nullptr;
                        const gfx::RectF view(
                            static_cast<float>(
                                viewport ? viewport->FindDouble("clientWidth").value_or(0) : 0),
                            static_cast<float>(
                                viewport ? viewport->FindDouble("clientHeight").value_or(0) : 0));
                        if (view.IsEmpty() || view.Contains(ready.CenterPoint())) {
                          page->PressInView();
                          return;
                        }
                        if (focused) {
                          page->Fail(
                              "The element stays outside the page even with focus, where a "
                              "click can't reach it. Take a new snapshot.");
                          return;
                        }
                        const int64_t element = page->job_->element;
                        page->Send(
                            "DOM.focus",
                            base::DictValue().Set("backendNodeId", NodeOfElement(element)),
                            base::BindOnce(
                                [](base::WeakPtr<AgentPage> page, const base::DictValue* done) {
                                  if (!page) {
                                    return;
                                  }
                                  if (!done) {
                                    page->Fail(
                                        "The element is outside the page, where a click can't "
                                        "reach it, and can't take focus to come into view.");
                                    return;
                                  }
                                  page->Press(true);
                                },
                                page),
                            SlotOfElement(element));
                      },
                      page, focused, *ready));
            },
            weak_factory_.GetWeakPtr(), focused));
}

void AgentPage::PressInView() {
  const int slot = SlotOfElement(job_->element);
  Locate(base::BindOnce(
      [](base::WeakPtr<AgentPage> page, int slot, std::optional<gfx::RectF> box) {
        if (!page) {
          return;
        }
        if (!box) {
          page->Fail("The element isn't on the page any more, or is hidden. Take a new snapshot.");
          return;
        }
        page->Offset(
            slot, *box,
            base::BindOnce(
                [](base::WeakPtr<AgentPage> page, int slot, gfx::PointF at,
                   std::optional<gfx::RectF> shown) {
                  if (!page) {
                    return;
                  }
                  if (!shown) {
                    page->Fail(
                        "The element isn't on the page any more, or is hidden. Take a "
                        "new snapshot.");
                    return;
                  }
                  page->Point(*shown);
                  page->Covered(
                      shown->CenterPoint(),
                      base::BindOnce(
                          [](base::WeakPtr<AgentPage> page, int slot, gfx::PointF at,
                             bool covered) {
                            if (!page || !page->job_) {
                              return;
                            }
                            if (covered) {
                              page->RefuseExtension(kExtensionCovers);
                              return;
                            }
                            page->Listen(
                                base::BindOnce(&AgentPage::ClickAt, page, slot, at, size_t{0}));
                          },
                          page, slot, at));
                },
                page, slot, box->CenterPoint()));
      },
      weak_factory_.GetWeakPtr(), slot));
}

void AgentPage::Choose(const base::ListValue& nodes, const std::vector<std::string>& frames) {
  const std::string want = OneSpaced(job_->text);
  if (want.empty()) {
    Fail("Choosing needs an element and an option.");
    return;
  }
  std::map<std::string, const base::DictValue*> by_id;
  std::map<int64_t, std::string> of_element;
  for (const base::Value& node : nodes) {
    const base::DictValue* dict = node.GetIfDict();
    const std::string* id = dict ? dict->FindString("nodeId") : nullptr;
    if (!id) {
      continue;
    }
    by_id[*id] = dict;
    const std::optional<int64_t> element = ElementOf(*dict);
    if (element && !dict->FindBool("ignored").value_or(false)) {
      of_element.emplace(*element, *id);
    }
  }
  const auto field = of_element.find(field_);
  if (field == of_element.end()) {
    Fail("The element isn't on the page any more, or is hidden. Take a new snapshot.");
    return;
  }
  struct Option {
    const base::DictValue* node;
    bool native;
  };
  std::vector<Option> options;
  std::set<std::string> walked;
  const auto walk = [&](const std::string& root) {
    std::vector<std::pair<std::string, bool>> steps = {{root, false}};
    while (!steps.empty()) {
      auto [id, native] = std::move(steps.back());
      steps.pop_back();
      const auto found = by_id.find(id);
      if (found == by_id.end() || !walked.insert(id).second) {
        continue;
      }
      const base::DictValue& node = *found->second;
      native = native || IsRole(node, "MenuListPopup");
      if (IsRole(node, "option") && (native || !node.FindBool("ignored").value_or(false))) {
        options.push_back({&node, native});
      }
      if (const base::ListValue* children = node.FindList("childIds")) {
        for (const base::Value& child : base::Reversed(*children)) {
          if (const std::string* each = child.GetIfString()) {
            steps.emplace_back(*each, native);
          }
        }
      }
    }
  };
  walk(field->second);
  if (const base::ListValue* properties = by_id[field->second]->FindList("properties")) {
    for (const base::Value& property : *properties) {
      const base::DictValue* dict = property.GetIfDict();
      const std::string* name = dict ? dict->FindString("name") : nullptr;
      const base::ListValue* related =
          name && *name == "controls" ? dict->FindListByDottedPath("value.relatedNodes") : nullptr;
      if (!related) {
        continue;
      }
      for (const base::Value& each : *related) {
        const std::optional<int> node =
            each.is_dict() ? each.GetDict().FindInt("backendDOMNodeId") : std::nullopt;
        const auto controlled =
            node ? of_element.find(ElementId(SlotOfElement(field_), *node)) : of_element.end();
        if (controlled != of_element.end()) {
          walk(controlled->second);
        }
      }
    }
  }
  const auto each_shown = [&nodes](auto then) {
    for (const base::Value& node : nodes) {
      const base::DictValue* dict = node.GetIfDict();
      const std::string* id = dict ? dict->FindString("nodeId") : nullptr;
      const std::optional<int64_t> element = dict ? ElementOf(*dict) : std::nullopt;
      if (id && element && IsRole(*dict, "option") && !dict->FindBool("ignored").value_or(false)) {
        then(*id, *dict, *element);
      }
    }
  };
  if (choosing_ == Choosing::kOpened) {
    each_shown([&](const std::string& id, const base::DictValue& node, int64_t element) {
      if (!shown_.contains(element) && walked.insert(id).second) {
        options.push_back({&node, false});
      }
    });
  }
  if (options.empty()) {
    if (choosing_ == Choosing::kOpened) {
      Fail("Clicking the element showed no options. Take a new snapshot to see what it did.");
      return;
    }
    each_shown([this](const std::string&, const base::DictValue&, int64_t element) {
      shown_.insert(element);
    });
    choosing_ = Choosing::kOpened;
    Click();
    return;
  }
  std::vector<const Option*> exact;
  std::vector<const Option*> folded;
  for (const Option& option : options) {
    const std::string name = NameOf(*option.node);
    if (name == want) {
      exact.push_back(&option);
    } else if (Folded(name) == Folded(want)) {
      folded.push_back(&option);
    }
  }
  const std::vector<const Option*>& matches = exact.empty() ? folded : exact;
  if (matches.size() != 1) {
    constexpr size_t kListed = 50;
    std::string why = matches.empty() ? "There's no option “" + job_->text + "” there."
                                      : "Several options are named “" + job_->text + "”.";
    why += " Its options are ";
    for (size_t each = 0; each < options.size() && each < kListed; ++each) {
      std::string name;
      base::TruncateUTF8ToByteSize(NameOf(*options[each].node), 80, &name);
      why += (each ? ", “" : "“") + name + "”";
    }
    if (options.size() > kListed) {
      why += " and " + base::NumberToString(options.size() - kListed) + " more";
    }
    why += ".";
    if (choosing_ == Choosing::kOpened) {
      why += " Clicking the element showed them, so they may still be open.";
    }
    Fail(std::move(why), matches.empty() ? BC_AGENT_FAILURE_NO_OPTION : BC_AGENT_FAILURE_NONE);
    return;
  }
  const Option& option = *matches.front();
  if (Has(*option.node, "disabled")) {
    Fail("The option “" + job_->text + "” is disabled.");
    return;
  }
  chosen_ = ElementOf(*option.node).value_or(0);
  chosen_name_ = NameOf(*option.node);
  choosing_ = Choosing::kChosen;
  if (option.native) {
    const std::string* id = option.node->FindString("nodeId");
    const size_t colon = id ? id->find(':') : std::string::npos;
    size_t frame = 0;
    if (colon != std::string::npos && !base::StringToSizeT(id->substr(0, colon), &frame)) {
      frame = frames.size();
    }
    ChooseNative(frames, frame, *option.node);
    return;
  }
  if (!chosen_) {
    Fail("The option “" + job_->text + "” can't be clicked. Take a new snapshot.");
    return;
  }
  job_->element = chosen_;
  Click();
}

void AgentPage::ChooseNative(const std::vector<std::string>& frames,
                             size_t frame,
                             const base::DictValue& option) {
  if (Has(option, "selected")) {
    Settle();
    return;
  }
  content::RenderFrameHost* host = nullptr;
  if (frame == 0) {
    host = GetWebContents().GetPrimaryMainFrame();
  } else if (frame < frames.size()) {
    GetWebContents().GetPrimaryMainFrame()->ForEachRenderFrameHost(
        [&host, &id = frames[frame]](content::RenderFrameHost* each) {
          if (each->GetDevToolsFrameToken().ToString() == id) {
            host = each;
          }
        });
  }
  const std::string* id = option.FindString("nodeId");
  const size_t colon = id ? id->rfind(':') : std::string::npos;
  int node = 0;
  if (!host || !IsWebFrame(host) || !id ||
      !base::StringToInt(colon == std::string::npos ? *id : id->substr(colon + 1), &node)) {
    Fail("The element isn't on the page any more. Take a new snapshot.");
    return;
  }
  if (!accessibility_) {
    accessibility_ =
        content::BrowserAccessibilityState::GetInstance()->CreateScopedModeForWebContents(
            &GetWebContents(), ui::AXMode::kWebContents);
  }
  if (!GetWebContents().GetAccessibilityMode().has_mode(ui::AXMode::kWebContents)) {
    Fail("This browser's engine can't choose in a select in a tab that isn't shown.");
    return;
  }
  ui::AXActionData action;
  action.action = ax::mojom::Action::kDoDefault;
  action.target_tree_id = host->GetAXTreeID();
  action.target_node_id = node;
  if (job_) {
    job_->sent = true;
  }
  host->AccessibilityPerformAction(action);
  Settle();
}

bool AgentPage::Shows(const base::ListValue& nodes) {
  const std::u16string chosen = Folded(chosen_name_);
  for (const base::Value& node : nodes) {
    const base::DictValue* dict = node.GetIfDict();
    const std::optional<int64_t> element = dict ? ElementOf(*dict) : std::nullopt;
    if (!element || chosen.empty()) {
      continue;
    }
    if (*element == chosen_ && Has(*dict, "selected")) {
      return true;
    }
    if (*element != field_) {
      continue;
    }
    const std::string* value = dict->FindStringByDottedPath("value.value");
    const std::string held = value ? OneSpaced(*value) : std::string();
    if (Folded(held) == chosen || Folded(NameOf(*dict)) == chosen) {
      return true;
    }
  }
  return false;
}

void AgentPage::EndChoosing() {
  choosing_ = Choosing::kNo;
  shown_.clear();
  field_ = 0;
  chosen_ = 0;
  chosen_name_.clear();
  shows_ = false;
  accessibility_.reset();
}

void AgentPage::ClickAt(int slot, gfx::PointF at, size_t step) {
  static constexpr const char* kSteps[] = {"mouseMoved", "mousePressed", "mouseReleased"};
  if (step == std::size(kSteps)) {
    Settle();
    return;
  }
  if (job_ && step == 1 && choosing_ != Choosing::kOpened) {
    job_->sent = true;
  }
  Mouse(kSteps[step], at, slot,
        base::BindOnce(&AgentPage::ClickAt, weak_factory_.GetWeakPtr(), slot, at, step + 1));
}

void AgentPage::Mouse(const char* type,
                      gfx::PointF at,
                      int slot,
                      base::OnceClosure then,
                      bool held) {
  base::DictValue params = base::DictValue()
                               .Set("type", type)
                               .Set("x", static_cast<double>(at.x()))
                               .Set("y", static_cast<double>(at.y()));
  if (std::string_view(type) != "mouseMoved") {
    params.Set("button", "left");
    params.Set("clickCount", 1);
  }
  if (held) {
    params.Set("button", "left");
    params.Set("buttons", 1);
  }
  Send("Input.dispatchMouseEvent", std::move(params),
       base::BindOnce(
           [](base::WeakPtr<AgentPage> page, base::OnceClosure then, const base::DictValue* done) {
             if (!page) {
               return;
             }
             if (!done) {
               page->Fail("The page didn't take the click.");
               return;
             }
             std::move(then).Run();
           },
           weak_factory_.GetWeakPtr(), std::move(then)),
       slot);
}

void AgentPage::Type(bool submit) {
  const int64_t element = job_->element;
  Send("DOM.describeNode", base::DictValue().Set("backendNodeId", NodeOfElement(element)),
       base::BindOnce(
           [](base::WeakPtr<AgentPage> page, int64_t element, bool submit,
              const base::DictValue* described) {
             if (!page) {
               return;
             }
             const base::DictValue* node = described ? described->FindDict("node") : nullptr;
             if (!node) {
               page->Fail("The element isn't on the page any more. Take a new snapshot.");
               return;
             }
             const bool password = IsPassword(*node);
             if (CdpTakesText(*node)) {
               page->TypeField(element, password, submit);
               return;
             }
             page->Send(
                 "Accessibility.getPartialAXTree",
                 base::DictValue()
                     .Set("backendNodeId", NodeOfElement(element))
                     .Set("fetchRelatives", false),
                 base::BindOnce(
                     [](base::WeakPtr<AgentPage> page, int64_t element, bool password,
                        bool submit, const base::DictValue* tree) {
                       if (!page) {
                         return;
                       }
                       const base::ListValue* nodes = tree ? tree->FindList("nodes") : nullptr;
                       const base::DictValue* target =
                           nodes && !nodes->empty() ? nodes->front().GetIfDict() : nullptr;
                       if (target && IsRole(*target, "combobox")) {
                         page->TypeInCombobox(password, submit);
                       } else {
                         page->TypeField(element, password, submit);
                       }
                     },
                     page, element, password, submit),
                 SlotOfElement(element));
           },
           weak_factory_.GetWeakPtr(), element, submit),
       SlotOfElement(element));
}

void AgentPage::TypeInCombobox(bool password, bool submit) {
  const int64_t element = job_->element;
  Send("DOM.describeNode",
       base::DictValue()
           .Set("backendNodeId", NodeOfElement(element))
           .Set("depth", kComboboxDepth)
           .Set("pierce", true),
       base::BindOnce(
           [](base::WeakPtr<AgentPage> page, int64_t element, bool password, bool submit,
              const base::DictValue* described) {
             if (!page) {
               return;
             }
             const base::DictValue* node = described ? described->FindDict("node") : nullptr;
             std::vector<std::pair<int64_t, bool>> fields;
             for (const base::DictValue* field :
                  node ? CdpTypingFieldsInside(*node) : std::vector<const base::DictValue*>()) {
               if (const std::optional<int> backend = field->FindInt("backendNodeId")) {
                 fields.emplace_back(ElementId(SlotOfElement(element), *backend),
                                     IsPassword(*field));
               }
             }
             fields.emplace_back(element, password);
             page->TryField(std::move(fields), 0, submit);
           },
           weak_factory_.GetWeakPtr(), element, password, submit),
       SlotOfElement(element));
}

void AgentPage::TryField(std::vector<std::pair<int64_t, bool>> fields, size_t next, bool submit) {
  const auto [field, password] = fields[next];
  if (next + 1 == fields.size()) {
    TypeField(field, password, submit);
    return;
  }
  Send("Accessibility.getPartialAXTree",
       base::DictValue().Set("backendNodeId", NodeOfElement(field)).Set("fetchRelatives", false),
       base::BindOnce(
           [](base::WeakPtr<AgentPage> page, std::vector<std::pair<int64_t, bool>> fields,
              size_t next, bool submit, const base::DictValue* tree) {
             if (!page) {
               return;
             }
             const base::ListValue* nodes = tree ? tree->FindList("nodes") : nullptr;
             if (nodes && TakesTyping(*nodes)) {
               page->TypeField(fields[next].first, fields[next].second, submit);
               return;
             }
             page->TryField(std::move(fields), next + 1, submit);
           },
           weak_factory_.GetWeakPtr(), std::move(fields), next, submit),
       SlotOfElement(field));
}

void AgentPage::TypeField(int64_t field, bool password, bool submit) {
  if (password) {
    FailPassword();
    return;
  }
  if (content::RenderWidgetHostView* view = GetWebContents().GetRenderWidgetHostView()) {
    view->GetRenderWidgetHost()->Focus();
  }
  job_->named = job_->element;
  job_->element = field;
  Ready(true, base::BindOnce(
                  [](base::WeakPtr<AgentPage> page, int64_t field, bool submit,
                     std::optional<gfx::RectF> box) {
                    if (!page) {
                      return;
                    }
                    if (box) {
                      page->Point(*box);
                    }
                    page->Listen(base::BindOnce(&AgentPage::Focus, page, field, submit));
                  },
                  weak_factory_.GetWeakPtr(), field, submit));
}

void AgentPage::FailPassword() {
  Fail("Password fields are off limits to agents: signing in is the user's to do.",
       BC_AGENT_FAILURE_PASSWORD_FIELD);
}

void AgentPage::Focus(int64_t element, bool submit) {
  Send("DOM.focus", base::DictValue().Set("backendNodeId", NodeOfElement(element)),
       base::BindOnce(
           [](base::WeakPtr<AgentPage> page, int64_t element, bool submit,
              const base::DictValue* focused) {
             if (!page) {
               return;
             }
             if (!focused) {
               page->Fail("The element can't take typing. Take a new snapshot.");
               return;
             }
             page->CheckField(element,
                              base::BindOnce(&AgentPage::FieldFocused, page, element, submit));
           },
           weak_factory_.GetWeakPtr(), element, submit),
       SlotOfElement(element));
}

void AgentPage::FieldFocused(int64_t element, bool submit, const base::DictValue& field) {
  if (!job_) {
    return;
  }
  if (FocusesASegment(field)) {
    TypeDate(element, submit);
    return;
  }
  HasKeyboard({element}, base::BindOnce(&AgentPage::TypeText, weak_factory_.GetWeakPtr(), element,
                                        FieldKeys(job_->text, IsInput(field)), submit));
}

void AgentPage::CheckField(int64_t element,
                           base::OnceCallback<void(const base::DictValue&)> then) {
  Send("DOM.describeNode", base::DictValue().Set("backendNodeId", NodeOfElement(element)),
       base::BindOnce(
           [](base::WeakPtr<AgentPage> page, base::OnceCallback<void(const base::DictValue&)> then,
              const base::DictValue* described) {
             if (!page) {
               return;
             }
             const base::DictValue* node = described ? described->FindDict("node") : nullptr;
             if (!node) {
               page->Fail("The element isn't on the page any more. Take a new snapshot.");
               return;
             }
             if (IsPassword(*node)) {
               page->FailPassword();
               return;
             }
             std::move(then).Run(*node);
           },
           weak_factory_.GetWeakPtr(), std::move(then)),
       SlotOfElement(element));
}

void AgentPage::HasKeyboard(std::vector<int64_t> holders, base::OnceClosure then, size_t at) {
  const int64_t holder = holders[at];
  Send("Accessibility.getPartialAXTree",
       base::DictValue().Set("backendNodeId", NodeOfElement(holder)).Set("fetchRelatives", false),
       base::BindOnce(
           [](base::WeakPtr<AgentPage> page, std::vector<int64_t> holders, base::OnceClosure then,
              size_t at, const base::DictValue* tree) {
             if (!page) {
               return;
             }
             if (page->keys_refused_) {
               page->Fail(kKeyboardMoved);
               return;
             }
             const base::ListValue* nodes = tree ? tree->FindList("nodes") : nullptr;
             if (nodes && FromExtension(*nodes)) {
               page->RefuseExtension(kExtensionKeyboard);
               return;
             }
             const base::DictValue* node =
                 nodes && !nodes->empty() ? nodes->front().GetIfDict() : nullptr;
             if (!node || !Has(*node, "focused")) {
               if (at + 1 < holders.size()) {
                 page->HasKeyboard(std::move(holders), std::move(then), at + 1);
               } else {
                 page->Fail(kKeyboardMoved);
               }
               return;
             }
             if (Has(*node, "wasPassword")) {
               page->FailPassword();
               return;
             }
             if (page->KeysInExtension()) {
               page->RefuseExtension(kExtensionKeyboard);
               return;
             }
             std::move(then).Run();
           },
           weak_factory_.GetWeakPtr(), std::move(holders), std::move(then), at),
       SlotOfElement(holder));
}

void AgentPage::TypeText(int64_t field, std::vector<base::DictValue> keys, bool submit) {
  std::vector<base::DictValue> typed = SelectAllKeys();
  std::ranges::move(keys, std::back_inserter(typed));
  SendKeys({field}, std::move(typed), 0,
           base::BindOnce(&AgentPage::Typed, weak_factory_.GetWeakPtr(), submit));
}

void AgentPage::SendKeys(std::vector<int64_t> holders,
                         std::vector<base::DictValue> keys,
                         size_t next,
                         base::OnceClosure then) {
  if (next == keys.size()) {
    std::move(then).Run();
    return;
  }
  size_t last = next;
  while (last + 1 < keys.size()) {
    const std::string* type = keys[last].FindString("type");
    if (type && (*type == "keyUp" || *type == "char")) {
      break;
    }
    ++last;
  }
  for (; next < last; ++next) {
    Send("Input.dispatchKeyEvent", std::move(keys[next]), base::DoNothing());
  }
  base::DictValue key = std::move(keys[last]);
  Send("Input.dispatchKeyEvent", std::move(key),
       base::BindOnce(
           [](base::WeakPtr<AgentPage> page, std::vector<int64_t> holders,
              std::vector<base::DictValue> keys, size_t next, base::OnceClosure then,
              const base::DictValue* typed) {
             if (!page) {
               return;
             }
             if (!typed) {
               page->Fail("The page didn't take the text.");
               return;
             }
             std::vector<int64_t> checked = holders;
             page->Logged(base::BindOnce(
                 &AgentPage::HasKeyboard, page, std::move(checked),
                 base::BindOnce(&AgentPage::SendKeys, page, std::move(holders), std::move(keys),
                                next, std::move(then)),
                 size_t{0}));
           },
           weak_factory_.GetWeakPtr(), std::move(holders), std::move(keys), last + 1,
           std::move(then)));
}

void AgentPage::Typed(bool submit) {
  if (submit) {
    PressKey("Enter", base::BindOnce(&AgentPage::Settle, weak_factory_.GetWeakPtr()));
  } else {
    Settle();
  }
}

void AgentPage::TypeDate(int64_t element, bool submit) {
  Send("DOM.describeNode",
       base::DictValue()
           .Set("backendNodeId", NodeOfElement(element))
           .Set("depth", 8)
           .Set("pierce", true),
       base::BindOnce(
           [](base::WeakPtr<AgentPage> page, int64_t element, bool submit,
              const base::DictValue* described) {
             if (!page || !page->job_) {
               return;
             }
             const base::DictValue* node = described ? described->FindDict("node") : nullptr;
             if (!node) {
               page->Fail("The element isn't on the page any more. Take a new snapshot.");
               return;
             }
             if (IsPassword(*node)) {
               page->FailPassword();
               return;
             }
             auto segments = std::make_unique<Segments>();
             segments->field = element;
             segments->submit = submit;
             std::vector<std::string> names;
             std::vector<const base::DictValue*> steps = {node};
             while (!steps.empty()) {
               const base::DictValue* each = steps.back();
               steps.pop_back();
               const std::string pseudo = CdpAttribute(*each, "pseudo").value_or(std::string());
               const std::optional<int> id = each->FindInt("backendNodeId");
               if (pseudo.starts_with("-webkit-datetime-edit-") && pseudo.ends_with("-field") &&
                   id) {
                 names.push_back(pseudo);
                 segments->ids.push_back(ElementId(SlotOfElement(element), *id));
               }
               std::vector<const base::DictValue*> inside;
               for (const char* key : {"shadowRoots", "children"}) {
                 if (const base::ListValue* list = each->FindList(key)) {
                   for (const base::Value& child : *list) {
                     if (const base::DictValue* dict = child.GetIfDict()) {
                       inside.push_back(dict);
                     }
                   }
                 }
               }
               steps.insert(steps.end(), inside.rbegin(), inside.rend());
             }
             const std::string& text = page->job_->text;
             if (segments->ids.empty()) {
               page->HasKeyboard({element}, base::BindOnce(&AgentPage::TypeText, page, element,
                                                           FieldKeys(text, true), submit));
               return;
             }
             std::optional<std::vector<std::vector<base::DictValue>>> keys = DateFieldKeys(
                 base::ToLowerASCII(AttributeOf(*node, "type").value_or(std::string())), text,
                 names);
             segments->holders = segments->ids;
             segments->holders.push_back(element);
             if (keys) {
               segments->keys = std::move(*keys);
             } else {
               segments->ids.resize(1);
               segments->keys.push_back(FieldKeys(text, true));
             }
             page->TypeSegments(std::move(segments));
           },
           weak_factory_.GetWeakPtr(), element, submit),
       SlotOfElement(element));
}

void AgentPage::TypeSegments(std::unique_ptr<Segments> segments) {
  if (segments->next == segments->ids.size()) {
    Typed(segments->submit);
    return;
  }
  const int64_t segment = segments->ids[segments->next];
  Send("DOM.focus", base::DictValue().Set("backendNodeId", NodeOfElement(segment)),
       base::BindOnce(
           [](base::WeakPtr<AgentPage> page, std::unique_ptr<Segments> segments,
              const base::DictValue* focused) {
             if (!page) {
               return;
             }
             if (!focused) {
               page->Fail("The page didn't take the text.");
               return;
             }
             const int64_t field = segments->field;
             page->CheckField(
                 field, base::BindOnce(&AgentPage::SegmentFocused, page, std::move(segments)));
           },
           weak_factory_.GetWeakPtr(), std::move(segments)),
       SlotOfElement(segment));
}

void AgentPage::SegmentFocused(std::unique_ptr<Segments> segments, const base::DictValue& field) {
  if (!FocusesASegment(field)) {
    Fail(kKeyboardMoved);
    return;
  }
  const int64_t segment = segments->ids[segments->next];
  HasKeyboard({segment}, base::BindOnce(&AgentPage::TypeSegment, weak_factory_.GetWeakPtr(),
                                        std::move(segments)));
}

void AgentPage::TypeSegment(std::unique_ptr<Segments> segments) {
  std::vector<base::DictValue> keys;
  if (segments->next == 0) {
    keys = SelectAllKeys();
  }
  std::ranges::move(segments->keys[segments->next], std::back_inserter(keys));
  ++segments->next;
  std::vector<int64_t> holders = segments->holders;
  SendKeys(std::move(holders), std::move(keys), 0,
           base::BindOnce(&AgentPage::TypeSegments, weak_factory_.GetWeakPtr(),
                          std::move(segments)));
}

void AgentPage::PressKey(const std::string& name, base::OnceClosure then) {
  const Key* key = nullptr;
  for (const Key& each : kKeys) {
    if (each.name == name) {
      key = &each;
    }
  }
  if (!key) {
    Fail(
        "There's no such key. Press Enter, Tab, Escape, Backspace, Delete, Space, an arrow, "
        "PageUp, PageDown, Home or End.");
    return;
  }
  if (KeysInExtension()) {
    RefuseExtension(kExtensionKeyboard);
    return;
  }
  HideSuggestions();
  base::DictValue event = base::DictValue()
                              .Set("key", key->name == "Space" ? " " : std::string(key->name))
                              .Set("code", std::string(key->name))
                              .Set("windowsVirtualKeyCode", key->code);
  if (job_) {
    job_->sent = true;
  }
  base::DictValue down = event.Clone().Set("type", key->text.empty() ? "rawKeyDown" : "keyDown");
  if (!key->text.empty()) {
    down.Set("text", std::string(key->text));
  }
  Send("Input.dispatchKeyEvent", std::move(down), base::DoNothing());
  Send("Input.dispatchKeyEvent", event.Clone().Set("type", "keyUp"),
       base::BindOnce(
           [](base::WeakPtr<AgentPage> page, base::OnceClosure then, const base::DictValue*) {
             if (!page) {
               return;
             }
             page->Logged(base::BindOnce(
                 [](base::WeakPtr<AgentPage> page, base::OnceClosure then) {
                   if (!page) {
                     return;
                   }
                   if (page->keys_refused_) {
                     page->FailPassword();
                     return;
                   }
                   std::move(then).Run();
                 },
                 page, std::move(then)));
           },
           weak_factory_.GetWeakPtr(), std::move(then)));
}

void AgentPage::Scroll(bool down) {
  Listen(base::BindOnce(&AgentPage::TurnWheel, weak_factory_.GetWeakPtr(), down));
}

void AgentPage::TurnWheel(bool down) {
  Send("Page.getLayoutMetrics", base::DictValue(),
       base::BindOnce(
           [](base::WeakPtr<AgentPage> page, bool down, const base::DictValue* metrics) {
             if (!page) {
               return;
             }
             const base::DictValue* viewport =
                 metrics ? metrics->FindDict("cssLayoutViewport") : nullptr;
             const double width = viewport ? viewport->FindDouble("clientWidth").value_or(0) : 0;
             const double height = viewport ? viewport->FindDouble("clientHeight").value_or(0) : 0;
             const gfx::RectF view(static_cast<float>(width), static_cast<float>(height));
             if (view.IsEmpty()) {
               page->Fail("The page has no view to scroll.");
               return;
             }
             if (!page->job_->element) {
               page->Wheel(view, down);
               return;
             }
             page->Center(base::BindOnce(
                 [](base::WeakPtr<AgentPage> page, bool down, gfx::RectF view,
                    std::optional<gfx::RectF> box) {
                   if (!page) {
                     return;
                   }
                   const gfx::RectF shown = box ? gfx::IntersectRects(*box, view) : gfx::RectF();
                   if (shown.IsEmpty()) {
                     page->Fail(
                         "The element isn't on the page any more, or is hidden. Take a new "
                         "snapshot.");
                     return;
                   }
                   page->Wheel(shown, down);
                 },
                 page, down, view));
           },
           weak_factory_.GetWeakPtr(), down));
}

void AgentPage::Wheel(const gfx::RectF& area, bool down) {
  const gfx::PointF at = area.CenterPoint();
  Covered(at,
          base::BindOnce(
              [](base::WeakPtr<AgentPage> page, gfx::PointF at, bool down, float height,
                 bool covered) {
                if (!page || !page->job_) {
                  return;
                }
                if (covered) {
                  page->RefuseExtension(kExtensionCovers);
                  return;
                }
                page->TurnWheelAt(at, down, height);
              },
              weak_factory_.GetWeakPtr(), at, down, area.height()));
}

void AgentPage::TurnWheelAt(gfx::PointF at, bool down, float height) {
  wheel_ = std::make_unique<WheelWatch>(GetWebContents());
  Send("Input.dispatchMouseEvent",
       base::DictValue()
           .Set("type", "mouseWheel")
           .Set("x", at.x())
           .Set("y", at.y())
           .Set("deltaX", 0)
           .Set("deltaY", (down ? 0.8 : -0.8) * height),
       base::BindOnce(
           [](base::WeakPtr<AgentPage> page, bool down, const base::DictValue*) {
             if (page) {
               page->wait_.Start(FROM_HERE, kSettle,
                                 base::BindOnce(&AgentPage::Scrolled, page, down));
             }
           },
           weak_factory_.GetWeakPtr(), down));
}

void AgentPage::Scrolled(bool down) {
  const bool moved = wheel_ && wheel_->moved();
  wheel_.reset();
  if (!moved) {
    Fail(down ? "Nothing scrolled: it's as far down as it goes, or nothing there scrolls."
              : "Nothing scrolled: it's as far up as it goes, or nothing there scrolls.");
    return;
  }
  Settle();
}

void AgentPage::ScrollTo() {
  Ready(false,
        base::BindOnce(
            [](base::WeakPtr<AgentPage> page, std::optional<gfx::RectF> box) {
              if (!page) {
                return;
              }
              if (!box) {
                page->Fail(
                    "The element isn't on the page any more, or is hidden. Take a new snapshot.");
                return;
              }
              page->Listen(base::BindOnce(&AgentPage::Settle, page));
            },
            weak_factory_.GetWeakPtr()));
}

void AgentPage::History(bool forward) {
  content::NavigationController& controller = GetWebContents().GetController();
  if (forward ? !controller.CanGoForward() : !controller.CanGoBack()) {
    Fail(forward ? "There's no page to go forward to." : "There's no page to go back to.");
    return;
  }
  content::NavigationEntry* entry = controller.GetEntryAtOffset(forward ? 1 : -1);
  if (entry && !handed::AgentMayGoTo(tab_, entry->GetUniqueID())) {
    Fail(forward ? "There's no page to go forward to." : "There's no page to go back to.");
    return;
  }
  if (!entry || !entry->GetURL().SchemeIsHTTPOrHTTPS()) {
    Fail("That page isn't an http or https page, the only pages agents may open.",
         BC_AGENT_FAILURE_NOT_WEB_PAGE);
    return;
  }
  [[maybe_unused]] auto navigations = forward ? controller.GoForward() : controller.GoBack();
  Settle();
}

void AgentPage::Screenshot() {
  if (!GetWebContents().GetRenderWidgetHostView()) {
    Fail("The page couldn't be pictured.");
    return;
  }
  const uint64_t request = job_->request;
  wait_.Start(FROM_HERE, kLoadTimeout,
              base::BindOnce(
                  [](AgentPage* page, uint64_t request) {
                    if (page->job_ && page->job_->request == request) {
                      page->Fail(base::StrCat(
                          {"The tab didn't draw a picture in ",
                           base::NumberToString(kLoadTimeout.InSeconds()),
                           " s. Try again, or ask the user to bring it to the front."}));
                    }
                  },
                  base::Unretained(this), request));
  Draw(std::nullopt, Hatched::kWithheld,
       base::BindOnce(
           [](base::WeakPtr<AgentPage> page, uint64_t request,
              base::expected<SkBitmap, std::string> picture) {
             if (!page || !page->job_ || page->job_->request != request) {
               return;
             }
             if (!picture.has_value()) {
               page->wait_.Stop();
               page->Fail(std::move(picture.error()));
               return;
             }
             base::ThreadPool::PostTaskAndReplyWithResult(
                 FROM_HERE, {base::TaskPriority::USER_VISIBLE},
                 base::BindOnce(
                     [](const SkBitmap& picture) {
                       std::optional<std::vector<uint8_t>> jpeg =
                           gfx::JPEGCodec::Encode(picture, 75);
                       return jpeg ? base::Base64Encode(*jpeg) : std::string();
                     },
                     std::move(*picture)),
                 base::BindOnce(
                     [](base::WeakPtr<AgentPage> page, uint64_t request, std::string data) {
                       if (!page || !page->job_ || page->job_->request != request) {
                         return;
                       }
                       page->wait_.Stop();
                       if (data.empty()) {
                         page->Fail("The page couldn't be pictured.");
                         return;
                       }
                       page->Answer(std::move(data), false);
                     },
                     page, request));
           },
           weak_factory_.GetWeakPtr(), request));
}

void AgentPage::Picture(content::WebContents& contents,
                        std::optional<gfx::Rect> area,
                        Hatched hatched,
                        Pictured done) {
  CreateForWebContents(&contents);
  AgentPage* page = FromWebContents(&contents);
  done = mojo::WrapCallbackWithDefaultInvokeIfNotRun(
      base::BindPostTaskToCurrentDefault(std::move(done)),
      base::expected<SkBitmap, std::string>(base::unexpected(kNoPicture)));
  ++page->pictures_;
  page->Draw(area, hatched,
             base::BindOnce(
                 [](base::WeakPtr<AgentPage> page, Pictured done,
                    base::expected<SkBitmap, std::string> picture) {
                   if (page && --page->pictures_ == 0 && !page->acted_) {
                     base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
                         FROM_HERE, base::BindOnce(&AgentPage::Rest, page));
                   }
                   std::move(done).Run(std::move(picture));
                 },
                 page->weak_factory_.GetWeakPtr(), std::move(done)));
}

void AgentPage::Draw(std::optional<gfx::Rect> area, Hatched hatched, Pictured done) {
  if (client_.attached()) {
    WithheldBoxes(hatched, base::BindOnce(&AgentPage::Copy, weak_factory_.GetWeakPtr(), area,
                                          hatched, std::move(done)));
    return;
  }
  Send("Target.setAutoAttach", AutoAttaching(),
       base::BindOnce(
           [](base::WeakPtr<AgentPage> page, std::optional<gfx::Rect> area, Hatched hatched,
              Pictured done, const base::DictValue* result) {
             if (!page) {
               return;
             }
             if (!result) {
               std::move(done).Run(base::unexpected(kNoPicture));
               return;
             }
             page->Attach(1,
                          base::BindOnce(&AgentPage::Draw, page, area, hatched, std::move(done)));
           },
           weak_factory_.GetWeakPtr(), area, hatched, std::move(done)),
       0);
}

void AgentPage::Attach(size_t slot, base::OnceClosure then) {
  for (; slot < targets_.size(); ++slot) {
    if (!targets_[slot].session.empty()) {
      Send("Target.setAutoAttach", AutoAttaching(),
           base::BindOnce(
               [](base::WeakPtr<AgentPage> page, size_t slot, base::OnceClosure then,
                  const base::DictValue*) {
                 if (page) {
                   page->Attach(slot + 1, std::move(then));
                 }
               },
               weak_factory_.GetWeakPtr(), slot, std::move(then)),
           static_cast<int>(slot));
      return;
    }
  }
  std::move(then).Run();
}

void AgentPage::Copy(std::optional<gfx::Rect> area,
                     Hatched hatched,
                     Pictured done,
                     std::optional<Boxes> before) {
  content::RenderWidgetHostView* view = GetWebContents().GetRenderWidgetHostView();
  const gfx::Size page = view ? view->GetViewBounds().size() : gfx::Size();
  LOG(ERROR) << "browser: agent picture of tab " << tab_ << " at " << page.width() << "x"
             << page.height();
  const gfx::Rect source =
      !view ? gfx::Rect() : gfx::IntersectRects(area.value_or(gfx::Rect(page)), gfx::Rect(page));
  if (!before || source.IsEmpty()) {
    std::move(done).Run(base::unexpected(before ? kNoPicture : kPictureChanged));
    return;
  }
  base::ScopedClosureRunner held;
  if (!view->IsShowing()) {
    Window* window = Window::Holding(tab_);
    held = platform::DrawUnseen(window ? window->widget() : nullptr,
                                GetWebContents().GetNativeView());
  }
  view->CopyFromSurface(
      source, gfx::Size(), base::TimeDelta(),
      base::BindOnce(
          [](base::WeakPtr<AgentPage> page, gfx::Rect source, Hatched hatched, Pictured done,
             Boxes before, base::ScopedClosureRunner held,
             const content::CopyFromSurfaceResult& result) {
            if (!page) {
              return;
            }
            if (!result.has_value() || result->bitmap.drawsNothing()) {
              std::move(done).Run(base::unexpected(kNoPicture));
              return;
            }
            page->WithheldBoxes(hatched,
                                base::BindOnce(&AgentPage::Paint, page, source, std::move(done),
                                               std::move(before), result->bitmap));
          },
          weak_factory_.GetWeakPtr(), source, hatched, std::move(done), std::move(*before),
          std::move(held)));
}

void AgentPage::Paint(gfx::Rect source,
                      Pictured done,
                      Boxes before,
                      SkBitmap bitmap,
                      std::optional<Boxes> after) {
  if (!after) {
    std::move(done).Run(base::unexpected(kPictureChanged));
    return;
  }
  for (const auto& [element, box] : *after) {
    const auto [field, added] = before.emplace(element, box);
    if (!added) {
      field->second.Union(box);
    }
  }
  const float zoom = static_cast<float>(PageZoom(GetWebContents()));
  const gfx::Size size(bitmap.width(), bitmap.height());
  std::vector<gfx::Rect> boxes;
  for (const auto& [element, box] : before) {
    const gfx::Rect pixels = InPicture(box, zoom, source, size);
    if (!pixels.IsEmpty()) {
      boxes.push_back(pixels);
    }
  }
  const float scale =
      zoom * static_cast<float>(size.width()) / static_cast<float>(source.width());
  base::ThreadPool::PostTaskAndReplyWithResult(
      FROM_HERE, {base::TaskPriority::USER_VISIBLE},
      base::BindOnce(
          [](const SkBitmap& bitmap, std::vector<gfx::Rect> boxes,
             float scale) -> std::optional<SkBitmap> {
            SkBitmap picture;
            if (!picture.tryAllocPixels(bitmap.info()) || !bitmap.readPixels(picture.pixmap())) {
              return std::nullopt;
            }
            Hatch(picture, boxes, scale);
            return picture;
          },
          std::move(bitmap), std::move(boxes), scale),
      base::BindOnce(
          [](Pictured done, std::optional<SkBitmap> picture) {
            if (!picture) {
              std::move(done).Run(base::unexpected(kNoPicture));
              return;
            }
            std::move(done).Run(std::move(*picture));
          },
          std::move(done)));
}

void AgentPage::Rest() {
  if (!acted_ && !pictures_ && !job_ && jobs_.empty()) {
    Detach();
  }
}

AgentPage::Withholding::Withholding() = default;
AgentPage::Withholding::~Withholding() = default;

AgentPage::Segments::Segments() = default;
AgentPage::Segments::~Segments() = default;

void AgentPage::WithheldBoxes(Hatched hatched,
                              base::OnceCallback<void(std::optional<Boxes>)> then) {
  auto withholding = std::make_unique<Withholding>();
  withholding->frames = Frames();
  withholding->hatched = hatched;
  withholding->then = std::move(then);
  content::RenderFrameHost* main = GetWebContents().GetPrimaryMainFrame();
  std::map<std::string, int> read;
  for (const Frame& frame : withholding->frames) {
    read[frame.id] = frame.slot;
  }
  main->ForEachRenderFrameHost([&](content::RenderFrameHost* host) {
    content::RenderFrameHost* parent = host->GetParent();
    if (!parent) {
      return;
    }
    const std::string id = host->GetDevToolsFrameToken().ToString();
    const auto above =
        read.find(parent == main ? std::string() : parent->GetDevToolsFrameToken().ToString());
    if (above != read.end() && !read.contains(id)) {
      withholding->unread.emplace_back(above->second, id);
    }
  });
  ReadFields(std::move(withholding), 0);
}

void AgentPage::ReadFields(std::unique_ptr<Withholding> withholding, size_t next) {
  if (next >= withholding->frames.size()) {
    Cover(std::move(withholding), 0);
    return;
  }
  const Frame& frame = withholding->frames[next];
  const int slot = frame.slot;
  base::DictValue params;
  if (next > 0) {
    params.Set("frameId", frame.id);
  }
  Send("Accessibility.getFullAXTree", std::move(params),
       base::BindOnce(
           [](base::WeakPtr<AgentPage> page, std::unique_ptr<Withholding> withholding, size_t next,
              int slot, const base::DictValue* result) {
             if (!page) {
               return;
             }
             const base::ListValue* nodes = result ? result->FindList("nodes") : nullptr;
             if (!nodes) {
               std::move(withholding->then).Run(std::nullopt);
               return;
             }
             for (const base::Value& node : *nodes) {
               const base::DictValue* dict = node.GetIfDict();
               const std::optional<std::string> value = dict ? ValueOf(*dict) : std::nullopt;
               const std::optional<int> backend =
                   dict ? dict->FindInt("backendDOMNodeId") : std::nullopt;
               if (!value || value->empty() || !backend || !IsField(*dict)) {
                 continue;
               }
               const int64_t element = ElementId(slot, *backend);
               FieldFacts facts;
               facts.value = base::UTF8ToUTF16(*value);
               facts.secret = Has(*dict, "wasPassword");
               facts.autofilled = Has(*dict, "autofilled");
               facts.pristine = Has(*dict, "pristine");
               facts.select = IsRole(*dict, "combobox");
               if (const auto typed = page->typed_.find(element); typed != page->typed_.end()) {
                 facts.typed = typed->second;
               }
               withholding->fields.emplace_back(element, std::move(facts));
             }
             page->ReadFields(std::move(withholding), next + 1);
           },
           weak_factory_.GetWeakPtr(), std::move(withholding), next, slot),
       slot);
}

void AgentPage::Cover(std::unique_ptr<Withholding> withholding, size_t next) {
  if (next >= withholding->unread.size()) {
    Bound(withholding->fields);
    NextField(std::move(withholding), 0);
    return;
  }
  const auto& [slot, frame] = withholding->unread[next];
  const int in = slot;
  Send("DOM.getFrameOwner", base::DictValue().Set("frameId", frame),
       base::BindOnce(
           [](base::WeakPtr<AgentPage> page, std::unique_ptr<Withholding> withholding, size_t next,
              int slot, const base::DictValue* result) {
             if (!page) {
               return;
             }
             const std::optional<int> owner =
                 result ? result->FindInt("backendNodeId") : std::nullopt;
             if (!owner) {
               std::move(withholding->then).Run(std::nullopt);
               return;
             }
             page->Send(
                 "DOM.getBoxModel", base::DictValue().Set("backendNodeId", *owner),
                 base::BindOnce(
                     [](base::WeakPtr<AgentPage> page, std::unique_ptr<Withholding> withholding,
                        size_t next, int slot, int64_t element, const base::DictValue* result) {
                       if (!page) {
                         return;
                       }
                       const base::ListValue* content =
                           result ? result->FindListByDottedPath("model.content") : nullptr;
                       page->Keep(std::move(withholding), slot, element,
                                  content ? CdpQuadBounds(*content) : std::nullopt,
                                  &AgentPage::Cover, next + 1);
                     },
                     page, std::move(withholding), next, slot, ElementId(slot, *owner)),
                 slot);
           },
           weak_factory_.GetWeakPtr(), std::move(withholding), next, in),
       in);
}

void AgentPage::NextField(std::unique_ptr<Withholding> withholding, size_t next) {
  if (next >= withholding->fields.size()) {
    base::OnceCallback<void(std::optional<Boxes>)> then = std::move(withholding->then);
    std::move(then).Run(std::move(withholding->boxes));
    return;
  }
  if (!CouldShow(withholding->fields[next].second)) {
    Withhold(std::move(withholding), next, nullptr);
    return;
  }
  const int64_t element = withholding->fields[next].first;
  DescribeField(element, base::BindOnce(&AgentPage::Withhold, weak_factory_.GetWeakPtr(),
                                        std::move(withholding), next));
}

void AgentPage::DescribeField(int64_t element, Reply then) {
  Send("DOM.describeNode", base::DictValue().Set("backendNodeId", NodeOfElement(element)),
       base::BindOnce(
           [](base::WeakPtr<AgentPage> page, int64_t element, Reply then,
              const base::DictValue* result) {
             if (!page) {
               return;
             }
             const base::DictValue* node = result ? result->FindDict("node") : nullptr;
             const std::string* name = node ? node->FindString("nodeName") : nullptr;
             if (!name || *name != "SELECT") {
               std::move(then).Run(result);
               return;
             }
             page->Send(
                 "DOM.describeNode",
                 base::DictValue().Set("backendNodeId", NodeOfElement(element)).Set("depth", 3),
                 std::move(then), SlotOfElement(element));
           },
           weak_factory_.GetWeakPtr(), element, std::move(then)),
       SlotOfElement(element));
}

void AgentPage::Withhold(std::unique_ptr<Withholding> withholding,
                         size_t next,
                         const base::DictValue* described) {
  const int64_t element = withholding->fields[next].first;
  FieldFacts& facts = withholding->fields[next].second;
  AddDescribed(facts, described);
  if (!Hatches(facts, withholding->hatched)) {
    NextField(std::move(withholding), next + 1);
    return;
  }
  const int slot = SlotOfElement(element);
  Send("DOM.getBoxModel", base::DictValue().Set("backendNodeId", NodeOfElement(element)),
       base::BindOnce(
           [](base::WeakPtr<AgentPage> page, std::unique_ptr<Withholding> withholding, size_t next,
              int slot, const base::DictValue* result) {
             if (!page) {
               return;
             }
             const base::ListValue* padding =
                 result ? result->FindListByDottedPath("model.padding") : nullptr;
             const int64_t element = withholding->fields[next].first;
             page->Keep(std::move(withholding), slot, element,
                        padding ? CdpQuadBounds(*padding) : std::nullopt, &AgentPage::NextField,
                        next + 1);
           },
           weak_factory_.GetWeakPtr(), std::move(withholding), next, slot),
       slot);
}

void AgentPage::Lift(int slot, gfx::RectF box, Then then) {
  if (slot == 0) {
    std::move(then).Run(box);
    return;
  }
  content::RenderFrameHost* frame = FrameOf(slot);
  content::RenderFrameHost* parent = frame ? frame->GetParent() : nullptr;
  const int up = parent ? SlotOf(parent) : -1;
  if (up < 0) {
    std::move(then).Run(std::nullopt);
    return;
  }
  Send("DOM.getFrameOwner", base::DictValue().Set("frameId", targets_[slot].frame),
       base::BindOnce(
           [](base::WeakPtr<AgentPage> page, int up, gfx::RectF box, Then then,
              const base::DictValue* result) {
             if (!page) {
               return;
             }
             const std::optional<int> owner =
                 result ? result->FindInt("backendNodeId") : std::nullopt;
             if (!owner) {
               std::move(then).Run(std::nullopt);
               return;
             }
             page->Send(
                 "DOM.getBoxModel", base::DictValue().Set("backendNodeId", *owner),
                 base::BindOnce(
                     [](base::WeakPtr<AgentPage> page, int up, gfx::RectF box, Then then,
                        const base::DictValue* result) {
                       if (!page) {
                         return;
                       }
                       const base::ListValue* content =
                           result ? result->FindListByDottedPath("model.content") : nullptr;
                       const std::optional<gfx::RectF> frame =
                           content ? CdpQuadBounds(*content) : std::nullopt;
                       if (!frame) {
                         std::move(then).Run(gfx::RectF());
                         return;
                       }
                       page->Lift(up, IntoParent(box, *frame), std::move(then));
                     },
                     page, up, box, std::move(then)),
                 up);
           },
           weak_factory_.GetWeakPtr(), up, box, std::move(then)),
       up);
}

void AgentPage::Keep(std::unique_ptr<Withholding> withholding,
                     int slot,
                     int64_t element,
                     std::optional<gfx::RectF> box,
                     void (AgentPage::*go_on)(std::unique_ptr<Withholding>, size_t),
                     size_t next) {
  if (!box) {
    (this->*go_on)(std::move(withholding), next);
    return;
  }
  Lift(slot, *box,
       base::BindOnce(
           [](base::WeakPtr<AgentPage> page, std::unique_ptr<Withholding> withholding,
              int64_t element, void (AgentPage::*go_on)(std::unique_ptr<Withholding>, size_t),
              size_t next, std::optional<gfx::RectF> lifted) {
             if (!page) {
               return;
             }
             if (!lifted) {
               std::move(withholding->then).Run(std::nullopt);
               return;
             }
             if (!lifted->IsEmpty()) {
               withholding->boxes[element] = *lifted;
             }
             ((*page).*go_on)(std::move(withholding), next);
           },
           weak_factory_.GetWeakPtr(), std::move(withholding), element, go_on, next));
}

void AgentPage::KeepTyped(int64_t element, std::u16string sent) {
  typed_[element] = std::move(sent);
}

void AgentPage::Snapshot() {
  if (!IsWebPage()) {
    FailNotWebPage();
    return;
  }
  ReadTrees(job_->request, Frames(),
            base::BindOnce(
                [](base::WeakPtr<AgentPage> page, std::vector<Frame> frames,
                   std::optional<std::vector<base::ListValue>> trees) {
                  if (!page) {
                    return;
                  }
                  if (!trees) {
                    page->Fail("The page's tree couldn't be read.");
                    return;
                  }
                  page->Read(std::move(frames), std::move(*trees));
                },
                weak_factory_.GetWeakPtr()));
}

void AgentPage::Read(std::vector<Frame> read, std::vector<base::ListValue> trees) {
  frames_ = Frames();
  const bool same = std::ranges::equal(frames_, read, [](const Frame& now, const Frame& then) {
    return now.id == then.id && now.slot == then.slot && now.parent == then.parent;
  });
  frames_[0].nodes = std::move(trees[0]);
  if (!same) {
    ReadTree(1);
    return;
  }
  for (size_t next = 1; next < frames_.size(); ++next) {
    Frame& frame = frames_[next];
    frame.nodes = Tagged(std::move(trees[next]), base::NumberToString(next) + ":", frame.slot);
  }
  StitchTree();
}

std::vector<AgentPage::Frame> AgentPage::Frames() {
  content::RenderFrameHost* main = GetWebContents().GetPrimaryMainFrame();
  std::vector<content::RenderFrameHost*> hosts;
  main->ForEachRenderFrameHost(
      [&hosts](content::RenderFrameHost* host) { hosts.push_back(host); });
  const auto depth = [](content::RenderFrameHost* host) {
    int depth = 0;
    for (; host->GetParent(); host = host->GetParent()) {
      ++depth;
    }
    return depth;
  };
  std::ranges::stable_sort(hosts, std::ranges::less(), depth);
  std::vector<Frame> frames;
  frames.push_back({std::string(), 0, 0, base::ListValue()});
  std::map<content::RenderFrameHost*, size_t> index = {{main, 0}};
  for (content::RenderFrameHost* host : hosts) {
    const auto parent = host->GetParent() ? index.find(host->GetParent()) : index.end();
    if (parent == index.end() || !host->IsRenderFrameLive() || !IsWebFrame(host)) {
      continue;
    }
    const int slot = SlotOf(host);
    if (slot < 0) {
      continue;
    }
    index[host] = frames.size();
    frames.push_back(
        {host->GetDevToolsFrameToken().ToString(), slot, parent->second, base::ListValue()});
  }
  return frames;
}

void AgentPage::ReadTree(size_t next) {
  if (next >= frames_.size()) {
    StitchTree();
    return;
  }
  const Frame& frame = frames_[next];
  Send("Accessibility.getFullAXTree", base::DictValue().Set("frameId", frame.id),
       base::BindOnce(
           [](base::WeakPtr<AgentPage> page, size_t next, const base::DictValue* result) {
             if (!page || next >= page->frames_.size()) {
               return;
             }
             if (const base::ListValue* nodes = result ? result->FindList("nodes") : nullptr) {
               Frame& frame = page->frames_[next];
               frame.nodes =
                   Tagged(nodes->Clone(), base::NumberToString(next) + ":", frame.slot);
             }
             page->ReadTree(next + 1);
           },
           weak_factory_.GetWeakPtr(), next),
       frame.slot);
}

void AgentPage::StitchTree() {
  if (!job_) {
    return;
  }
  using Owner = std::pair<size_t, std::optional<int>>;
  struct Pending {
    size_t index;
    std::string frame_id;
    int parent_slot;
    bool skip;
  };
  std::vector<Pending> pending;
  pending.reserve(frames_.size() > 1 ? frames_.size() - 1 : 0);
  for (size_t next = 1; next < frames_.size(); ++next) {
    const Frame& frame = frames_[next];
    const Frame& parent = frames_[frame.parent];
    pending.push_back(
        {next, frame.id, parent.slot, frame.nodes.empty() || parent.nodes.empty()});
  }
  const auto owned = base::BarrierCallback<Owner>(
      pending.size(),
      base::BindOnce(&AgentPage::Stitch, weak_factory_.GetWeakPtr(), job_->request));
  for (const Pending& item : pending) {
    if (item.skip) {
      owned.Run({item.index, std::nullopt});
      continue;
    }
    Send("DOM.getFrameOwner", base::DictValue().Set("frameId", item.frame_id),
         base::BindOnce(
             [](base::RepeatingCallback<void(Owner)> owned, size_t next,
                const base::DictValue* result) {
               owned.Run({next, result ? result->FindInt("backendNodeId") : std::nullopt});
             },
             owned, item.index),
         item.parent_slot);
  }
}

void AgentPage::Stitch(uint64_t request,
                       std::vector<std::pair<size_t, std::optional<int>>> owners) {
  if (!job_ || job_->request != request || owners.size() + 1 != frames_.size()) {
    return;
  }
  std::ranges::sort(owners);
  for (const auto& [next, owner] : owners) {
    Frame& frame = frames_[next];
    Frame& parent = frames_[frame.parent];
    if (frame.nodes.empty() || parent.nodes.empty()) {
      frame.nodes.clear();
      continue;
    }
    const base::DictValue* root = frame.nodes.front().GetIfDict();
    const std::string* root_id = root ? root->FindString("nodeId") : nullptr;
    bool stitched = false;
    for (base::Value& node : parent.nodes) {
      base::DictValue* dict = node.GetIfDict();
      if (owner && root_id && dict && ElementOf(*dict) == ElementId(parent.slot, *owner)) {
        dict->EnsureList("childIds")->Append(*root_id);
        stitched = true;
        break;
      }
    }
    if (!stitched) {
      frame.nodes.clear();
    }
  }
  std::vector<Frame> frames = std::exchange(frames_, {});
  base::ListValue nodes = std::move(frames[0].nodes);
  for (size_t each = 1; each < frames.size(); ++each) {
    for (base::Value& node : frames[each].nodes) {
      nodes.Append(std::move(node));
    }
  }
  if (choosing_ == Choosing::kOptions || choosing_ == Choosing::kOpened) {
    std::vector<std::string> ids;
    for (const Frame& frame : frames) {
      ids.push_back(frame.id);
    }
    Choose(nodes, ids);
    return;
  }
  if (choosing_ == Choosing::kChosen) {
    shows_ = Shows(nodes);
  }
  std::vector<int64_t> fields;
  for (const base::Value& node : nodes) {
    const base::DictValue* dict = node.GetIfDict();
    const std::optional<int64_t> backend = dict ? ElementOf(*dict) : std::nullopt;
    if (backend && IsTextField(*dict)) {
      fields.push_back(*backend);
    }
  }
  std::vector<int64_t> labels = UnnamedLabels(nodes, kLabelsAsked);
  CheckLabels(std::move(nodes), std::move(fields), std::move(labels), {}, {});
}

void AgentPage::CheckLabels(base::ListValue nodes,
                            std::vector<int64_t> fields,
                            std::vector<int64_t> labels,
                            std::map<int64_t, Choice> choices,
                            std::map<int, int> documents) {
  if (labels.empty()) {
    for (base::Value& node : nodes) {
      base::DictValue* dict = node.GetIfDict();
      const std::optional<int64_t> element = dict ? ElementOf(*dict) : std::nullopt;
      const auto choice = element ? choices.find(*element) : choices.end();
      if (choice == choices.end()) {
        continue;
      }
      dict->SetByDottedPath("role.value", choice->second.role);
      dict->Set("label", true);
      dict->EnsureList("properties")
          ->Append(base::DictValue()
                       .Set("name", "checked")
                       .Set("value", base::DictValue()
                                         .Set("type", "tristate")
                                         .Set("value", choice->second.checked ? "true" : "false")));
    }
    CheckPasswords(std::move(nodes), std::move(fields), {}, {}, {});
    return;
  }
  const int64_t label = labels.back();
  const int slot = SlotOfElement(label);
  const auto document = documents.find(slot);
  if (document == documents.end()) {
    Send("DOM.getDocument", base::DictValue().Set("depth", 0),
         base::BindOnce(
             [](base::WeakPtr<AgentPage> page, base::ListValue nodes, std::vector<int64_t> fields,
                std::vector<int64_t> labels, std::map<int64_t, Choice> choices,
                std::map<int, int> documents, int slot, const base::DictValue* result) {
               if (!page) {
                 return;
               }
               const base::DictValue* root = result ? result->FindDict("root") : nullptr;
               documents[slot] = root ? root->FindInt("nodeId").value_or(0) : 0;
               page->CheckLabels(std::move(nodes), std::move(fields), std::move(labels),
                                 std::move(choices), std::move(documents));
             },
             weak_factory_.GetWeakPtr(), std::move(nodes), std::move(fields), std::move(labels),
             std::move(choices), std::move(documents), slot),
         slot);
    return;
  }
  labels.pop_back();
  ChoiceOf(label, document->second,
           base::BindOnce(
               [](base::WeakPtr<AgentPage> page, base::ListValue nodes,
                  std::vector<int64_t> fields, std::vector<int64_t> labels,
                  std::map<int64_t, Choice> choices, std::map<int, int> documents, int64_t label,
                  std::optional<Choice> choice) {
                 if (!page) {
                   return;
                 }
                 if (choice) {
                   choices[label] = std::move(*choice);
                 }
                 page->CheckLabels(std::move(nodes), std::move(fields), std::move(labels),
                                   std::move(choices), std::move(documents));
               },
               weak_factory_.GetWeakPtr(), std::move(nodes), std::move(fields), std::move(labels),
               std::move(choices), std::move(documents), label));
}

void AgentPage::ChoiceOf(int64_t label, int document, ChoiceThen then) {
  if (!document) {
    std::move(then).Run(std::nullopt);
    return;
  }
  const int slot = SlotOfElement(label);
  Send("DOM.pushNodesByBackendIdsToFrontend",
       base::DictValue().Set("backendNodeIds", base::ListValue().Append(NodeOfElement(label))),
       base::BindOnce(
           [](base::WeakPtr<AgentPage> page, int slot, int document, ChoiceThen then,
              const base::DictValue* result) {
             const base::ListValue* ids = result ? result->FindList("nodeIds") : nullptr;
             const std::optional<int> node =
                 ids && !ids->empty() ? (*ids)[0].GetIfInt() : std::nullopt;
             if (!page || !node || *node == 0) {
               std::move(then).Run(std::nullopt);
               return;
             }
             page->Send(
                 "DOM.getAttributes", base::DictValue().Set("nodeId", *node),
                 base::BindOnce(
                     [](base::WeakPtr<AgentPage> page, int slot, int document, int node,
                        ChoiceThen then, const base::DictValue* result) {
                       if (!page) {
                         std::move(then).Run(std::nullopt);
                         return;
                       }
                       std::optional<std::string> id =
                           result ? CdpAttribute(*result, "for") : std::nullopt;
                       const int scope = id ? document : node;
                       page->FindChoice(slot, scope, std::move(id), 0, std::move(then));
                     },
                     page, slot, document, *node, std::move(then)),
                 slot);
           },
           weak_factory_.GetWeakPtr(), slot, document, std::move(then)),
       slot);
}

void AgentPage::FindChoice(int slot,
                           int scope,
                           std::optional<std::string> id,
                           size_t kind,
                           ChoiceThen then) {
  if (kind >= std::size(kChoiceKinds)) {
    std::move(then).Run(std::nullopt);
    return;
  }
  std::string selector = ChoiceSelector(kChoiceKinds[kind], id);
  base::DictValue query = base::DictValue().Set("nodeId", scope).Set("selector", selector);
  Send(
      "DOM.querySelectorAll", std::move(query),
      base::BindOnce(
          [](base::WeakPtr<AgentPage> page, int slot, int scope, std::optional<std::string> id,
             size_t kind, std::string selector, ChoiceThen then, const base::DictValue* result) {
            if (!page) {
              std::move(then).Run(std::nullopt);
              return;
            }
            const base::ListValue* found = result ? result->FindList("nodeIds") : nullptr;
            if (!found || found->empty()) {
              page->FindChoice(slot, scope, std::move(id), kind + 1, std::move(then));
              return;
            }
            page->Send(
                "DOM.querySelectorAll",
                base::DictValue().Set("nodeId", scope).Set("selector", selector + ":checked"),
                base::BindOnce(
                    [](size_t kind, ChoiceThen then, const base::DictValue* result) {
                      const base::ListValue* checked =
                          result ? result->FindList("nodeIds") : nullptr;
                      std::move(then).Run(
                          Choice{std::string(kChoiceKinds[kind]), checked && !checked->empty()});
                    },
                    kind, std::move(then)),
                slot);
          },
          weak_factory_.GetWeakPtr(), slot, scope, std::move(id), kind, std::move(selector),
          std::move(then)),
      slot);
}

void AgentPage::CheckPasswords(base::ListValue nodes,
                               std::vector<int64_t> fields,
                               std::set<int64_t> passwords,
                               std::map<int64_t, SecretKind> secrets,
                               std::map<int64_t, base::DictValue> described) {
  if (fields.empty()) {
    if (job_ && job_->sign_in && !passwords.empty()) {
      FailSignIn();
      return;
    }
    if (job_ && Types(job_->action)) {
      KeepTyped(job_->element, base::UTF8ToUTF16(job_->text));
      if (job_->named && job_->named != job_->element) {
        KeepTyped(job_->named, base::UTF8ToUTF16(job_->text));
      }
    } else if (choosing_ == Choosing::kChosen && field_) {
      KeepTyped(field_, base::UTF8ToUTF16(chosen_name_));
    }
    std::vector<std::pair<int64_t, FieldFacts>> filled;
    for (const base::Value& node : nodes) {
      const base::DictValue* dict = node.GetIfDict();
      const std::optional<int64_t> element = dict ? ElementOf(*dict) : std::nullopt;
      if (!element || !IsField(*dict)) {
        continue;
      }
      FieldFacts facts;
      facts.value = base::UTF8ToUTF16(ValueOf(*dict).value_or(std::string()));
      facts.secret = passwords.contains(*element) || secrets.contains(*element) ||
                     Has(*dict, "wasPassword");
      if (const auto secret = secrets.find(*element);
          secret != secrets.end() && !Has(*dict, "wasPassword")) {
        facts.kind = secret->second;
      }
      facts.autofilled = Has(*dict, "autofilled");
      facts.pristine = Has(*dict, "pristine");
      facts.select = IsRole(*dict, "combobox");
      if (const auto typed = typed_.find(*element); typed != typed_.end()) {
        facts.typed = typed->second;
      }
      filled.emplace_back(*element, std::move(facts));
    }
    Bound(filled);
    ReadContents(std::move(nodes), std::move(passwords), std::move(filled),
                 std::move(described), 0);
    return;
  }
  const int64_t field = fields.back();
  fields.pop_back();
  DescribeField(
      field,
      base::BindOnce(
          [](base::WeakPtr<AgentPage> page, base::ListValue nodes, std::vector<int64_t> fields,
             std::set<int64_t> passwords, std::map<int64_t, SecretKind> secrets,
             std::map<int64_t, base::DictValue> described, int64_t field,
             const base::DictValue* result) {
            if (!page) {
              return;
            }
            const base::DictValue* node = result ? result->FindDict("node") : nullptr;
            const std::optional<FieldKind> kind =
                node ? std::optional<FieldKind>(
                           KindOf(AttributeOf(*node, "type"), AttributeOf(*node, "autocomplete")))
                     : std::nullopt;
            if (!kind || kind->password) {
              passwords.insert(field);
            } else if (kind->secret) {
              secrets[field] = kind->kind;
            }
            if (node) {
              described.emplace(field, result->Clone());
            }
            page->CheckPasswords(std::move(nodes), std::move(fields), std::move(passwords),
                                 std::move(secrets), std::move(described));
          },
          weak_factory_.GetWeakPtr(), std::move(nodes), std::move(fields), std::move(passwords),
          std::move(secrets), std::move(described), field));
}

void AgentPage::ReadContents(base::ListValue nodes,
                             std::set<int64_t> passwords,
                             std::vector<std::pair<int64_t, FieldFacts>> filled,
                             std::map<int64_t, base::DictValue> described,
                             size_t next) {
  while (next < filled.size()) {
    if (!Described(filled[next].second)) {
      ++next;
      continue;
    }
    const auto known = described.find(filled[next].first);
    if (known == described.end()) {
      break;
    }
    AddDescribed(filled[next].second, &known->second);
    ++next;
  }
  if (next < filled.size()) {
    const int64_t element = filled[next].first;
    DescribeField(element, base::BindOnce(
                               [](base::WeakPtr<AgentPage> page, base::ListValue nodes,
                                  std::set<int64_t> passwords,
                                  std::vector<std::pair<int64_t, FieldFacts>> filled,
                                  std::map<int64_t, base::DictValue> described, size_t next,
                                  const base::DictValue* result) {
                                 if (!page) {
                                   return;
                                 }
                                 AddDescribed(filled[next].second, result);
                                 page->ReadContents(std::move(nodes), std::move(passwords),
                                                    std::move(filled), std::move(described),
                                                    next + 1);
                               },
                               weak_factory_.GetWeakPtr(), std::move(nodes), std::move(passwords),
                               std::move(filled), std::move(described), next));
    return;
  }
  std::map<int64_t, FieldShown> contents;
  for (const auto& [element, facts] : filled) {
    const Seen seen = SeenOf(facts);
    contents[element] = {seen, seen == Seen::kValue ? base::UTF16ToUTF8(facts.value) : "",
                         facts.secret, facts.autofilled, facts.kind};
  }
  base::DictValue answer =
      base::DictValue().Set("nodes", AgentTree(std::move(nodes), passwords, contents));
  if (job_ && job_->busy) {
    answer.Set("busy", true);
  } else if (job_ && job_->requests) {
    answer.Set("requests", true);
  }
  if (choosing_ == Choosing::kChosen && shows_) {
    answer.Set("chosen", chosen_name_);
  }
  if (job_ && job_->shut != agent_permission_rule::ShutField::kNone) {
    answer.Set("shut", agent_permission_rule::ShutWord(job_->shut));
  }
  std::optional<std::string> json = base::WriteJsonWithOptions(
      base::Value(std::move(answer)), base::JSONWriter::OPTIONS_OMIT_DOUBLE_TYPE_PRESERVATION);
  if (json) {
    Answer(std::move(*json), false);
  } else {
    Fail("The page's tree couldn't be read.");
  }
}

void AgentPage::Center(Then then) {
  Locate(base::BindOnce(
      [](base::WeakPtr<AgentPage> page, int slot, Then then, std::optional<gfx::RectF> box) {
        if (!page) {
          return;
        }
        if (!box) {
          std::move(then).Run(std::nullopt);
          return;
        }
        page->Offset(slot, *box, std::move(then));
      },
      weak_factory_.GetWeakPtr(), SlotOfElement(job_->element), std::move(then)));
}

void AgentPage::Locate(Then then) {
  const int slot = SlotOfElement(job_->element);
  const int element = NodeOfElement(job_->element);
  Send("DOM.getDocument", base::DictValue().Set("depth", 0),
       base::BindOnce(
           [](base::WeakPtr<AgentPage> page, int slot, int element, Then then,
              const base::DictValue*) {
             if (!page) {
               return;
             }
             page->ScrollParams(
                 slot, element,
                 base::BindOnce(
                     [](base::WeakPtr<AgentPage> page, int slot, int element, Then then,
                        base::DictValue params) {
                       if (!page) {
                         return;
                       }
                       page->Send(
                           "DOM.scrollIntoViewIfNeeded", std::move(params),
                           base::BindOnce(
                               [](base::WeakPtr<AgentPage> page, int slot, int element, Then then,
                                  const base::DictValue*) {
                                 if (!page) {
                                   return;
                                 }
                                 page->Measure(slot, element, std::move(then));
                               },
                               page, slot, element, std::move(then)),
                           slot);
                     },
                     page, slot, element, std::move(then)));
           },
           weak_factory_.GetWeakPtr(), slot, element, std::move(then)),
       slot);
}

void AgentPage::ScrollParams(int slot,
                             int element,
                             base::OnceCallback<void(base::DictValue)> then) {
  Send(
      "DOM.getBoxModel", base::DictValue().Set("backendNodeId", element),
      base::BindOnce(
          [](base::WeakPtr<AgentPage> page, int slot, int element,
             base::OnceCallback<void(base::DictValue)> then, const base::DictValue* result) {
            if (!page) {
              return;
            }
            const base::DictValue* model = result ? result->FindDict("model") : nullptr;
            const std::optional<int> width = model ? model->FindInt("width") : std::nullopt;
            const std::optional<int> height = model ? model->FindInt("height") : std::nullopt;
            if (!width || !height) {
              std::move(then).Run(base::DictValue().Set("backendNodeId", element));
              return;
            }
            page->Send(
                "Page.getLayoutMetrics", base::DictValue(),
                base::BindOnce(
                    [](int element, int width, int height,
                       base::OnceCallback<void(base::DictValue)> then,
                       const base::DictValue* metrics) {
                      base::DictValue params = base::DictValue().Set("backendNodeId", element);
                      const base::DictValue* viewport =
                          metrics ? metrics->FindDict("cssLayoutViewport") : nullptr;
                      const double view =
                          viewport ? viewport->FindDouble("clientHeight").value_or(0) : 0;
                      const int room = static_cast<int>(std::min(view / 4, (view - height) / 2));
                      if (room > 0) {
                        params.Set("rect", base::DictValue()
                                               .Set("x", 0)
                                               .Set("y", -room)
                                               .Set("width", std::max(width, 1))
                                               .Set("height", height + 2 * room));
                      }
                      std::move(then).Run(std::move(params));
                    },
                    element, *width, *height, std::move(then)),
                slot);
          },
          weak_factory_.GetWeakPtr(), slot, element, std::move(then)),
      slot);
}

void AgentPage::Measure(int slot, int element, Then then) {
  Send("DOM.getContentQuads", base::DictValue().Set("backendNodeId", element),
       base::BindOnce(
           [](base::WeakPtr<AgentPage> page, Then then, const base::DictValue* result) {
             if (!page) {
               return;
             }
             const base::ListValue* quads = result ? result->FindList("quads") : nullptr;
             const base::ListValue* quad =
                 quads && !quads->empty() ? (*quads)[0].GetIfList() : nullptr;
             std::move(then).Run(quad ? CdpQuadBounds(*quad) : std::nullopt);
           },
           weak_factory_.GetWeakPtr(), std::move(then)),
       slot);
}

void AgentPage::Offset(int slot, gfx::RectF box, Then then) {
  if (slot == 0) {
    std::move(then).Run(box);
    return;
  }
  content::RenderFrameHost* frame = FrameOf(slot);
  content::RenderFrameHost* parent = frame ? frame->GetParent() : nullptr;
  const int up = parent ? SlotOf(parent) : -1;
  if (up < 0) {
    std::move(then).Run(std::nullopt);
    return;
  }
  Send("DOM.getFrameOwner", base::DictValue().Set("frameId", targets_[slot].frame),
       base::BindOnce(
           [](base::WeakPtr<AgentPage> page, int up, gfx::RectF box, Then then,
              const base::DictValue* result) {
             if (!page) {
               return;
             }
             const std::optional<int> owner =
                 result ? result->FindInt("backendNodeId") : std::nullopt;
             if (!owner) {
               std::move(then).Run(std::nullopt);
               return;
             }
             page->Send("DOM.scrollIntoViewIfNeeded",
                        base::DictValue().Set("backendNodeId", *owner), base::DoNothing(), up);
             page->Send(
                 "DOM.getBoxModel", base::DictValue().Set("backendNodeId", *owner),
                 base::BindOnce(
                     [](base::WeakPtr<AgentPage> page, int up, gfx::RectF box, Then then,
                        const base::DictValue* result) {
                       if (!page) {
                         return;
                       }
                       const base::ListValue* content =
                           result ? result->FindListByDottedPath("model.content") : nullptr;
                       if (!content || content->size() < 2) {
                         std::move(then).Run(std::nullopt);
                         return;
                       }
                       box.Offset(static_cast<float>((*content)[0].GetIfDouble().value_or(0)),
                                  static_cast<float>((*content)[1].GetIfDouble().value_or(0)));
                       page->Offset(up, box, std::move(then));
                     },
                     page, up, box, std::move(then)),
                 up);
           },
           weak_factory_.GetWeakPtr(), up, box, std::move(then)),
       up);
}

void AgentPage::Point(const gfx::RectF& box) {
  if (!Host().agent_page_element || !job_) {
    return;
  }
  const float zoom = static_cast<float>(PageZoom(GetWebContents()));
  const gfx::RectF points = gfx::ScaleRect(box, zoom);
  Host().agent_page_element(Host().context, tab_, job_->request,
                            bc_rect{points.x(), points.y(), points.width(), points.height()});
}

void AgentPage::HideSuggestions() {
  if (autofill::ContentAutofillClient* client =
          autofill::ContentAutofillClient::FromWebContents(&GetWebContents())) {
    client->HideSuggestions(autofill::SuggestionHidingReason::kHiddenByCaller, std::nullopt);
  }
}

void AgentPage::Covered(gfx::PointF at, base::OnceCallback<void(bool)> then) {
  SpotIn(0, at, 0,
         base::BindOnce(
             [](base::WeakPtr<AgentPage> page, base::OnceCallback<void(bool)> then, Spot spot) {
               if (!page) {
                 return;
               }
               if (spot.foreign || !spot.node) {
                 std::move(then).Run(spot.foreign);
                 return;
               }
               page->Send(
                   "Accessibility.getPartialAXTree",
                   base::DictValue().Set("backendNodeId", spot.node).Set("fetchRelatives", false),
                   base::BindOnce(
                       [](base::OnceCallback<void(bool)> then, const base::DictValue* tree) {
                         const base::ListValue* nodes = tree ? tree->FindList("nodes") : nullptr;
                         std::move(then).Run(nodes && FromExtension(*nodes));
                       },
                       std::move(then)),
                   spot.slot);
             },
             weak_factory_.GetWeakPtr(), std::move(then)));
}

void AgentPage::SpotIn(int slot, gfx::PointF at, int depth, Spotted then) {
  Send("DOM.getNodeForLocation",
       base::DictValue().Set("x", static_cast<int>(at.x())).Set("y", static_cast<int>(at.y())),
       base::BindOnce(
           [](base::WeakPtr<AgentPage> page, int slot, gfx::PointF at, int depth, Spotted then,
              const base::DictValue* found) {
             if (!page) {
               return;
             }
             const std::optional<int> node = found ? found->FindInt("backendNodeId") : std::nullopt;
             if (!node) {
               std::move(then).Run(Spot{});
               return;
             }
             page->Send(
                 "DOM.describeNode", base::DictValue().Set("backendNodeId", *node),
                 base::BindOnce(&AgentPage::SpotBy, page, slot, at, depth, *node, std::move(then)),
                 slot);
           },
           weak_factory_.GetWeakPtr(), slot, at, depth, std::move(then)),
       slot);
}

void AgentPage::SpotBy(int slot,
                       gfx::PointF at,
                       int depth,
                       int node,
                       Spotted then,
                       const base::DictValue* described) {
  const std::string* frame =
      described ? described->FindStringByDottedPath("node.frameId") : nullptr;
  content::RenderFrameHost* inner = nullptr;
  if (frame) {
    GetWebContents().GetPrimaryMainFrame()->ForEachRenderFrameHost(
        [&inner, frame](content::RenderFrameHost* each) {
          if (each->GetDevToolsFrameToken().ToString() == *frame) {
            inner = each;
          }
        });
  }
  if (inner && !IsWebFrame(inner)) {
    std::move(then).Run(Spot{.foreign = true});
    return;
  }
  const int below = inner ? SlotOf(inner) : -1;
  constexpr int kDeepest = 8;
  if (below >= 0 && below != slot && depth < kDeepest) {
    Send("DOM.getBoxModel", base::DictValue().Set("backendNodeId", node),
         base::BindOnce(
             [](base::WeakPtr<AgentPage> page, int below, gfx::PointF at, int depth, Spotted then,
                const base::DictValue* result) {
               if (!page) {
                 return;
               }
               const base::ListValue* content =
                   result ? result->FindListByDottedPath("model.content") : nullptr;
               if (!content || content->size() < 2) {
                 std::move(then).Run(Spot{});
                 return;
               }
               at.Offset(-static_cast<float>((*content)[0].GetIfDouble().value_or(0)),
                         -static_cast<float>((*content)[1].GetIfDouble().value_or(0)));
               page->SpotIn(below, at, depth + 1, std::move(then));
             },
             weak_factory_.GetWeakPtr(), below, at, depth, std::move(then)),
         slot);
    return;
  }
  std::move(then).Run(Spot{.slot = slot, .node = node});
}

void AgentPage::HitAt(gfx::PointF at, FoundThen then) {
  SpotIn(
      0, at, 0,
      base::BindOnce(
          [](base::WeakPtr<AgentPage> page, FoundThen then, Spot spot) {
            if (!page) {
              return;
            }
            if (spot.foreign || !spot.node) {
              std::move(then).Run(Found{.extension = spot.foreign});
              return;
            }
            page->Send(
                "Accessibility.getPartialAXTree",
                base::DictValue().Set("backendNodeId", spot.node).Set("fetchRelatives", true),
                base::BindOnce(
                    [](base::WeakPtr<AgentPage> page, FoundThen then, Spot spot,
                       const base::DictValue* tree) {
                      if (!page) {
                        return;
                      }
                      const base::ListValue* nodes = tree ? tree->FindList("nodes") : nullptr;
                      const agent_point_rule::Hit hit =
                          nodes ? agent_point_rule::HitOf(*nodes, spot.node)
                                : agent_point_rule::Hit();
                      if (hit.extension || !hit.named) {
                        std::move(then).Run(Found{.extension = hit.extension});
                        return;
                      }
                      Found found{.element = ElementId(spot.slot, hit.named->node),
                                  .role = hit.named->role,
                                  .name = OneSpaced(hit.named->name)};
                      page->Send(
                          "DOM.describeNode",
                          base::DictValue().Set("backendNodeId", hit.named->node),
                          base::BindOnce(
                              [](FoundThen then, Found found, const base::DictValue* described) {
                                const base::DictValue* node =
                                    described ? described->FindDict("node") : nullptr;
                                found.password = node && IsPassword(*node);
                                std::move(then).Run(std::move(found));
                              },
                              std::move(then), std::move(found)),
                          spot.slot);
                    },
                    page, std::move(then), spot),
                spot.slot);
          },
          weak_factory_.GetWeakPtr(), std::move(then)));
}

std::optional<gfx::PointF> AgentPage::PagePoint(double x, double y) {
  content::RenderWidgetHostView* view = GetWebContents().GetRenderWidgetHostView();
  const gfx::Size size = view ? view->GetViewBounds().size() : gfx::Size();
  const double scale = view ? view->GetDeviceScaleFactor() : 0;
  const std::optional<agent_point_rule::Point> at = agent_point_rule::InPage(
      {x, y}, scale, PageZoom(GetWebContents()), size.width(), size.height());
  if (!at) {
    return std::nullopt;
  }
  return gfx::PointF(static_cast<float>(at->x), static_cast<float>(at->y));
}

void AgentPage::FailOutside() {
  content::RenderWidgetHostView* view = GetWebContents().GetRenderWidgetHostView();
  const gfx::Size size = view ? view->GetViewBounds().size() : gfx::Size();
  const float scale = view ? view->GetDeviceScaleFactor() : 1;
  Fail(base::StrCat({"That point is outside the page, whose screenshot is ",
                     base::NumberToString(static_cast<int>(size.width() * scale)), " × ",
                     base::NumberToString(static_cast<int>(size.height() * scale)),
                     " pixels. Give x and y in the tab's latest screenshot."}));
}

void AgentPage::Hit() {
  std::optional<agent_point_rule::Pointed> pointed = agent_point_rule::Parse(job_->text, 2);
  if (!pointed) {
    pointed = agent_point_rule::Parse(job_->text, 4);
  }
  if (!pointed) {
    Fail(kPointUnread);
    return;
  }
  std::vector<gfx::PointF> points;
  for (size_t at = 0; at + 1 < pointed->numbers.size(); at += 2) {
    std::optional<gfx::PointF> point = PagePoint(pointed->numbers[at], pointed->numbers[at + 1]);
    if (!point) {
      FailOutside();
      return;
    }
    points.push_back(*point);
  }
  std::ranges::reverse(points);
  HitNext(std::move(points), base::ListValue());
}

void AgentPage::HitNext(std::vector<gfx::PointF> points, base::ListValue found) {
  if (points.empty()) {
    std::string json;
    base::JSONWriter::Write(base::DictValue().Set("at", std::move(found)), &json);
    Answer(std::move(json), false);
    return;
  }
  const gfx::PointF at = points.back();
  points.pop_back();
  HitAt(at, base::BindOnce(
                [](base::WeakPtr<AgentPage> page, std::vector<gfx::PointF> points,
                   base::ListValue found, Found hit) {
                  if (!page || !page->job_) {
                    return;
                  }
                  found.Append(base::DictValue()
                                   .Set("element", static_cast<double>(hit.element))
                                   .Set("role", hit.role)
                                   .Set("name", hit.name)
                                   .Set("password", hit.password)
                                   .Set("extension", hit.extension));
                  page->HitNext(std::move(points), std::move(found));
                },
                weak_factory_.GetWeakPtr(), std::move(points), std::move(found)));
}

void AgentPage::AtPoint() {
  const int action = job_->action;
  const bool drag = action == BC_AGENT_PAGE_DRAG;
  std::optional<agent_point_rule::Pointed> pointed =
      agent_point_rule::Parse(job_->text, drag ? 5 : 2);
  if (!pointed) {
    Fail(kPointUnread);
    return;
  }
  const std::vector<double>& numbers = pointed->numbers;
  const std::optional<gfx::PointF> at = PagePoint(numbers[0], numbers[1]);
  const std::optional<gfx::PointF> to =
      drag ? PagePoint(numbers[2], numbers[3]) : std::optional<gfx::PointF>();
  if (!at || (drag && !to)) {
    FailOutside();
    return;
  }
  if (Types(action)) {
    if (!job_->element) {
      Fail(kNothingTakesTyping);
      return;
    }
    job_->text = std::move(pointed->text);
  }
  const int64_t to_element = drag ? static_cast<int64_t>(numbers[4]) : 0;
  HitAt(*at, base::BindOnce(&AgentPage::AtPointFound, weak_factory_.GetWeakPtr(), *at, to,
                            to_element));
}

void AgentPage::AtPointFound(gfx::PointF at,
                             std::optional<gfx::PointF> to,
                             int64_t to_element,
                             Found found) {
  if (!job_) {
    return;
  }
  if (found.extension) {
    RefuseExtension(kExtensionCovers);
    return;
  }
  if (found.element != job_->element) {
    Fail(kPointChanged);
    return;
  }
  if (to) {
    HitAt(*to, base::BindOnce(
                   [](base::WeakPtr<AgentPage> page, gfx::PointF at, gfx::PointF to,
                      int64_t to_element, Found found) {
                     if (!page || !page->job_) {
                       return;
                     }
                     if (found.extension) {
                       page->RefuseExtension(kExtensionCovers);
                       return;
                     }
                     if (found.element != to_element) {
                       page->Fail(kPointChanged);
                       return;
                     }
                     page->PointAround(at);
                     page->Listen(base::BindOnce(&AgentPage::DragAt, page, at, to, 0));
                   },
                   weak_factory_.GetWeakPtr(), at, *to, to_element));
    return;
  }
  if (Types(job_->action)) {
    if (found.password) {
      FailPassword();
      return;
    }
    Type(job_->action == BC_AGENT_PAGE_TYPE_AT_SUBMIT);
    return;
  }
  PointAround(at);
  CheckShut(base::BindOnce(
      [](base::WeakPtr<AgentPage> page, gfx::PointF at) {
        if (page && page->job_) {
          page->Listen(base::BindOnce(&AgentPage::ClickAt, page, 0, at, size_t{0}));
        }
      },
      weak_factory_.GetWeakPtr(), at));
}

void AgentPage::PointAround(gfx::PointF at) {
  content::RenderWidgetHostView* view = GetWebContents().GetRenderWidgetHostView();
  const gfx::Size size = view ? view->GetViewBounds().size() : gfx::Size();
  const double zoom = PageZoom(GetWebContents());
  if (size.IsEmpty() || !(zoom > 0)) {
    return;
  }
  const agent_point_rule::Square square = agent_point_rule::Around(
      {at.x(), at.y()}, kPointSquare, size.width() / zoom, size.height() / zoom);
  Point(gfx::RectF(static_cast<float>(square.x), static_cast<float>(square.y),
                   static_cast<float>(square.side), static_cast<float>(square.side)));
}

void AgentPage::DragAt(gfx::PointF from, gfx::PointF to, int step) {
  // Moved to the start, pressed there, moved in steps with the button held, released at the end:
  // as a hand drags, so pages that follow the pointer see the way between.
  if (!job_) {
    return;
  }
  const int last = kDragSteps + 2;
  if (step > last) {
    Settle();
    return;
  }
  base::OnceClosure next =
      base::BindOnce(&AgentPage::DragAt, weak_factory_.GetWeakPtr(), from, to, step + 1);
  if (step == 0) {
    Mouse("mouseMoved", from, 0, std::move(next));
    return;
  }
  if (step == 1) {
    job_->sent = true;
    Mouse("mousePressed", from, 0, std::move(next));
    return;
  }
  if (step == last) {
    Mouse("mouseReleased", to, 0, std::move(next));
    return;
  }
  const float done = static_cast<float>(step - 1) / kDragSteps;
  const gfx::PointF between(from.x() + (to.x() - from.x()) * done,
                            from.y() + (to.y() - from.y()) * done);
  Mouse("mouseMoved", between, 0, std::move(next), /*held=*/true);
}

bool AgentPage::KeysInExtension() {
  content::RenderFrameHost* focused = GetWebContents().GetFocusedFrame();
  return focused && !IsWebFrame(focused);
}

bool AgentPage::ShowsInterstitial(content::WebContents* contents) {
  auto* helper =
      contents ? security_interstitials::SecurityInterstitialTabHelper::FromWebContents(contents)
               : nullptr;
  return helper && helper->IsDisplayingInterstitial();
}

void AgentPage::RefuseOnInterstitial(const char* agent,
                                     bc_id tab,
                                     const char* action,
                                     const std::string& why) {
  LOG(ERROR) << "browser: agent " << (agent ? agent : "") << " " << action << " on " << tab
             << " refused: a certificate or Safe Browsing warning";
  if (Host().agent_activity) {
    const bc_agent_activity entry = {
        .agent = agent ? agent : "",
        .tab = tab,
        .action = action,
        .refused = why.c_str(),
    };
    Host().agent_activity(Host().context, &entry);
  }
}

void AgentPage::RefuseExtension(std::string why) {
  static constexpr std::pair<int, const char*> kActions[] = {
      {BC_AGENT_PAGE_CLICK, "click"},           {BC_AGENT_PAGE_TYPE, "type"},
      {BC_AGENT_PAGE_TYPE_SUBMIT, "type"},      {BC_AGENT_PAGE_KEY, "press_key"},
      {BC_AGENT_PAGE_SCROLL_DOWN, "scroll"},    {BC_AGENT_PAGE_SCROLL_UP, "scroll"},
      {BC_AGENT_PAGE_SELECT, "select_option"},  {BC_AGENT_PAGE_CLICK_AT, "click"},
      {BC_AGENT_PAGE_TYPE_AT, "type"},          {BC_AGENT_PAGE_TYPE_AT_SUBMIT, "type"},
      {BC_AGENT_PAGE_DRAG, "drag"},
  };
  const char* action = "click";
  for (const auto& [each, name] : kActions) {
    if (job_ && job_->action == each) {
      action = name;
    }
  }
  const Space* space = Space::Holding(tab_);
  if (space && space->agent() && Host().agent_activity) {
    const bc_agent_activity entry = {
        .agent = space->agent()->id.c_str(),
        .tab = tab_,
        .action = action,
        .refused = why.c_str(),
    };
    Host().agent_activity(Host().context, &entry);
  }
  Fail(std::move(why));
}

void AgentPage::AppRefused(content::WebContents* contents, const GURL& url) {
  AgentPage* page = contents ? FromWebContents(contents) : nullptr;
  if (!page || !page->job_) {
    return;
  }
  page->app_link_ = url;
  page->app_name_.clear();
  base::ThreadPool::PostTaskAndReplyWithResult(
      FROM_HERE, {base::MayBlock(), base::TaskPriority::USER_VISIBLE},
      base::BindOnce(&shell_integration::GetApplicationNameForScheme, url),
      base::BindOnce(
          [](base::WeakPtr<AgentPage> page, const GURL& url, const std::u16string& name) {
            if (page && page->app_link_ == url) {
              page->app_name_ = name;
            }
          },
          page->weak_factory_.GetWeakPtr(), url));
}

void AgentPage::Answer(std::string text, bool error, bc_agent_failure failure) {
  if (!job_) {
    return;
  }
  if (std::optional<GURL> app = std::exchange(app_link_, std::nullopt); app && !error) {
    const std::string opens = app_name_.empty() ? "an app" : base::UTF16ToUTF8(app_name_);
    text = base::StrCat({"That link opens ", opens, " (", app->GetScheme(),
                         ":), outside the browser, and agents can't open apps. ",
                         "The tab stayed on “", base::UTF16ToUTF8(GetWebContents().GetTitle()),
                         "”. Ask the user, or use the page's web link if it has one."});
    error = true;
  }
  app_name_.clear();
  const uint64_t request = job_->request;
  if (job_->sign_in && !job_->sign_in->fields.empty()) {
    EmptySignIn(job_->sign_in->document, std::exchange(job_->sign_in->fields, {}),
                base::DoNothing());
  }
  base::OnceCallback<void(bool)> put = std::move(job_->put);
  job_.reset();
  limit_.Ended();
  working_.RunAndReset();
  frames_.clear();
  EndChoosing();
  wheel_.reset();
  wait_.Stop();
  loaded_.Reset();
  Unlisten();
  const bool taken = std::exchange(taken_, false);
  if (put) {
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce(std::move(put), !error));
  } else if (taken) {
  } else if (download_starting_.IsRunning()) {
    AnswerHeld();
    held_ = Held{request, std::move(text), error, failure};
  } else {
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce(&Report, tab_, request, std::move(text), error, failure));
  }
  Next();
  if (!job_) {
    rest_.Start(FROM_HERE, kRest,
                base::BindOnce([](AgentPage* page) { page->drawing_.RunAndReset(); },
                               base::Unretained(this)));
  }
}

void AgentPage::Fail(std::string why, bc_agent_failure failure) {
  Answer(std::move(why), true, failure);
}

void AgentPage::EndWaiting(std::string why, std::optional<std::string> unstarted) {
  client_.DropReplies();
  std::deque<Job> queued = unstarted ? std::exchange(jobs_, {}) : std::deque<Job>();
  Fail(std::move(why));
  for (Job& job : queued) {
    Owe(job, *unstarted);
  }
}

void AgentPage::Owe(Job& job, const std::string& why, bc_agent_failure failure) {
  if (job.put) {
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce(std::move(job.put), false));
    return;
  }
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(&Report, tab_, job.request, why, true, failure));
}

void AgentPage::DialogShown(bc_id tab, int kind) {
  content::WebContents* contents = Tab::FromId(tab);
  AgentPage* page = contents ? FromWebContents(contents) : nullptr;
  if (!page) {
    return;
  }
  std::string_view what;
  switch (kind) {
    case BC_DIALOG_ALERT:
      what = "an alert";
      break;
    case BC_DIALOG_CONFIRM:
      what = "a confirm dialog";
      break;
    case BC_DIALOG_PROMPT:
      what = "a prompt dialog";
      break;
    case BC_DIALOG_LEAVE:
      what = "a dialog asking whether to leave it";
      break;
    case BC_DIALOG_SIGN_IN:
      what = "a dialog asking for a user name and password";
      break;
    case BC_DIALOG_OPEN_APP:
      what = "a dialog asking to open another app";
      break;
    default:
      what = "a dialog";
  }
  page->limit_.DialogShown(what);
}

void AgentPage::AnswerHeld() {
  if (std::optional<Held> held = std::exchange(held_, std::nullopt)) {
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce(&Report, tab_, held->request, std::move(held->text), held->error,
                                  held->failure));
  }
}

void AgentPage::LetGo() {
  using secure_connections_rule::AtClose;
  static constexpr char kEnded[] = "The agent's session with the tab ended.";
  std::deque<Job> owed = std::exchange(jobs_, {});
  AtClose told = AtClose::kTabEnded;
  const bool closing = std::exchange(closing_not_secure_, false);
  if (job_ && !std::exchange(taken_, false)) {
    told = secure_connections_rule::ToldAtClose(
        closing, true,
        {.went = job_->sent,
         .waits = job_->action == BC_AGENT_PAGE_QUIET,
         .asked = job_->asked});
    owed.push_front(*std::move(job_));
  }
  job_.reset();
  limit_.Ended();
  working_.RunAndReset();
  download_starting_.Stop();
  AnswerHeld();
  for (Job& job : owed) {
    switch (std::exchange(told, AtClose::kTabEnded)) {
      case AtClose::kTabEnded:
        Owe(job, kEnded);
        break;
      case AtClose::kWent:
        base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
            FROM_HERE,
            base::BindOnce(&Report, tab_, job.request,
                           std::string(secure_connections_rule::kClosedAnswer), false,
                           BC_AGENT_FAILURE_NONE));
        break;
      case AtClose::kWentOn:
        Owe(job, kEnded, BC_AGENT_FAILURE_WENT_ON_NOT_SECURE);
        break;
    }
  }
  AgentFileField::TabEnded(tab_);
  weak_factory_.InvalidateWeakPtrs();
  typed_.clear();
  asked_ = {};
  acted_ = false;
  pictures_ = 0;
  wheel_.reset();
  wait_.Stop();
  rest_.Stop();
  loaded_.Reset();
  EndChoosing();
  drawing_.RunAndReset();
  Detach();
  Unlisten();
}

int AgentPage::SlotOf(content::RenderFrameHost* frame) {
  while (frame->GetParent() && !frame->IsCrossProcessSubframe()) {
    frame = frame->GetParent();
  }
  if (!frame->GetParent()) {
    return frame == GetWebContents().GetPrimaryMainFrame() && client_.attached() ? 0 : -1;
  }
  const std::string id = frame->GetDevToolsFrameToken().ToString();
  for (size_t slot = 1; slot < targets_.size(); ++slot) {
    if (targets_[slot].frame == id) {
      return targets_[slot].session.empty() ? -1 : static_cast<int>(slot);
    }
  }
  return -1;
}

content::RenderFrameHost* AgentPage::FrameOf(int slot) {
  if (slot <= 0 || static_cast<size_t>(slot) >= targets_.size()) {
    return nullptr;
  }
  content::RenderFrameHost* found = nullptr;
  GetWebContents().GetPrimaryMainFrame()->ForEachRenderFrameHost(
      [this, slot, &found](content::RenderFrameHost* host) {
        if (host->GetDevToolsFrameToken().ToString() == targets_[slot].frame) {
          found = host;
        }
      });
  return found;
}

void AgentPage::Send(const char* method, base::DictValue params, Reply reply, int slot) {
  if (!client_.attached()) {
    if (!client_.Attach()) {
      std::move(reply).Run(nullptr);
      return;
    }
    targets_.assign(1, Target());
    AutoAttach(0);
  }
  if (slot < 0 || static_cast<size_t>(slot) >= targets_.size() ||
      (slot && targets_[slot].session.empty())) {
    std::move(reply).Run(nullptr);
    return;
  }
  limit_.Sent();
  client_.Send(method, std::move(params),
               base::BindOnce(&AgentPage::Replied, base::Unretained(this), std::move(reply)),
               slot ? std::string_view(targets_[slot].session) : std::string_view());
}

void AgentPage::Replied(Reply reply, const base::DictValue* result) {
  limit_.Replied(client_.pending());
  std::move(reply).Run(result);
}

void AgentPage::AutoAttach(int slot) {
  if (!client_.attached()) {
    return;
  }
  Send("Target.setAutoAttach", AutoAttaching(), base::DoNothing(), slot);
}

void AgentPage::Detach() {
  targets_.clear();
  frames_.clear();
  client_.Detach();
}

void AgentPage::Dispatched(const std::string& method,
                           const base::DictValue& params,
                           const std::string& from) {
  const std::string* session = params.FindString("sessionId");
  if (session && method == "Target.attachedToTarget") {
    Attached(*session, params);
  } else if (session && method == "Target.detachedFromTarget") {
    Detached(*session);
  } else if (listening_ && method.starts_with("Network.")) {
    Heard(from, method, params);
  } else if (method == "Log.entryAdded") {
    const auto target = std::ranges::find(targets_, from, &Target::session);
    if (target == targets_.end() || !target->logging) {
      return;
    }
    const std::string* source = params.FindStringByDottedPath("entry.source");
    const std::string* text = params.FindStringByDottedPath("entry.text");
    if (source && *source == "other" && text && *text == kKeyRefused) {
      keys_refused_ = true;
    }
  }
}

void AgentPage::Closed() {
  targets_.clear();
  limit_.Replied(0);
}

void AgentPage::Attached(const std::string& session, const base::DictValue& event) {
  const std::string* frame = event.FindStringByDottedPath("targetInfo.targetId");
  const std::string* type = event.FindStringByDottedPath("targetInfo.type");
  if (!frame || !type || *type != "iframe") {
    return;
  }
  auto target = std::ranges::find(targets_, *frame, &Target::frame);
  if (target == targets_.end()) {
    targets_.push_back({*frame, std::string()});
    target = targets_.end() - 1;
  }
  target->session = session;
  target->logging = false;
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(
                     [](base::WeakPtr<AgentPage> page, int slot) {
                       if (!page) {
                         return;
                       }
                       page->AutoAttach(slot);
                       if (page->listening_) {
                         page->Log(slot, base::DoNothing());
                         page->Send("Network.enable", Hearing(), base::DoNothing(), slot);
                       }
                     },
                     weak_factory_.GetWeakPtr(), static_cast<int>(target - targets_.begin())));
}

void AgentPage::Detached(const std::string& session) {
  auto target = std::ranges::find(targets_, session, &Target::session);
  if (target == targets_.end()) {
    return;
  }
  const std::string ended = std::exchange(target->session, std::string());
  target->logging = false;
  client_.FailSession(ended);
}

void AgentPage::DidStopLoading() {
  if (loaded_) {
    wait_.Stop();
    std::move(loaded_).Run();
  } else if (settling_) {
    Quiet();
  }
}

void AgentPage::DidFinishNavigation(content::NavigationHandle* navigation) {
  if (navigation->IsInPrimaryMainFrame() && navigation->HasCommitted() &&
      !navigation->IsSameDocument()) {
    typed_.clear();
  }
  if (navigation->IsInPrimaryMainFrame() && navigation->HasCommitted() && job_ && loaded_ &&
      job_->action == BC_AGENT_PAGE_QUIET && !listening_ && IsWebPage()) {
    Listen(base::DoNothing());
  }
  if (navigation->IsDownload() && job_) {
    download_starting_.Start(FROM_HERE, kDownloadStart,
                             base::BindOnce(&AgentPage::AnswerHeld, base::Unretained(this)));
  }
}

void AgentPage::WebContentsDestroyed() {
  LetGo();
}

void AgentPage::FileField() {
  if (!job_->element) {
    Fail("upload needs a file field element from snapshot.");
    return;
  }
  ReadField(
      SlotOfElement(job_->element), NodeOfElement(job_->element),
      base::BindOnce(
          [](base::WeakPtr<AgentPage> page, std::optional<FileFieldNow> now, std::string label) {
            if (!page || !page->job_) {
              return;
            }
            if (!now || !now->in_page) {
              page->Fail(kFieldGone);
              return;
            }
            if (std::optional<std::string> refused = FileFieldRefusal(now->facts)) {
              page->Fail(*std::move(refused));
              return;
            }
            if (std::optional<std::string> refused = FileFieldPlaceRefusal(now->place)) {
              page->Fail(*std::move(refused));
              return;
            }
            content::RenderFrameHost* frame = page->FrameById(now->place.frame);
            if (!frame || !IsWebFrame(frame)) {
              page->Fail(kFieldGone);
              return;
            }
            std::string site(frame->GetLastCommittedOrigin().host());
            if (base::StartsWith(site, "www.")) {
              site.erase(0, 4);
            }
            const bool many = FileFieldTakesMany(now->facts);
            const bc_id field = AgentFileField::Shown(page->tab_, page->job_->element, *frame,
                                                      now->place, many,
                                                      FileFieldAccepts(now->facts));
            if (!field) {
              page->Fail(kFieldGone);
              return;
            }
            std::optional<std::string> answer = base::WriteJson(
                base::DictValue()
                    .Set("field", static_cast<double>(field))
                    .Set("label", std::move(label))
                    .Set("site", std::move(site))
                    .Set("many", many));
            page->Answer(answer.value_or(std::string()), !answer);
          },
          weak_factory_.GetWeakPtr()));
}

bool AgentPage::SignInTarget::Current() const {
  auto* frame = document.AsRenderFrameHostIfValid();
  return frame && frame->IsInPrimaryMainFrame() && frame->GetLastCommittedURL() == url;
}

void AgentPage::SignIn() {
  if (!job_->element || SlotOfElement(job_->element) || !job_->sign_in->Current()) {
    std::fill(job_->text.begin(), job_->text.end(), '\0');
    FailSignIn();
    return;
  }
  FillSignIn(&GetWebContents(), NodeOfElement(job_->element), std::exchange(job_->text, {}),
             base::BindOnce(
                 [](base::WeakPtr<AgentPage> page, uint64_t request,
                    content::WeakDocumentPtr document, std::vector<int64_t> filled, bool no_login) {
                   if (!page || !page->job_ || page->job_->request != request) {
                     EmptySignIn(document, std::move(filled), base::DoNothing());
                     return;
                   }
                   page->job_->sign_in->fields = std::move(filled);
                   if (!page->job_->sign_in->Current()) {
                     page->FailSignIn();
                     return;
                   }
                   if (no_login) {
                     page->Fail("The profile has no saved login for this page.",
                                BC_AGENT_FAILURE_NO_SAVED_LOGIN);
                     return;
                   }
                   if (page->job_->sign_in->fields.empty()) {
                     page->FailSignIn();
                     return;
                   }
                   const int64_t password = page->job_->sign_in->fields.back();
                   page->Listen(base::BindOnce(&AgentPage::SubmitSignIn, page, request, password));
                 },
                 weak_factory_.GetWeakPtr(), job_->request, job_->sign_in->document));
}

void AgentPage::SubmitSignIn(uint64_t request, int64_t password) {
  if (!job_ || job_->request != request) {
    return;
  }
  if (!job_->sign_in->Current()) {
    FailSignIn();
    return;
  }
  if (content::RenderWidgetHostView* view = GetWebContents().GetRenderWidgetHostView()) {
    view->GetRenderWidgetHost()->Focus();
  }
  Send("DOM.focus", base::DictValue().Set("backendNodeId", static_cast<int>(password)),
       base::BindOnce(
           [](base::WeakPtr<AgentPage> page, uint64_t request, const base::DictValue* focused) {
             if (!page || !page->job_ || page->job_->request != request) {
               return;
             }
             if (!focused || !page->job_->sign_in->Current()) {
               page->FailSignIn();
               return;
             }
             page->job_->sign_in->submitted = true;
             page->PressKey("Enter", base::BindOnce(&AgentPage::Settle, page));
           },
           weak_factory_.GetWeakPtr(), request));
}

void AgentPage::FailSignIn() {
  Fail("The browser didn't sign in on this page.", BC_AGENT_FAILURE_NOT_SIGNED_IN);
}

void AgentPage::FillField() {
  const int slot = SlotOfElement(job_->element);
  const int node = NodeOfElement(job_->element);
  ReadField(
      slot, node,
      base::BindOnce(
          [](base::WeakPtr<AgentPage> page, int slot, int node, std::optional<FileFieldNow> now,
             std::string) {
            if (!page || !page->job_) {
              return;
            }
            if (!now || !std::move(page->job_->lands).Run(*now)) {
              page->Fail(kFieldGone);
              return;
            }
            base::ListValue files;
            for (const std::string& file : page->job_->files) {
              files.Append(file);
            }
            page->Send("DOM.setFileInputFiles",
                       base::DictValue().Set("files", std::move(files)).Set("backendNodeId", node),
                       base::BindOnce(
                           [](base::WeakPtr<AgentPage> page, const base::DictValue* result) {
                             if (page && page->job_) {
                               page->Answer(std::string(), !result);
                             }
                           },
                           page),
                       slot);
          },
          weak_factory_.GetWeakPtr(), slot, node));
}

void AgentPage::ReadField(int slot, int node, FieldRead then) {
  Send(
      "DOM.describeNode", base::DictValue().Set("backendNodeId", node),
      base::BindOnce(
          [](base::WeakPtr<AgentPage> page, int slot, int node, FieldRead then,
             const base::DictValue* described) {
            const base::DictValue* found = described ? described->FindDict("node") : nullptr;
            if (!page || !found) {
              std::move(then).Run(std::nullopt, std::string());
              return;
            }
            FileFieldNow now;
            if (const std::string* name = found->FindString("nodeName")) {
              now.facts.name = *name;
            }
            if (const base::ListValue* attributes = found->FindList("attributes")) {
              for (const base::Value& each : *attributes) {
                now.facts.attributes.push_back(each.is_string() ? each.GetString() : "");
              }
            }
            page->Send(
                "Accessibility.getPartialAXTree",
                base::DictValue().Set("backendNodeId", node).Set("fetchRelatives", true),
                base::BindOnce(
                    [](base::WeakPtr<AgentPage> page, int slot, FileFieldNow now, FieldRead then,
                       const base::DictValue* tree) {
                      if (!page) {
                        std::move(then).Run(std::nullopt, std::string());
                        return;
                      }
                      const base::ListValue* nodes = tree ? tree->FindList("nodes") : nullptr;
                      const base::DictValue* first =
                          nodes && !nodes->empty() ? nodes->front().GetIfDict() : nullptr;
                      const std::string* name =
                          first ? first->FindStringByDottedPath("name.value") : nullptr;
                      std::string label = name ? *name : std::string();
                      now.in_page = nodes && nodes->size() > 1;
                      std::optional<double> document;
                      for (size_t i = 1; nodes && i < nodes->size() && !document; ++i) {
                        const base::DictValue* each = (*nodes)[i].GetIfDict();
                        const std::string* role =
                            each ? each->FindStringByDottedPath("role.value") : nullptr;
                        if (role && *role == "RootWebArea") {
                          document = each->FindDouble("backendDOMNodeId");
                        }
                      }
                      auto placed = base::BindOnce(
                          [](base::WeakPtr<AgentPage> page, FileFieldNow now, std::string label,
                             FieldRead then, std::string frame) {
                            if (frame.empty()) {
                              std::move(then).Run(std::move(now), std::move(label));
                              return;
                            }
                            content::RenderFrameHost* host =
                                page ? page->FrameById(frame) : nullptr;
                            if (!host) {
                              std::move(then).Run(std::nullopt, std::string());
                              return;
                            }
                            now.place = {std::move(frame),
                                         host->GetLastCommittedOrigin().Serialize()};
                            std::move(then).Run(std::move(now), std::move(label));
                          },
                          page, std::move(now), std::move(label), std::move(then));
                      if (!document) {
                        std::move(placed).Run(std::string());
                        return;
                      }
                      page->Send(
                          "DOM.describeNode",
                          base::DictValue()
                              .Set("backendNodeId", static_cast<int>(*document))
                              .Set("depth", 1),
                          base::BindOnce(
                              [](base::OnceCallback<void(std::string)> placed,
                                 const base::DictValue* described) {
                                const base::ListValue* children =
                                    described ? described->FindListByDottedPath("node.children")
                                              : nullptr;
                                std::vector<DocumentChild> each;
                                for (size_t i = 0; children && i < children->size(); ++i) {
                                  const base::DictValue* child = (*children)[i].GetIfDict();
                                  if (!child) {
                                    continue;
                                  }
                                  const std::string* name = child->FindString("nodeName");
                                  const std::string* local = child->FindString("localName");
                                  const std::string* id = child->FindString("frameId");
                                  each.push_back({
                                      .type = child->FindInt("nodeType").value_or(0),
                                      .name = name ? *name : std::string(),
                                      .local_name = local ? *local : std::string(),
                                      .frame = id ? *id : std::string(),
                                      .holds_document = child->Find("contentDocument") != nullptr,
                                  });
                                }
                                std::move(placed).Run(DocumentFrame(each));
                              },
                              std::move(placed)),
                          slot);
                    },
                    page, slot, std::move(now), std::move(then)),
                slot);
          },
          weak_factory_.GetWeakPtr(), slot, node, std::move(then)),
      slot);
}

content::RenderFrameHost* AgentPage::FrameById(const std::string& id) {
  content::RenderFrameHost* found = nullptr;
  if (id.empty()) {
    return found;
  }
  GetWebContents().GetPrimaryMainFrame()->ForEachRenderFrameHost(
      [&found, &id](content::RenderFrameHost* each) {
        if (each->GetDevToolsFrameToken().ToString() == id) {
          found = each;
        }
      });
  return found;
}

WEB_CONTENTS_USER_DATA_KEY_IMPL(AgentPage);

}
