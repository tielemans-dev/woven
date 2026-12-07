#ifndef BROWSER_CORE_SIGN_IN_DIALOG_H_
#define BROWSER_CORE_SIGN_IN_DIALOG_H_

#include <memory>
#include <string>

#include <string_view>

#include "base/memory/raw_ptr.h"
#include "base/memory/weak_ptr.h"
#include "browser_core/page_dialog.h"
#include "chrome/browser/ui/login/login_handler.h"
#include "components/password_manager/core/browser/http_auth_observer.h"

namespace browser_core {

class SignInDialog : public LoginHandler, public password_manager::HttpAuthObserver {
 public:
  static std::unique_ptr<LoginHandler> Create(
      const net::AuthChallengeInfo& auth_info,
      content::WebContents* web_contents,
      content::LoginDelegate::LoginAuthRequiredCallback auth_required_callback);

  SignInDialog(const SignInDialog&) = delete;
  SignInDialog& operator=(const SignInDialog&) = delete;
  ~SignInDialog() override;

 protected:
  bool BuildViewImpl(const std::u16string& authority,
                     const std::u16string& explanation,
                     LoginModelData* login_model_data) override;
  void CloseDialog() override;

  // password_manager::HttpAuthObserver:
  void OnAutofillDataAvailable(std::u16string_view username, std::u16string_view password) override;
  void OnLoginModelDestroying() override;

 private:
  SignInDialog(const net::AuthChallengeInfo& auth_info,
               content::WebContents* web_contents,
               content::LoginDelegate::LoginAuthRequiredCallback auth_required_callback);

  void Answered(const PageDialog::Reply& reply);
  void StopObserving();
  void Fill(bc_id dialog, const std::string& username, const std::string& password);

  bc_id id_ = 0;
  raw_ptr<password_manager::HttpAuthManager> login_model_ = nullptr;
  base::WeakPtrFactory<SignInDialog> weak_factory_{this};
};

}

#endif
