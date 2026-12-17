#include <algorithm>
#include <array>
#include <cstdint>
#include <iterator>
#include <optional>
#include <string>
#include <vector>

#include "base/compiler_specific.h"
#include "base/containers/span.h"
#include "base/functional/bind.h"
#include "base/functional/callback_helpers.h"
#include "base/numerics/safe_conversions.h"
#include "base/task/single_thread_task_runner.h"
#include "browser_core/agent_autofill.h"
#include "browser_core/agent_close.h"
#include "browser_core/agent_file_field.h"
#include "browser_core/agent_interstitial_rule.h"
#include "browser_core/agent_page.h"
#include "browser_core/agent_permissions.h"
#include "browser_core/agent_request.h"
#include "browser_core/agent_session.h"
#include "browser_core/agent_space_rule.h"
#include "browser_core/agent_tabs_close.h"
#include "browser_core/agent_tabs_close_rule.h"
#include "browser_core/api_internal.h"
#include "browser_core/arrange.h"
#include "browser_core/arrange_rule.h"
#include "browser_core/card_video.h"
#include "browser_core/favorites.h"
#include "browser_core/handed.h"
#include "browser_core/handed_give_rule.h"
#include "browser_core/host.h"
#include "browser_core/page_dialog.h"
#include "browser_core/page_log.h"
#include "browser_core/pdf_reads.h"
#include "browser_core/permission_question.h"
#include "browser_core/point.h"
#include "browser_core/profiles.h"
#include "browser_core/public/browser_core.h"
#include "browser_core/session.h"
#include "browser_core/tab.h"
#include "browser_core/window.h"
#include "build/build_config.h"
#include "chrome/browser/devtools/devtools_window.h"
#include "chrome/browser/download/download_prefs.h"
#include "chrome/browser/picture_in_picture/picture_in_picture_window_manager.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/ui/browser_commands.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "chrome/browser/ui/navigator/browser_navigator_params.h"
#include "chrome/browser/ui/navigator/browser_navigator_params_utils.h"
#include "components/tabs/public/tab_interface.h"
#include "components/zoom/page_zoom.h"
#include "components/zoom/zoom_controller.h"
#include "content/public/browser/navigation_handle.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/web_contents.h"
#include "content/public/browser/web_contents_capability_type.h"
#include "ui/base/clipboard/clipboard.h"
#include "url/gurl.h"

namespace {

bool UsesDevice(content::WebContents* contents) {
  using Kind = content::WebContentsCapabilityType;
  return contents &&
         std::ranges::any_of(std::array{Kind::kUSB, Kind::kBluetoothConnected,
                                        Kind::kBluetoothScanning, Kind::kHID, Kind::kSerial},
                             [&](Kind kind) { return contents->IsCapabilityActive(kind); });
}

browser_core::Space* ShowingFavorite(bc_id tab) {
  const auto shows = [tab](const browser_core::Space* space) {
    return space && !space->agent() && !space->own() &&
           browser_core::Favorites::ShownIn(tab, *space);
  };
  const browser_core::Window* window = browser_core::Window::Holding(tab);
  if (browser_core::Space* shown = window ? browser_core::Space::FromId(window->space()) : nullptr;
      shows(shown)) {
    return shown;
  }
  const std::vector<browser_core::Space*> spaces = browser_core::Space::All();
  auto it = std::ranges::find_if(spaces, shows);
  return it == spaces.end() ? nullptr : *it;
}

std::string FolderOf(bc_id profile_id) {
  return profile_id ? browser_core::ProfileDir(profile_id)
                    : browser_core::DirOf(browser_core::StartProfile());
}

browser_core::Space* AgentSpace(std::string_view agent, std::string_view profile) {
  const std::vector<browser_core::Space*> all = browser_core::Space::All();
  std::vector<browser_core::agent_space_rule::AgentSpace> spaces;
  spaces.reserve(all.size());
  for (browser_core::Space* each : all) {
    const std::string_view agent_id =
        each->agent() ? std::string_view(each->agent()->id) : std::string_view();
    spaces.push_back({.agent = agent_id, .profile = each->profile()});
  }
  const int at = browser_core::agent_space_rule::AgentSpaceIn(spaces, agent, profile);
  return at < 0 ? nullptr : all[static_cast<size_t>(at)];
}

browser_core::agent_space_rule::Session SessionOf(const browser_core::Space* space) {
  using browser_core::agent_space_rule::Session;
  return !space ? Session::kNone
                : (space->private_session() ? Session::kPrivate : Session::kProfiles);
}

browser_core::Window* HostOf(const browser_core::Space& space) {
  const std::vector<browser_core::Window*> all = browser_core::Window::All();
  std::vector<browser_core::agent_space_rule::HostWindow> windows;
  windows.reserve(all.size());
  for (const browser_core::Window* each : all) {
    const browser_core::Space* shown = browser_core::Space::FromId(each->space());
    windows.push_back({.private_window = each->off_the_record(),
                       .own = each->own_space(),
                       .closing = each->closing(),
                       .of_the_profile = shown && shown->profile() == space.profile(),
                       .shows_the_space = each->space() == space.id()});
  }
  const int at = browser_core::agent_space_rule::HostIn(windows, SessionOf(&space));
  return at < 0 ? nullptr : all[static_cast<size_t>(at)];
}

}

