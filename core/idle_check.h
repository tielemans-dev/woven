#ifndef BROWSER_CORE_IDLE_CHECK_H_
#define BROWSER_CORE_IDLE_CHECK_H_

#include <cstdint>
#include <optional>
#include <utility>
#include <vector>

#include "base/functional/callback.h"
#include "base/functional/function_ref.h"
#include "base/memory/memory_pressure_level.h"
#include "base/memory/raw_ref.h"
#include "base/time/time.h"

namespace browser_core {

struct UnloadFacts {
  bool closing = false;
  bool shown = false;
  bool private_window = false;
  bool agents = false;
  bool system_page = false;
  bool has_page = true;
  bool devtools_open = false;
  bool asks_before_leaving = false;
  bool in_call = false;
  bool chrome_keeps = false;
};

bool MayUnload(const UnloadFacts& tab);

// Only critical pressure takes a background page: moderate pressure comes
// often on macOS, and a reload signs out sites that keep their sign-in only in
// the page's memory.
bool UnloadsUnderPressure(base::MemoryPressureLevel level);

std::optional<uint64_t> PickUnderPressure(
    std::vector<std::pair<uint64_t, base::Time>> tabs,
    base::FunctionRef<UnloadFacts(uint64_t)> facts);

class IdleCheck {
 public:
  class Host {
   public:
    virtual ~Host() = default;
    virtual void Post(base::OnceClosure task) = 0;
    virtual bool On() = 0;
    virtual std::vector<uint64_t> Tabs() = 0;
    virtual std::optional<base::Time> LastSeen(uint64_t tab) = 0;
    virtual void Unload(uint64_t tab) = 0;
    virtual void Checked() = 0;
  };

  IdleCheck(Host& host, base::TimeDelta after);
  IdleCheck(const IdleCheck&) = delete;
  IdleCheck& operator=(const IdleCheck&) = delete;
  ~IdleCheck();

  void Ask();

 private:
  enum class State { kIdle, kPosted, kRunning };

  void Start();
  void Next();

  const raw_ref<Host> host_;
  const base::TimeDelta after_;
  State state_ = State::kIdle;
  bool again_ = false;
  std::vector<uint64_t> unchecked_;
};

}

#endif
