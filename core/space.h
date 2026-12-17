#ifndef BROWSER_CORE_SPACE_H_
#define BROWSER_CORE_SPACE_H_

#include <cstdint>
#include <map>
#include <optional>
#include <set>
#include <string>
#include <vector>

#include "base/functional/function_ref.h"
#include "base/uuid.h"
#include "browser_core/public/browser_core.h"
#include "browser_core/split_view.h"
#include "components/sync/base/unique_position.h"
#include "url/gurl.h"

namespace browser_core {

class Space {
 public:
  static constexpr size_t kMaxPanes = kMaxSplitPanes;

  struct Node {
    base::Uuid id;
    syncer::UniquePosition position;
  };

  struct Agent {
    std::string id;
    std::string name;
  };

  static Space* Create(std::string name,
                       bc_id id = 0,
                       std::optional<Agent> agent = std::nullopt,
                       size_t at = SIZE_MAX);
  enum class Own {
    kPrivate,
    kLittle,
    kBlank,
  };
  static Space* CreateOwn(std::string profile, Own own);
  static void Delete(bc_id id);
  static void MoveAfter(bc_id id, bc_id after);
  static Space* FromId(bc_id id);
  static std::vector<Space*> All();
  static Space* WithNode(const base::Uuid& node);
  static Space* Holding(bc_id tab);
  static Space* HoldingFolder(bc_id folder);
  static bool AgentMayAct(const std::string& agent, bc_id tab);

  Space(const Space&) = delete;
  Space& operator=(const Space&) = delete;

  bc_id id() const { return id_; }
  const std::string& name() const { return name_; }
  std::optional<uint32_t> color() const { return color_; }
  const std::string& icon() const { return icon_; }
  const std::string& theme() const { return theme_; }
  bool touched() const { return touched_; }
  void SetTouched(bool touched) { touched_ = touched; }
  const std::string& profile() const { return profile_; }
  const std::optional<Agent>& agent() const { return agent_; }
  bool own() const { return own_.has_value(); }
  bool off_the_record() const { return own_ == Own::kPrivate || private_session_; }
  bool private_session() const { return private_session_; }
  bool little() const { return own_ == Own::kLittle; }
  bool blank() const { return own_ == Own::kBlank; }
  const Node& node() const { return node_; }
  const Node* NodeOf(bc_id id) const;
  bc_id TabWithNode(const base::Uuid& node) const;
  void RestoreNodes(const Node& space, const std::map<bc_id, Node>& rows);
  const std::vector<bc_id>& pinned_rows() const { return pinned_; }
  std::vector<bc_id> pinned() const;
  const std::vector<bc_id>& today() const { return today_; }
  bool Has(bc_id tab) const;
  bool IsPinned(bc_id tab) const;
  GURL PinnedUrl(bc_id tab) const;
  std::vector<bc_id> Panes(bc_id tab) const;
  bool IsFolder(bc_id id) const { return folders_.contains(id); }
  bool IsTodayFolder(bc_id id) const;
  std::vector<bc_id> TodayFolders() const;
  std::vector<bc_id> TodayFolderTabs(bc_id folder) const;
  bc_id FolderOf(bc_id id) const;
  bool Within(bc_id id, bc_id folder) const;
  std::string FolderName(bc_id folder) const;
  std::string FolderIcon(bc_id folder) const;
  bool IsOpen(bc_id folder) const;
  int FolderLive(bc_id folder) const;
  bc_id LiveFolderOf(int source) const;
  bool TakesLiveFolder(int source) const;
  bool pinned_open() const { return pinned_open_; }

  void SetName(std::string name);
  void SetColor(std::optional<uint32_t> color);
  void SetIcon(std::string icon);
  void SetTheme(std::string theme);
  void SetProfile(std::string profile);
  void SetPrivateSession();

  void Add(bc_id tab, bc_id opener, bool foreground);
  void AddOpenedOver(bc_id tab, bc_id shown);
  void UserShowed(bc_id was, bc_id shown);
  void ForgetOpeners();
  void AddAt(bc_id tab, size_t index);
  void AddPinned(bc_id tab, bc_id folder, size_t index, GURL url);
  void Pin(bc_id tab, base::FunctionRef<GURL(bc_id)> url_of);
  void Unpin(bc_id tab);
  void SetPinnedUrl(bc_id tab, GURL url);
  void Move(bc_id tab,
            bool pinned,
            bc_id folder,
            size_t index,
            base::FunctionRef<GURL(bc_id)> url_of);
  void Remove(bc_id tab);
  void Expect(bc_id tab);