using browser_core::api::ClosePictureInPicture;
using browser_core::api::CopyString;
using browser_core::api::FollowInTab;

bc_id bc_space_create_for_agent(const char* name,
                                const char* agent,
                                const char* agent_name,
                                bc_id profile) {
  const std::string dir = FolderOf(profile);
  if (!agent || !*agent || !agent_name || !*agent_name || dir.empty()) {
    return 0;
  }
  browser_core::Space* own = AgentSpace(agent, dir);
  switch (browser_core::agent_space_rule::MakingIn(
      SessionOf(own), browser_core::agent_space_rule::Session::kProfiles)) {
    case browser_core::agent_space_rule::Making::kGivesItsOwn:
      return own->id();
    case browser_core::agent_space_rule::Making::kRefuses:
      return 0;
    case browser_core::agent_space_rule::Making::kMakes:
      break;
  }
  browser_core::Space* space = browser_core::Space::Create(
      name ? name : "", 0, browser_core::Space::Agent{.id = agent, .name = agent_name});
  space->SetProfile(dir);
  browser_core::LoadProfiles({dir}, base::DoNothing());
  return space->id();
}

bc_id bc_space_create_for_agent_private(const char* name,
                                        const char* agent,
                                        const char* agent_name,
                                        bc_id like) {
  const browser_core::Space* window_space = browser_core::Space::FromId(like);
  if (!agent || !*agent || !agent_name || !*agent_name || !window_space ||
      !window_space->own() || !window_space->off_the_record()) {
    return 0;
  }
  const std::string& dir = window_space->profile();
  Profile* profile = browser_core::ProfileFor(dir);
  if (!profile || browser_core::DirOf(profile) != dir || !browser_core::PrivateProfileOf(profile)) {
    return 0;
  }
  browser_core::Space* own = AgentSpace(agent, dir);
  switch (browser_core::agent_space_rule::MakingIn(
      SessionOf(own), browser_core::agent_space_rule::Session::kPrivate)) {
    case browser_core::agent_space_rule::Making::kGivesItsOwn:
      return own->id();
    case browser_core::agent_space_rule::Making::kRefuses:
      return 0;
    case browser_core::agent_space_rule::Making::kMakes:
      break;
  }
  browser_core::Space* space = browser_core::Space::Create(
      name ? name : "", 0, browser_core::Space::Agent{.id = agent, .name = agent_name});
  space->SetPrivateSession();
  space->SetProfile(dir);
  return space->id();
}

