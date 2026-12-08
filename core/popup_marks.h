#ifndef BROWSER_CORE_POPUP_MARKS_H_
#define BROWSER_CORE_POPUP_MARKS_H_

#include <cstddef>
#include <cstdint>
#include <map>

namespace browser_core {

class PopupMarks {
 public:
  PopupMarks();
  PopupMarks(const PopupMarks&) = delete;
  PopupMarks& operator=(const PopupMarks&) = delete;
  ~PopupMarks();

  bool Set(uint64_t tab, size_t blocked);
  size_t Blocked(uint64_t tab) const;
  void Forget(uint64_t tab);

 private:
  std::map<uint64_t, size_t> blocked_;
};

}

#endif