  bc_id AddFolder(std::string name, bc_id folder, size_t index);
  bc_id AddTodayFolder(std::string name, const std::vector<bc_id>& tabs);
  void MoveFolder(bc_id folder,
                  bool pinned,
                  bc_id to,
                  size_t index,
                  base::FunctionRef<GURL(bc_id)> url_of);
  void RenameFolder(bc_id folder, std::string name);
  void SetFolderIcon(bc_id folder, std::string icon);
  void SetFolderLive(bc_id folder, int source);
  void SetOpen(bc_id folder, bool open);
  void SetPinnedOpen(bool open);
  void DeleteFolder(bc_id folder);
  void TakeFolder(Space& from, bc_id folder, const std::map<bc_id, bc_id>& copies);
  // Swaps each tab for its copy (a tab absent from `copies` stays), keeping every
  // row's place, folder, node, opener and split.
  void Retab(const std::map<bc_id, bc_id>& copies);

  bool Split(bc_id tab,
             bc_id with,
             GURL url,
             bool left = false,
             std::optional<bool> stacked = std::nullopt);
  void Separate(bc_id tab);
  bool MoveInSplit(bc_id tab, size_t index);
  bool Stacked(bc_id tab) const;
  bool SetStacked(bc_id tab, bool stacked);
  std::string SplitLayout(bc_id tab) const;
  bool SetSplitLayout(bc_id tab, std::string layout);
  std::vector<double> Shares(bc_id tab) const;
  bool SetShares(bc_id tab, std::vector<double> shares);
  bc_id Expanded(bc_id tab) const;
  bool SetExpanded(bc_id tab, bool expanded);

  std::string SplitName(bc_id tab) const;
  std::string SplitIcon(bc_id tab) const;
  bool SetSplitName(bc_id tab, std::string name);
  bool SetSplitIcon(bc_id tab, std::string icon);

  bc_id LastLoadedPinned(base::FunctionRef<bool(bc_id)> loaded) const;
  bc_id NextAfterLeaving(bc_id leaving, base::FunctionRef<bool(bc_id)> loaded) const;

 private:
  Space(bc_id id, std::string name, std::optional<Agent> agent);

  bc_id OpenerOf(bc_id tab) const;
  void ForgetOpener(bc_id tab);
  bc_id NearestOpenedBy(bc_id opener, size_t index) const;
  std::vector<SplitView>::iterator SplitOf(bc_id tab);
  std::vector<SplitView>::const_iterator SplitOf(bc_id tab) const;
  size_t OutsideSplits(const std::vector<bc_id>& tabs, size_t index) const;
  void LeaveSplit(bc_id tab);
  void PlaceRows();
  static void PlaceSpaces();
  size_t TodayAt(size_t index) const;
  void KeepTodayFolders();
  void TakeTodayFolder(Space& from, bc_id folder, const std::map<bc_id, bc_id>& copies);
  size_t EndOf(bc_id folder) const;
  size_t PinnedAt(bc_id folder, size_t index) const;
  void ReportChanged();

  const bc_id id_;
  const std::optional<Agent> agent_;
  std::string name_;
  std::optional<uint32_t> color_;
  std::string icon_;
  std::string theme_;
  std::string profile_;
  bool touched_ = false;
  std::optional<Own> own_;
  bool private_session_ = false;
  Node node_;
  std::vector<bc_id> pinned_;
  std::map<bc_id, Node> nodes_;
  std::map<bc_id, GURL> pinned_urls_;
  struct Folder {
    std::string name;
    std::string icon;
    bool open = true;
    int live = 0;
    bool today = false;
  };
  std::map<bc_id, Folder> folders_;
  bool pinned_open_ = true;
  std::map<bc_id, bc_id> folder_of_;
  std::vector<bc_id> today_;
  std::set<bc_id> expected_;
  std::map<bc_id, bc_id> openers_;
  std::vector<SplitView> splits_;
};

}

#endif
