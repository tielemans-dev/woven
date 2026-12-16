#ifndef BROWSER_CORE_AGENT_AUTOFILL_H_
#define BROWSER_CORE_AGENT_AUTOFILL_H_

#include <cstdint>
#include <string>
#include <vector>

#include "base/functional/callback_forward.h"
#include "browser_core/public/browser_core.h"
#include "content/public/browser/weak_document_ptr.h"

namespace content {
class WebContents;
}

namespace browser_core {

bool IsAgentTab(content::WebContents* contents);

bool RefuseAgentPasskey(content::WebContents* contents, bool asks);

void FillForUser(bc_id tab);

bool SavedLoginFits(content::WebContents* contents);

// |fields| are the ones it filled, none when it didn't fill. |no_login| holds when the form was
// there but the profile has no saved login for the page, so another source may have one.
using SignInFilled = base::OnceCallback<void(std::vector<int64_t> fields, bool no_login)>;
// Fills the main frame's sign-in form at |password_field| with the profile's one saved login for
// the page's exact https origin, or with |given|, "username\npassword" from a password manager the
// user turned on, when it isn't empty. |given| is wiped once read.
void FillSignIn(content::WebContents* contents,
                int64_t password_field,
                std::string given,
                SignInFilled filled);

void EmptySignIn(content::WeakDocumentPtr document,
                 std::vector<int64_t> fields,
                 base::OnceCallback<void(bool left)> emptied);
}

#endif