bool bc_agent_may_act(const char* agent,
                      bc_id tab,
                      const char* action,
                      char* reason,
                      size_t capacity,
                      int* failure) {
  content::WebContents* contents = browser_core::Tab::FromId(tab);
  std::string refused = browser_core::RefusedAction(action ? action : "");
  bc_agent_failure code = refused.empty() ? BC_AGENT_FAILURE_NONE : BC_AGENT_FAILURE_ACTION;
  if (refused.empty() && tab && !browser_core::Tab::Get(tab) &&
      browser_core::FromEarlierLaunch(tab)) {
    refused = "The browser restarted, so the tabs you knew are gone. Call list_tabs for the tabs "
              "open now.";
    code = BC_AGENT_FAILURE_RESTARTED;
  }
  if (refused.empty() && (!agent || !*agent || !browser_core::Space::AgentMayAct(agent, tab))) {
    refused = "The tab isn't in the agent's own Space.";
    code = BC_AGENT_FAILURE_NOT_ITS_SPACE;
  }
  if (refused.empty() && browser_core::IsHeld(tab)) {
    refused = "The user has this tab until they hand it back. Ask for it with ask_for_tab.";
    code = BC_AGENT_FAILURE_HELD;
  }
  if (refused.empty() && contents) {
    const browser_core::PagePoint* point = browser_core::PagePoint::FromWebContents(contents);
    if (point && point->on()) {
      refused = "The user is pointing at this page. Try again once they've answered.";
      code = BC_AGENT_FAILURE_POINTING;
    }
  }
  if (refused.empty() && contents &&
      browser_core::Tab::FromWebContents(contents)->system_page()) {
    refused =
        "The tab shows its page in the system's engine, where the browser can't keep an agent's "
        "rules.";
    code = BC_AGENT_FAILURE_SYSTEM_ENGINE;
  }
  CopyString(refused, reason, capacity);
  if (failure) {
    *failure = code;
  }
  if (browser_core::Host().agent_activity) {
    const bc_agent_activity entry = {
        .agent = agent ? agent : "",
        .tab = tab,
        .action = action ? action : "",
        .refused = refused.c_str(),
        .failure = code,
    };
    browser_core::Host().agent_activity(browser_core::Host().context, &entry);
  }
  if (refused.empty()) {
    browser_core::AgentActed(agent, tab);
  }
  return refused.empty();
}

bool bc_agent_release_tab(const char* agent, bc_id tab) {
  return agent && browser_core::EndAgentSession(agent, tab, BC_AGENT_SESSION_RELEASED);
}

size_t bc_agent_disconnected(const char* agent) {
  if (!agent) {
    return 0;
  }
  const size_t ended = browser_core::EndAgentSessions(agent, BC_AGENT_SESSION_DISCONNECTED);
  browser_core::CancelAgentRequestsForAgent(agent);
  return ended;
}

int bc_agent_close_tab(const char* agent, bc_id tab, bool discard) {
  const browser_core::Tab* closing = browser_core::Tab::Get(tab);
  if (!agent || !closing || !browser_core::Space::AgentMayAct(agent, tab) ||
      browser_core::IsHeld(tab) || browser_core::handed::Of(tab)) {
    return BC_AGENT_CLOSE_REFUSED;
  }
  if (browser_core::Space::Holding(tab)->IsPinned(tab)) {
    return BC_AGENT_CLOSE_PINNED;
  }
  return browser_core::AgentCloseTab(tab, discard);
}

int bc_agent_archive_tab(const char* agent, bc_id tab, bool discard) {
  if (!agent) {
    return BC_AGENT_CLOSE_REFUSED;
  }
  return browser_core::AgentArchiveTab(agent, tab, discard);
}

bool bc_tab_take_back(bc_id tab) {
  if (!browser_core::IsHeld(tab)) {
    browser_core::handed::TakenOver(tab);
  }
  browser_core::Hold(tab);
  return browser_core::EndTabSession(tab, BC_AGENT_SESSION_TAKEN_BACK);
}

namespace {

browser_core::handed_give_rule::Tab GiveFacts(bc_id tab,
                                              const browser_core::Space& from,
                                              bool favorite,
                                              const browser_core::Space* to,
                                              const browser_core::handed::Mark& left) {
  const browser_core::Tab* page = browser_core::Tab::Get(tab);
  content::WebContents* contents = browser_core::Tab::FromId(tab);
  const browser_core::Tab::Captures captures =
      page ? page->captures() : browser_core::Tab::Captures();
  const std::string profile =
      favorite ? browser_core::Favorites::ProfileOf(tab) : from.profile();
  return {
      .users = !from.agent() && !from.own(),
      .to_agent = !to || to->agent().has_value(),
      .same_profile = !to || (profile == to->profile() && !to->private_session()),
      .live_folder = left.pin &&
                     std::ranges::any_of(left.pin->folders,
                                         [&](const auto& folder) {
                                           return from.FolderLive(folder.id) != 0;
                                         }),
      .favorite_split = favorite && browser_core::Favorites::Panes(tab).size() > 1,
      .stands_in = browser_core::handed::KeepsATile(tab),
      .web_page = page && !page->system_page() && page->Url().SchemeIsHTTPOrHTTPS() &&
                  (!contents || contents->GetLastCommittedURL().SchemeIsHTTPOrHTTPS()),
      .system_page =
          page && page->system_page() && page->system_page()->url().SchemeIsHTTPOrHTTPS(),
      .camera = captures.camera,
      .microphone = captures.microphone,
      .screen = captures.screen,
      .permission_asked = browser_core::PermissionQuestion::Pending(contents),
      .dialog = browser_core::PageDialog::Up(tab),
      .saved_login = browser_core::SavedLoginFits(contents),
      .device = UsesDevice(contents),
      .files = contents && contents->HasFileSystemAccessHandles(),
  };
}

}

