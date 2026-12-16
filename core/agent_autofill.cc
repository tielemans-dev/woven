#include "browser_core/agent_autofill.h"

#include <algorithm>
#include <functional>
#include <memory>
#include <optional>
#include <string>
#include <utility>
#include <vector>

#include "base/barrier_callback.h"
#include "base/containers/span.h"
#include "base/functional/bind.h"
#include "base/functional/callback_helpers.h"
#include "base/memory/raw_ptr.h"
#include "base/strings/string_util.h"
#include "browser_core/agent_session.h"
#include "browser_core/agent_sign_in_rule.h"
#include "browser_core/agent_space_page.h"
#include "browser_core/host.h"
#include "browser_core/passwords.h"
#include "browser_core/space.h"
#include "browser_core/tab.h"
#include "components/autofill/content/browser/content_autofill_driver.h"
#include "components/autofill/core/browser/form_structure.h"
#include "components/autofill/core/browser/foundations/autofill_driver.h"
#include "components/autofill/core/browser/foundations/autofill_manager.h"
#include "components/autofill/core/common/form_data.h"
#include "components/password_manager/content/browser/content_password_manager_driver.h"
#include "components/password_manager/core/browser/form_fetcher.h"
#include "components/password_manager/core/browser/password_form_cache.h"
#include "components/password_manager/core/browser/password_form_manager.h"
#include "components/password_manager/core/browser/password_manager_interface.h"
#include "chrome/browser/profiles/profile.h"
#include "mojo/public/cpp/bindings/callback_helpers.h"
#include "url/url_constants.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/web_contents.h"
#include "content/public/browser/web_contents_observer.h"
#include "content/public/browser/web_contents_user_data.h"

