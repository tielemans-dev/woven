#ifndef BROWSER_CORE_SYNC_H_
#define BROWSER_CORE_SYNC_H_

#include <array>
#include <cstdint>
#include <optional>
#include <string>
#include <string_view>

#include "base/functional/callback_forward.h"
#include "url/gurl.h"

struct bc_sync_activity;

namespace content {
class WebContents;
}

namespace browser_core::sync {

void Install();

void Start();

void WindowActivated();

bool SetServer(const std::string& server);
void SignIn(bool google);
void Cancel();
void SignOut();
std::string RecoveryWords();
bool EnterRecoveryWords(const std::string& words);
void StartOver();
void RequestPairing();
void AnswerPairing(const std::string& id, bool add);
void ReadDevices();
void RemoveDevice(const std::string& id);
void ReadGoogle();
void RemoveGoogle();
void ReadActivity(bc_sync_activity* activity);
void Choose(int what, bool on);
void DeleteAccount();

bool InSignInWindow(content::WebContents* contents);

}

#endif