bool bc_tab_give_to_agent(bc_id tab, bc_id space) {
  browser_core::Space* from = browser_core::Space::Holding(tab);
  const bool favorite = !from && browser_core::Favorites::Has(tab);
  if (favorite) {
    from = ShowingFavorite(tab);
  }
  browser_core::Space* to = browser_core::Space::FromId(space);
  const browser_core::Tab* page = browser_core::Tab::Get(tab);
  if (!from || !to || !page) {
    return false;
  }
  content::WebContents* contents = browser_core::Tab::FromId(tab);
  browser_core::handed::Mark left = favorite ? browser_core::handed::Mark{.home = from->id()}
                                             : browser_core::handed::Leaving(*from, tab);
  if (!browser_core::handed_give_rule::MayGive(GiveFacts(tab, *from, favorite, to, left))) {
    return false;
  }
  const bool moved = browser_core::arrange_rule::GiveToAgent(
      [&] {
        if (browser_core::Arrange* arrange =
                contents ? browser_core::Arrange::FromWebContents(contents) : nullptr) {
          arrange->End(true);
        }
      },
      [&] {
        if (browser_core::PagePoint* point =
                contents ? browser_core::PagePoint::FromWebContents(contents) : nullptr;
            point && point->on() && point->agent() != to->agent()->id) {
          point->End(true);
        }
        if (favorite) {
          left.tile = browser_core::Window::GiveFavorite(tab, space);
        } else {
          browser_core::Window::MoveToSpace(tab, space, true);
        }
        return browser_core::Space::Holding(tab) == to;
      });
  if (!moved) {
    return false;
  }
  if (browser_core::Tab* given = contents ? browser_core::Tab::FromWebContents(contents) : nullptr;
      given && given->system_page()) {
    const GURL url = given->system_page()->url();
    given->UseChromium(url);
  }
  browser_core::EndCardVideo(tab);
  ClosePictureInPicture(contents);
  browser_core::handed::Given(tab, std::move(left));
  browser_core::ClosePrintPreview(browser_core::Tab::FromId(tab));
  browser_core::CloseTabDialogs(browser_core::Tab::FromId(tab));
  browser_core::Window::GiveAgentPageItsSize(browser_core::Tab::FromId(tab));
  browser_core::HandBack(tab);
  return true;
}

bool bc_tab_return_from_agent(bc_id tab) {
  return browser_core::handed::Return(tab);
}

bool bc_tab_handed_place(bc_id tab, bc_handed_place* place) {
  return browser_core::handed::PlaceOf(tab, place);
}

bc_id bc_tab_handed_tile(bc_id tile) {
  return browser_core::handed::OnTile(tile);
}

bool bc_tab_may_be_given(bc_id tab) {
  const browser_core::Space* from = browser_core::Space::Holding(tab);
  const bool favorite = !from && browser_core::Favorites::Has(tab);
  if (favorite) {
    from = ShowingFavorite(tab);
  }
  if (!from || !browser_core::Tab::Get(tab)) {
    return false;
  }
  const browser_core::handed::Mark left = favorite
                                              ? browser_core::handed::Mark{.home = from->id()}
                                              : browser_core::handed::Leaving(*from, tab);
  return browser_core::handed_give_rule::MayGive(
      GiveFacts(tab, *from, favorite, nullptr, left));
}

bool bc_agent_hand_off(const char* agent, bc_id tab) {
  if (!agent || !browser_core::Space::AgentMayAct(agent, tab) || browser_core::IsHeld(tab)) {
    return false;
  }
  browser_core::Hold(tab);
  browser_core::AgentPage::SessionEnded(tab);
  browser_core::CancelAgentRequestsForTab(tab);
  return true;
}

bool bc_tab_hand_back(bc_id tab) {
  return browser_core::HandBack(tab);
}

bool bc_tab_held(bc_id tab) {
  return browser_core::IsHeld(tab);
}

bool bc_file_field_choose(bc_id field, bc_id window) {
  return browser_core::AgentFileField::Choose(field, window);
}

