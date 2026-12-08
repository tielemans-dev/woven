#include <string>

#include "base/uuid.h"
#include "browser_core/api_internal.h"
#include "browser_core/kept_rule.h"
#include "browser_core/public/browser_core.h"
#include "browser_core/session.h"
#include "browser_core/space.h"
#include "browser_core/window.h"

namespace browser_core::api {

size_t Kept(bc_id window, char* out, size_t capacity) {
  if (!window) {
    return CopyString(KeptState(), out, capacity);
  }
  const Window* found = Window::FromId(window);
  return CopyString(found ? found->kept() : std::string(), out, capacity);
}

void Keep(bc_id window, const char* text) {
  std::string kept = kept_rule::Clamp(text);
  if (!window) {
    SetKeptState(std::move(kept));
  } else if (Window* found = Window::FromId(window)) {
    found->SetKept(std::move(kept));
  }
}

size_t NodeKey(bc_id id, char* out, size_t capacity) {
  const Space* space = Space::FromId(id);
  const Space::Node* node = space ? &space->node() : nullptr;
  if (!node) {
    const Space* holding = Space::Holding(id);
    node = holding ? holding->NodeOf(id) : nullptr;
  }
  if (!node || !node->id.is_valid()) {
    return 0;
  }
  return CopyString(node->id.AsLowercaseString(), out, capacity);
}

bc_id KeyNode(const char* key) {
  const base::Uuid uuid = base::Uuid::ParseLowercase(key ? key : "");
  if (!uuid.is_valid()) {
    return 0;
  }
  if (const Space* space = Space::WithNode(uuid)) {
    return space->id();
  }
  for (const Space* space : Space::All()) {
    if (const bc_id tab = space->TabWithNode(uuid)) {
      return tab;
    }
  }
  return 0;
}

}
