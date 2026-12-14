#include <cstdint>
#include <string>

#include "browser_core/api_internal.h"
#include "browser_core/public/browser_core.h"
#include "browser_core/sync.h"
#include "build/build_config.h"

using browser_core::api::CopyString;

bool bc_sync_set_server(const char* server) {
  return browser_core::sync::SetServer(server ? server : "");
}

void bc_sync_sign_in(void) {
  browser_core::sync::SignIn(false);
}

void bc_sync_sign_in_google(void) {
  browser_core::sync::SignIn(true);
}

void bc_sync_cancel(void) {
  browser_core::sync::Cancel();
}

void bc_sync_sign_out(void) {
  browser_core::sync::SignOut();
}

size_t bc_sync_recovery_words(char* words, size_t capacity) {
  return CopyString(browser_core::sync::RecoveryWords(), words, capacity);
}

bool bc_sync_enter_recovery_words(const char* words) {
  return words && browser_core::sync::EnterRecoveryWords(words);
}

void bc_sync_start_over(void) {
  browser_core::sync::StartOver();
}

void bc_sync_request_pairing(void) {
  browser_core::sync::RequestPairing();
}

void bc_sync_answer_pairing(const char* id, bool add) {
  if (id) {
    browser_core::sync::AnswerPairing(id, add);
  }
}

void bc_sync_read_devices(void) {
  browser_core::sync::ReadDevices();
}

void bc_sync_remove_device(const char* id) {
  if (id) {
    browser_core::sync::RemoveDevice(id);
  }
}

void bc_sync_read_google(void) {
  browser_core::sync::ReadGoogle();
}

void bc_sync_remove_google(void) {
  browser_core::sync::RemoveGoogle();
}

void bc_sync_read_activity(bc_sync_activity* activity) {
  if (activity) {
    browser_core::sync::ReadActivity(activity);
  }
}

void bc_sync_choose(int what, bool on) {
  browser_core::sync::Choose(what, on);
}

void bc_sync_delete_account(void) {
  browser_core::sync::DeleteAccount();
}