void bc_file_field_drop(bc_id field) {
  browser_core::AgentFileField::Drop(field);
}

bool bc_file_field_put(bc_id field, const char* const* paths, size_t count) {
  if (!paths && count) {
    return false;
  }
  std::vector<std::string> files;
  for (size_t i = 0; i < count; ++i) {
    if (!paths[i] || !*paths[i]) {
      return false;
    }
    files.emplace_back(paths[i]);
  }
  return browser_core::AgentFileField::Put(field, std::move(files));
}

bc_id bc_pdf_read(const uint8_t* bytes, size_t size, int first, int count) {
  if (!bytes || !size) {
    return 0;
  }
  // SAFETY: the app gives |size| bytes at |bytes|, as the header says.
  return browser_core::StartPdfRead(UNSAFE_BUFFERS(base::span<const uint8_t>(bytes, size)), first, count);
}

size_t bc_pdf_page_text(bc_id read, int index, char* text, size_t capacity) {
  return CopyString(std::string(browser_core::PdfPageText(read, index)), text, capacity);
}

size_t bc_pdf_page_picture(bc_id read, int index, uint8_t* jpeg, size_t capacity) {
  const base::span<const uint8_t> picture = browser_core::PdfPagePicture(read, index);
  if (jpeg) {
    std::copy_n(picture.begin(), std::min(capacity, picture.size()), jpeg);
  }
  return picture.size();
}

void bc_pdf_drop(bc_id read) {
  browser_core::DropPdfRead(read);
}

bc_id bc_agent_open_tab(const char* agent, bc_id profile, const char* url) {
  const GURL target(url ? url : "");
  const std::string dir = profile ? browser_core::ProfileDir(profile) : std::string();
  if (!agent || !*agent || !target.SchemeIsHTTPOrHTTPS() || (profile && dir.empty())) {
    return 0;
  }
  browser_core::Space* space = AgentSpace(agent, dir);
  browser_core::Window* window = space ? HostOf(*space) : nullptr;
  Profile* given = space ? browser_core::ProfileFor(space->profile()) : nullptr;
  Profile* in = given && browser_core::agent_space_rule::OpensIn(space->profile(),
                                                                browser_core::DirOf(given))
                    ? given
                    : nullptr;
  if (in && space->private_session()) {
    in = browser_core::PrivateProfileOf(in);
  }
  int64_t load = 0;
  content::WebContents* contents =
      window && in ? window->OpenHeld(*space, in, target, &load) : nullptr;
  if (!contents) {
    return 0;
  }
  browser_core::AgentPage::Asked(contents, load, true);
  const bc_id tab = browser_core::Tab::IdOf(contents);
  space->Add(tab, 0, false);
  browser_core::AgentActed(agent, tab);
  if (browser_core::Host().tab_opened) {
    browser_core::Host().tab_opened(browser_core::Host().context, window->id(), tab, 0, false);
  }
  return tab;
}

bool bc_agent_navigate(const char* agent, bc_id tab, const char* url) {
  const GURL target(url ? url : "");
  if (!agent || !browser_core::Space::AgentMayAct(agent, tab) || browser_core::IsHeld(tab) ||
      !target.SchemeIsHTTPOrHTTPS() || !browser_core::Window::PageOf(tab)) {
    return false;
  }
  if (std::optional<std::string> why = browser_core::InterstitialRefusal(
          browser_core::AgentPage::ShowsInterstitial(browser_core::Window::PageOf(tab)),
          browser_core::InterstitialAct::kNavigate)) {
    browser_core::AgentPage::RefuseOnInterstitial(agent, tab, "navigate", *why);
    return false;
  }
  int64_t load = 0;
  if (!FollowInTab(tab, target, true, &load)) {
    return false;
  }
  browser_core::AgentPage::Asked(browser_core::Window::PageOf(tab), load, false);
  return true;
}

size_t bc_agent_list_tabs(const char* agent, bc_id* tabs, size_t capacity) {
  if (!agent || !*agent) {
    return 0;
  }
  std::vector<bc_id> listed;
  for (const browser_core::Space* each : browser_core::Space::All()) {
    if (each->agent() && browser_core::agent_space_rule::AgentHas(agent, each->agent()->id)) {
      std::ranges::copy(each->pinned(), std::back_inserter(listed));
      std::ranges::copy(each->today(), std::back_inserter(listed));
    }
  }
  if (tabs) {
    std::copy_n(listed.begin(), std::min(capacity, listed.size()), tabs);
  }
  return listed.size();
}

