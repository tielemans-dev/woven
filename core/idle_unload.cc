#include "browser_core/idle_unload.h"

#include <cstdint>
#include <optional>
#include <utility>
#include <vector>

#include "base/functional/callback.h"
#include "base/logging.h"
#include "base/memory/memory_pressure_level.h"
#include "base/memory/memory_pressure_listener.h"
#include "base/no_destructor.h"
#include "base/task/task_traits.h"
#include "browser_core/idle_check.h"
#include "browser_core/session.h"
#include "browser_core/space.h"
#include "browser_core/tab.h"
#include "browser_core/window.h"
#include "chrome/browser/devtools/devtools_window.h"
#include "chrome/browser/lifetime/browser_shutdown.h"
#include "chrome/browser/performance_manager/policies/cannot_discard_reason.h"
#include "chrome/browser/performance_manager/policies/discard_eligibility_policy.h"
#include "chrome/browser/profiles/profile.h"
#include "components/performance_manager/public/graph/page_node.h"
#include "components/performance_manager/public/performance_manager.h"
#include "content/public/browser/browser_task_traits.h"
#include "content/public/browser/browser_thread.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/web_contents.h"
#include "third_party/blink/public/mojom/frame/sudden_termination_disabler_type.mojom-shared.h"

namespace browser_core {

namespace {

using performance_manager::PerformanceManager;
using performance_manager::policies::CannotDiscardReason;
using performance_manager::policies::DiscardEligibilityPolicy;
using DiscardReason = DiscardEligibilityPolicy::DiscardReason;

constexpr base::TimeDelta kUnloadAfter = base::Hours(2);

bool g_aged = false;

UnloadFacts FactsOf(const Tab& tab, DiscardReason reason) {
  UnloadFacts facts;
  content::WebContents* contents = tab.web_contents();
  const Space* space = Space::Holding(tab.id());
  facts.closing = !contents;
  facts.shown = Window::Showing(tab.id()) || Window::Picturing(tab.id());
  facts.private_window = !tab.profile() || tab.profile()->IsOffTheRecord();
  facts.agents = space && space->agent();
  facts.system_page = tab.system_page();
  facts.has_page = Tab::Loaded(tab.id());
  if (!facts.has_page || !MayUnload(facts)) {
    return facts;
  }
  facts.devtools_open = DevToolsWindow::GetInstanceForInspectedWebContents(contents) != nullptr;
  contents->ForEachRenderFrameHost([&facts](content::RenderFrameHost* frame) {
    facts.asks_before_leaving =
        facts.asks_before_leaving ||
        frame->GetSuddenTerminationDisablerState(
            blink::mojom::SuddenTerminationDisablerType::kBeforeUnloadHandler);
  });
  if (!MayUnload(facts)) {
    return facts;
  }
  DiscardEligibilityPolicy* policy =
      DiscardEligibilityPolicy::GetFromGraph(PerformanceManager::GetGraph());
  base::WeakPtr<performance_manager::PageNode> page =
      PerformanceManager::GetPrimaryPageNodeForWebContents(contents);
  if (!policy || !page) {
    facts.chrome_keeps = true;
    return facts;
  }
  facts.in_call = page->UsesWebRTC();
  if (facts.in_call) {
    return facts;
  }
  std::vector<CannotDiscardReason> reasons;
  policy->CanDiscardWithCustomRecentVisibilityWindow(
      page.get(), reason, base::TimeDelta(), &reasons);
  std::erase(reasons, CannotDiscardReason::kActiveTab);
  facts.chrome_keeps = !reasons.empty();
  return facts;
}

class CoreHost : public IdleCheck::Host {
 public:
  void Post(base::OnceClosure task) override {
    content::GetUIThreadTaskRunner({base::TaskPriority::BEST_EFFORT})
        ->PostTask(FROM_HERE, std::move(task));
  }
  bool On() override {
    return UserSettings().unload_idle_tabs && !browser_shutdown::IsTryingToQuit();
  }
  std::vector<uint64_t> Tabs() override {
    std::vector<uint64_t> tabs;
    for (const Tab* tab : Tab::All()) {
      tabs.push_back(tab->id());
    }
    return tabs;
  }
  std::optional<base::Time> LastSeen(uint64_t id) override {
    const Tab* tab = Tab::Get(id);
    return tab ? std::make_optional(tab->last_seen()) : std::nullopt;
  }
  void Unload(uint64_t id) override {
    Tab* tab = Tab::Get(id);
    if (tab && MayUnload(FactsOf(*tab, DiscardReason::PROACTIVE))) {
      tab->Unload();
    }
  }
  void Checked() override {
    if (g_aged) {
      LOG(ERROR) << "browser: idle tabs checked";
    }
  }
};

IdleCheck& Check() {
  static base::NoDestructor<CoreHost> host;
  static base::NoDestructor<IdleCheck> check(*host, kUnloadAfter);
  return *check;
}

class PressureListener : public base::MemoryPressureListener {
 public:
  PressureListener() = default;

 private:
  void OnMemoryPressure(base::MemoryPressureLevel level) override {
    if (!UnloadsUnderPressure(level) || !UserSettings().unload_idle_tabs ||
        browser_shutdown::IsTryingToQuit()) {
      return;
    }
    std::vector<std::pair<uint64_t, base::Time>> tabs;
    for (const Tab* tab : Tab::All()) {
      tabs.emplace_back(tab->id(), tab->last_seen());
    }
    std::optional<uint64_t> pick = PickUnderPressure(std::move(tabs), [](uint64_t id) {
      const Tab* tab = Tab::Get(id);
      return tab ? FactsOf(*tab, DiscardReason::URGENT) : UnloadFacts{.closing = true};
    });
    if (Tab* tab = pick ? Tab::Get(*pick) : nullptr) {
      tab->Unload();
    }
  }

  base::MemoryPressureListenerRegistration registration_{
      base::MemoryPressureListenerTag::kBackgroundTabLoadingPolicy, this};
};

}

void UnloadIdleTabsSoon() {
  static base::NoDestructor<PressureListener> listener;
  Check().Ask();
}

void AgeTabsForTesting(base::TimeDelta by) {
  g_aged = true;
  for (Tab* tab : Tab::All()) {
    tab->set_last_seen(tab->last_seen() - by);
  }
}

}
