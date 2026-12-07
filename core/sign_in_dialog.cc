#include "browser_core/sign_in_dialog.h"

#include <utility>

#include "base/functional/bind.h"
#include "base/memory/ptr_util.h"
#include "base/strings/utf_string_conversions.h"
#include "base/task/single_thread_task_runner.h"
#include "browser_core/host.h"
#include "browser_core/space.h"
#include "browser_core/tab.h"
#include "browser_core/window.h"
#include "components/password_manager/core/browser/http_auth_manager.h"
#include "components/strings/grit/components_strings.h"
#include "content/public/browser/web_contents.h"
#include "ui/base/l10n/l10n_util.h"
#include "ui/strings/grit/ui_strings.h"

namespace browser_core {

std::unique_ptr<LoginHandler> SignInDialog::Create(
    const net::AuthChallengeInfo& auth_info,
    content::WebContents* web_contents,
    content::LoginDelegate::LoginAuthRequiredCallback auth_required_callback) {
  return base::WrapUnique(
      new SignInDialog(auth_info, web_contents, std::move(auth_required_callback)));
}

SignInDialog::SignInDialog(
    const net::AuthChallengeInfo& auth_info,
    content::WebContents* web_contents,
    content::LoginDelegate::LoginAuthRequiredCallback auth_required_callback)
    : LoginHandler(auth_info, web_contents, std::move(auth_required_callback)) {}

SignInDialog::~SignInDialog() {
  StopObserving();
  PageDialog::Withdraw(id_);
}

bool SignInDialog::BuildViewImpl(const std::u16string& authority,
                                 const std::u16string& explanation,
                                 LoginModelData* login_model_data) {
  if (!web_contents() || !Tab::FromWebContents(web_contents())) {
    return false;
  }
  PageDialog::Words words;
  words.kind = BC_DIALOG_SIGN_IN;
  words.title = l10n_util::GetStringUTF8(IDS_LOGIN_DIALOG_TITLE);
  words.message = base::UTF16ToUTF8(authority);
  if (!explanation.empty()) {
    words.message += "\n" + base::UTF16ToUTF8(explanation);
  }
  words.accept = l10n_util::GetStringUTF8(IDS_LOGIN_DIALOG_OK_BUTTON_LABEL);
  words.cancel = l10n_util::GetStringUTF8(IDS_APP_CANCEL);
  words.username = l10n_util::GetStringUTF8(IDS_LOGIN_DIALOG_USERNAME_FIELD);
  words.password = l10n_util::GetStringUTF8(IDS_LOGIN_DIALOG_PASSWORD_FIELD);
  id_ = PageDialog::Ask(Tab::IdOf(web_contents()), std::move(words),
                        base::BindOnce(&SignInDialog::Answered, weak_factory_.GetWeakPtr()));
  // A saved sign-in fills the dialog, as Chrome's own does: HTTP auth isn't
  // kept across launches, so without it every relaunch asks again from blank.
  // An Agent Space's page never gets one: agents get sessions, never secrets.
  const Space* space = Window::SpaceOf(web_contents());
  if (login_model_data && login_model_data->model && !(space && space->agent())) {
    StopObserving();
    login_model_ = login_model_data->model;
    login_model_->SetObserverAndDeliverCredentials(this, *login_model_data->form);
  }
  return true;
}

void SignInDialog::CloseDialog() {
  StopObserving();
  PageDialog::Withdraw(id_);
  id_ = 0;
}

void SignInDialog::OnAutofillDataAvailable(std::u16string_view username,
                                           std::u16string_view password) {
  if (!id_ || !Host().tab_dialog_filled) {
    return;
  }
  // After the dialog's own report to the app, which PageDialog posts too.
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(&SignInDialog::Fill, weak_factory_.GetWeakPtr(), id_,
                                base::UTF16ToUTF8(username), base::UTF16ToUTF8(password)));
}

void SignInDialog::OnLoginModelDestroying() {
  login_model_ = nullptr;
}

void SignInDialog::StopObserving() {
  if (login_model_) {
    std::exchange(login_model_, nullptr)->DetachObserver(this);
  }
}

void SignInDialog::Fill(bc_id dialog, const std::string& username, const std::string& password) {
  if (dialog != id_ || !PageDialog::Unanswered(dialog) || !web_contents() ||
      !Host().tab_dialog_filled) {
    return;
  }
  Host().tab_dialog_filled(Host().context, Tab::IdOf(web_contents()), dialog, username.c_str(),
                           password.c_str());
}

void SignInDialog::Answered(const PageDialog::Reply& reply) {
  StopObserving();
  id_ = 0;
  if (reply.accept) {
    SetAuth(reply.text, reply.password);
  } else {
    CancelAuth(true);
  }
}

}