size_t bc_agent_page_log(const char* agent,
                         bc_id tab,
                         bool* developer_mode,
                         char* log,
                         size_t capacity) {
  if (developer_mode) {
    *developer_mode = false;
  }
  if (!agent || !*agent) {
    return CopyString(std::string(), log, capacity);
  }
  return CopyString(browser_core::PageLog::For(agent, tab, developer_mode).value_or(std::string()),
                    log, capacity);
}

void bc_agent_page(const char* agent,
                   bc_id tab,
                   uint64_t request,
                   int action,
                   int64_t element,
                   const char* text) {
  const bool may =
      agent && browser_core::Space::AgentMayAct(agent, tab) && !browser_core::IsHeld(tab);
  content::WebContents* contents = may ? browser_core::Window::PageOf(tab) : nullptr;
  if (!contents) {
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce(
                       [](bc_id tab, uint64_t request) {
                         if (browser_core::Host().agent_page_done) {
                           browser_core::Host().agent_page_done(
                               browser_core::Host().context, tab, request,
                               "The tab isn't in the agent's own Space.", true,
                               BC_AGENT_FAILURE_NOT_ITS_SPACE);
                         }
                       },
                       tab, request));
    return;
  }
  browser_core::AgentPage::CreateForWebContents(contents);
  browser_core::AgentPage::FromWebContents(contents)->Act(agent, request, action, element,
                                                          text ? text : "");
}

namespace browser_core::api {

bool AgentPageCancel(const char* agent, bc_id tab, uint64_t request) {
  return agent && AgentPage::Cancel(tab, agent, request);
}

}

void bc_agent_request(const char* agent,
                      bc_id tab,
                      uint64_t request,
                      const char* method,
                      const char* url,
                      const char* headers,
                      const char* body,
                      size_t size) {
  const bool may =
      agent && browser_core::Space::AgentMayAct(agent, tab) && !browser_core::IsHeld(tab);
  content::WebContents* contents = may ? browser_core::Window::PageOf(tab) : nullptr;
  if (!contents) {
    browser_core::RefuseAgentRequest(request, "The tab isn't in the agent's own Space.",
                                     BC_AGENT_FAILURE_NOT_ITS_SPACE);
    return;
  }
  const browser_core::PagePoint* point = browser_core::PagePoint::FromWebContents(contents);
  if (point && point->on()) {
    browser_core::RefuseAgentRequest(
        request, "The user is pointing at this page. Try again once they've answered.",
        BC_AGENT_FAILURE_POINTING);
    return;
  }
  const browser_core::Tab* page = browser_core::Tab::FromWebContents(contents);
  if (page && page->system_page()) {
    browser_core::RefuseAgentRequest(
        request,
        "The tab shows its page in the system's engine, where the browser can't keep an agent's "
        "rules.",
        BC_AGENT_FAILURE_SYSTEM_ENGINE);
    return;
  }
  browser_core::SendAgentRequest(*contents, tab, agent, request, method ? method : "",
                                 url ? url : "", headers ? headers : "",
                                 body && size ? std::string(body, size) : std::string());
}

double bc_agent_tabs_close_after(void) {
  return browser_core::UserSettings().values.agent_tabs_close_after;
}

void bc_set_agent_tabs_close_after(double seconds) {
  browser_core::UserSettings().values.agent_tabs_close_after =
      browser_core::agent_tabs_close_rule::Choice(seconds);
  browser_core::SessionChanged();
  browser_core::ThreadTabsRearm();
}

void bc_agent_set_working(const char* agent, bool working) {
  if (agent && *agent) {
    browser_core::ThreadWorking(agent, working);
  }
}

void bc_agent_pause_media(const char* agent) {
  if (!agent || !*agent) {
    return;
  }
  for (const browser_core::Space* space : browser_core::Space::All()) {
    if (!space->agent() || space->agent()->id != agent) {
      continue;
    }
    std::vector<bc_id> tabs = space->pinned();
    std::ranges::copy(space->today(), std::back_inserter(tabs));
    for (bc_id id : tabs) {
      if (browser_core::IsHeld(id) || browser_core::handed::Of(id)) {
        continue;
      }
      if (browser_core::Tab* tab = browser_core::Tab::Get(id)) {
        tab->PauseMedia();
      }
    }
  }
}