namespace browser_core {

namespace {

bool IsAgentTab(bc_id tab) {
  return AgentSpaceOf(tab) && !IsHeld(tab);
}

class Refill : public content::WebContentsUserData<Refill>,
               public content::WebContentsObserver,
               public autofill::AutofillManager::Observer {
 public:
  Refill(const Refill&) = delete;
  Refill& operator=(const Refill&) = delete;
  ~Refill() override { Stop(); }

  void Start() {
    Stop();
    content::RenderFrameHost* frame = web_contents()->GetPrimaryMainFrame();
    autofill::AutofillDriver* driver =
        autofill::ContentAutofillDriver::GetForRenderFrameHost(frame);
    if (!driver) {
      return;
    }
    manager_ = &driver->GetAutofillManager();
    manager_->AddObserver(this);
    driver->ClearFormCacheInAllFrames();
    driver->TriggerFormExtractionInAllFrames(base::DoNothing());
  }

 private:
  friend class content::WebContentsUserData<Refill>;

  explicit Refill(content::WebContents* contents)
      : content::WebContentsUserData<Refill>(*contents),
        content::WebContentsObserver(contents) {}

  void Stop() {
    if (manager_) {
      manager_->RemoveObserver(this);
      manager_ = nullptr;
    }
  }

  void OnAfterFormsSeen(autofill::AutofillManager& manager,
                        base::span<const autofill::FormGlobalId> updated_forms,
                        base::span<const autofill::FormGlobalId> removed_forms) override {
    Stop();
    content::RenderFrameHost* frame = web_contents()->GetPrimaryMainFrame();
    const autofill::LocalFrameToken main(frame->GetFrameToken().value());
    std::vector<autofill::FormData> forms;
    for (const autofill::FormGlobalId& id : updated_forms) {
      const autofill::FormStructure* form = manager.FindCachedFormById(id);
      if (!form || id.frame_token != main) {
        continue;
      }
      autofill::FormData data = form->ToFormData();
      std::vector<autofill::FormFieldData> fields = data.fields();
      std::erase_if(fields, [&](const auto& field) { return field.host_frame() != main; });
      data.set_fields(std::move(fields));
      forms.push_back(std::move(data));
    }
    auto* driver = password_manager::ContentPasswordManagerDriver::GetForRenderFrameHost(frame);
    if (driver && driver->GetPasswordManager() && !forms.empty()) {
      driver->GetPasswordManager()->OnPasswordFormsParsed(driver, forms);
    }
  }

  void OnAutofillManagerStateChanged(autofill::AutofillManager& manager,
                                     autofill::AutofillManager::LifecycleState previous,
                                     autofill::AutofillManager::LifecycleState new_state) override {
    if (new_state == autofill::AutofillManager::LifecycleState::kPendingDeletion) {
      Stop();
    }
  }

  void PrimaryPageChanged(content::Page& page) override { Stop(); }

  raw_ptr<autofill::AutofillManager> manager_ = nullptr;

  WEB_CONTENTS_USER_DATA_KEY_DECL();
};

WEB_CONTENTS_USER_DATA_KEY_IMPL(Refill);

struct SignInForm {
  autofill::FieldRendererId username;
  autofill::FieldRendererId password;
};

std::optional<SignInForm> SignInFormOf(content::RenderFrameHost* frame, int64_t password_field) {
  autofill::AutofillDriver* driver = autofill::ContentAutofillDriver::GetForRenderFrameHost(frame);
  if (!driver || password_field <= 0) {
    return std::nullopt;
  }
  const autofill::LocalFrameToken main(frame->GetFrameToken().value());
  const autofill::FieldRendererId password(static_cast<uint64_t>(password_field));
  const autofill::FormStructure* form =
      driver->GetAutofillManager().FindCachedFormById(autofill::FieldGlobalId{main, password});
  if (!form) {
    return std::nullopt;
  }
  const autofill::FormData data = form->ToFormData();
  std::vector<const autofill::FormFieldData*> fields;
  for (const autofill::FormFieldData& field : data.fields()) {
    if (field.host_frame() == main && field.is_focusable() && !field.is_readonly()) {
      fields.push_back(&field);
    }
  }
  const auto is_password = [](const autofill::FormFieldData* field) {
    return field->IsPasswordInputElement();
  };
  const auto asked = std::ranges::find_if(fields, [&password](const autofill::FormFieldData* field) {
    return field->renderer_id() == password;
  });
  if (asked == fields.end() || !(*asked)->IsPasswordInputElement() ||
      std::ranges::count_if(fields, is_password) != 1 ||
      base::ToLowerASCII((*asked)->autocomplete_attribute()).find("new-password") != std::string::npos) {
    return std::nullopt;
  }
  SignInForm found{.password = password};
  const auto named = std::ranges::find_if(fields, [](const autofill::FormFieldData* field) {
    return field->IsTextInputElement() && !field->IsPasswordInputElement() &&
           base::ToLowerASCII(field->autocomplete_attribute()).find("username") != std::string::npos;
  });
  if (named != fields.end()) {
    found.username = (*named)->renderer_id();
    return found;
  }
  for (auto field = fields.begin(); field != asked; ++field) {
    if ((*field)->IsTextInputElement() && !(*field)->IsPasswordInputElement()) {
      found.username = (*field)->renderer_id();
    }
  }
  return found;
}

using Logins = std::vector<std::pair<std::u16string, std::u16string>>;

void Wipe(Logins& logins) {
  for (auto& [username, password] : logins) {
    std::fill(username.begin(), username.end(), u'\0');
    std::fill(password.begin(), password.end(), u'\0');
  }
}

void FillWhenReady(content::WeakDocumentPtr document,
                   GURL url,
                   int64_t password_field,
                   std::optional<std::pair<std::u16string, std::u16string>> given,
                   SignInFilled filled) {
  content::RenderFrameHost* frame = document.AsRenderFrameHostIfValid();
  Profile* profile = frame && frame->IsInPrimaryMainFrame()
                         ? Profile::FromBrowserContext(frame->GetBrowserContext())
                         : nullptr;
  Passwords* passwords = profile ? Passwords::Of(profile) : nullptr;
  auto* driver =
      frame ? password_manager::ContentPasswordManagerDriver::GetForRenderFrameHost(frame) : nullptr;
  const std::optional<SignInForm> form = profile && driver && frame->GetLastCommittedURL() == url
                                             ? SignInFormOf(frame, password_field)
                                             : std::nullopt;
  Logins logins;
  if (form && given) {
    logins.push_back(std::move(*given));
  } else if (form && passwords) {
    logins = passwords->ExactFor(url);
  }
  if (given) {
    std::fill(given->first.begin(), given->first.end(), u'\0');
    std::fill(given->second.begin(), given->second.end(), u'\0');
  }
  const bool one = !logins.empty() && std::ranges::all_of(logins, [&logins](const auto& login) {
    return login.first == logins.front().first;
  });
  if (!one || (!form->username && !logins.front().first.empty())) {
    const bool no_login = form && logins.empty() && passwords;
    Wipe(logins);
    std::move(filled).Run({}, no_login);
    return;
  }
  std::vector<std::pair<autofill::FieldRendererId, std::u16string>> fills;
  if (form->username && !logins.front().first.empty()) {
    fills.emplace_back(form->username, std::move(logins.front().first));
  }
  fills.emplace_back(form->password, std::move(logins.front().second));
  Wipe(logins);
  std::vector<int64_t> fields;
  for (const auto& [field, value] : fills) {
    fields.push_back(static_cast<int64_t>(field.value()));
  }
  const auto each = base::BarrierCallback<bool>(
      fills.size(), base::BindOnce(
                        [](content::WeakDocumentPtr document, std::vector<int64_t> fields,
                           SignInFilled filled, std::vector<bool> done) {
                          auto* frame = document.AsRenderFrameHostIfValid();
                          if (frame && frame->IsInPrimaryMainFrame() &&
                              std::ranges::all_of(done, std::identity())) {
                            std::move(filled).Run(std::move(fields), false);
                            return;
                          }
                          EmptySignIn(document, std::move(fields),
                                      base::BindOnce([](SignInFilled filled,
                                                        bool) { std::move(filled).Run({}, false); },
                                                     std::move(filled)));
                        },
                        document, std::move(fields), std::move(filled)));
  for (auto& [field, value] : fills) {
    driver->FillField(field, value, autofill::FieldPropertiesFlags::kAutofilledOnUserTrigger,
                      mojo::WrapCallbackWithDefaultInvokeIfNotRun(base::OnceCallback<void(bool)>(each), false));
    std::fill(value.begin(), value.end(), u'\0');
  }
}
}

bool IsAgentTab(content::WebContents* contents) {
  const Tab* tab = contents ? Tab::FromWebContents(contents) : nullptr;
  return tab && IsAgentTab(tab->id());
}

bool SavedLoginFits(content::WebContents* contents) {
  auto* driver = contents ? password_manager::ContentPasswordManagerDriver::GetForRenderFrameHost(
                                contents->GetPrimaryMainFrame())
                          : nullptr;
  password_manager::PasswordManagerInterface* manager =
      driver ? driver->GetPasswordManager() : nullptr;
  const password_manager::PasswordFormCache* forms =
      manager ? manager->GetPasswordFormCache() : nullptr;
  if (!forms) {
    return false;
  }
  return std::ranges::any_of(
      forms->GetFormManagers(),
      [](const std::unique_ptr<password_manager::PasswordFormManager>& form) {
        return form->GetFormFetcher()->GetState() ==
                   password_manager::FormFetcher::State::WAITING ||
               !form->GetBestMatches().empty();
      });
}

bool RefuseAgentPasskey(content::WebContents* contents, bool asks) {
  const Tab* tab = contents ? Tab::FromWebContents(contents) : nullptr;
  if (!tab || !IsAgentTab(tab->id())) {
    return false;
  }
  if (!asks) {
    return true;
  }
  const bc_id id = tab->id();
  const std::string agent = AgentSpaceOf(id)->agent()->id;
  Hold(id);
  if (!EndTabSession(id, BC_AGENT_SESSION_PASSKEY) && Host().agent_session_ended) {
    Host().agent_session_ended(Host().context, agent.c_str(), id, BC_AGENT_SESSION_PASSKEY);
  }
  return false;
}

void FillSignIn(content::WebContents* contents,
                int64_t password_field,
                std::string given,
                SignInFilled filled) {
  std::optional<std::pair<std::u16string, std::u16string>> login;
  if (!given.empty()) {
    login = GivenLogin(given);
    std::fill(given.begin(), given.end(), '\0');
    if (!login) {
      std::move(filled).Run({}, false);
      return;
    }
  }
  SignInFilled once = mojo::WrapCallbackWithDefaultInvokeIfNotRun(
      std::move(filled), std::vector<int64_t>(), false);
  content::RenderFrameHost* frame = contents ? contents->GetPrimaryMainFrame() : nullptr;
  Profile* profile = contents ? Profile::FromBrowserContext(contents->GetBrowserContext()) : nullptr;
  Passwords* passwords =
      profile && !profile->IsOffTheRecord() ? Passwords::Of(profile) : nullptr;
  const GURL url = frame ? frame->GetLastCommittedURL() : GURL();
  if (!passwords || !url.SchemeIs(url::kHttpsScheme)) {
    if (login) {
      std::fill(login->second.begin(), login->second.end(), u'\0');
    }
    std::move(once).Run({}, false);
    return;
  }
  passwords->WhenReady(base::BindOnce(&FillWhenReady, frame->GetWeakDocumentPtr(), url,
                                      password_field, std::move(login), std::move(once)));
}

void EmptySignIn(content::WeakDocumentPtr document,
                 std::vector<int64_t> fields,
                 base::OnceCallback<void(bool left)> emptied) {
  auto* frame = document.AsRenderFrameHostIfValid();
  auto* driver = frame && frame->IsInPrimaryMainFrame()
                     ? password_manager::ContentPasswordManagerDriver::GetForRenderFrameHost(frame)
                     : nullptr;
  if (!driver || fields.empty()) {
    std::move(emptied).Run(false);
    return;
  }
  const auto each = base::BarrierCallback<bool>(
      fields.size(), base::BindOnce(
                         [](base::OnceCallback<void(bool)> emptied, std::vector<bool> left) {
                           std::move(emptied).Run(std::ranges::any_of(left, std::identity()));
                         },
                         std::move(emptied)));
  for (const int64_t field : fields) {
    driver->FillField(autofill::FieldRendererId(static_cast<uint64_t>(field)), std::u16string(),
                      autofill::FieldPropertiesFlags::kNoFlags,
                      mojo::WrapCallbackWithDefaultInvokeIfNotRun(base::OnceCallback<void(bool)>(each), false));
  }
}

void FillForUser(bc_id tab) {
  content::WebContents* contents = Tab::FromId(tab);
  if (!contents || IsAgentTab(tab)) {
    return;
  }
  Refill::CreateForWebContents(contents);
  Refill::FromWebContents(contents)->Start();
}

}
