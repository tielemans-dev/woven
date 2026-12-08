#include "browser_core/native_ad_block.h"

#include <algorithm>
#include <atomic>
#include <cstdint>
#include <cstdio>
#include <functional>
#include <iterator>
#include <map>
#include <memory>
#include <optional>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

#include "base/byte_size.h"
#include "base/command_line.h"
#include "base/containers/span.h"
#include "base/functional/bind.h"
#include "base/json/json_reader.h"
#include "base/json/json_writer.h"
#include "base/location.h"
#include "base/memory/scoped_refptr.h"
#include "base/memory/weak_ptr.h"
#include "base/no_destructor.h"
#include "base/strings/escape.h"
#include "base/strings/strcat.h"
#include "base/strings/string_split.h"
#include "base/strings/string_util.h"
#include "base/supports_user_data.h"
#include "base/task/sequenced_task_runner.h"
#include "base/task/thread_pool.h"
#include "base/time/time.h"
#include "base/values.h"
#include "browser_core/ad_block.h"
#include "browser_core/ad_block_page.mojom.h"
#include "browser_core/agent_autofill.h"
#include "browser_core/host.h"
#include "browser_core/popup_hold.h"
#include "browser_core/public/browser_core.h"
#include "browser_core/space.h"
#include "browser_core/tab.h"
#include "content/public/browser/browser_context.h"
#include "content/public/browser/browser_task_traits.h"
#include "content/public/browser/browser_thread.h"
#include "content/public/browser/global_routing_id.h"
#include "content/public/browser/navigation_controller.h"
#include "content/public/browser/navigation_entry.h"
#include "content/public/browser/navigation_handle.h"
#include "content/public/browser/navigation_throttle.h"
#include "content/public/browser/navigation_throttle_registry.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/web_contents.h"
#include "content/public/browser/web_contents_observer.h"
#include "content/public/browser/web_contents_user_data.h"
#include "mojo/public/cpp/bindings/associated_remote.h"
#include "mojo/public/cpp/bindings/pending_receiver.h"
#include "mojo/public/cpp/bindings/pending_remote.h"
#include "mojo/public/cpp/bindings/receiver.h"
#include "mojo/public/cpp/bindings/receiver_set.h"
#include "mojo/public/cpp/bindings/remote.h"
#include "mojo/public/cpp/system/data_pipe.h"
#include "net/base/data_url.h"
#include "net/base/net_errors.h"
#include "net/http/http_response_headers.h"
#include "net/url_request/redirect_info.h"
#include "services/metrics/public/cpp/ukm_source_id.h"
#include "services/network/public/cpp/resource_request.h"
#include "services/network/public/cpp/url_loader_completion_status.h"
#include "services/network/public/cpp/url_loader_factory_builder.h"
#include "services/network/public/mojom/early_hints.mojom.h"
#include "services/network/public/mojom/fetch_api.mojom.h"
#include "services/network/public/mojom/url_loader.mojom.h"
#include "services/network/public/mojom/url_loader_factory.mojom.h"
#include "services/network/public/mojom/url_response_head.mojom.h"
#include "third_party/blink/public/common/associated_interfaces/associated_interface_provider.h"
#include "url/gurl.h"

#if defined(USE_AURA)
#include "ui/aura/window.h"
#endif

namespace browser_core {

namespace {

constexpr char kEngineSwitch[] = "ad-block-engine";
constexpr char kNative[] = "native";

std::atomic<bool> g_on{true};

scoped_refptr<base::SequencedTaskRunner> Sequence() {
  static base::NoDestructor<scoped_refptr<base::SequencedTaskRunner>> sequence(
      base::ThreadPool::CreateSequencedTaskRunner(
          {base::MayBlock(), base::TaskPriority::USER_BLOCKING,
           base::TaskShutdownBehavior::SKIP_ON_SHUTDOWN}));
  return *sequence;
}

void Append(void* out, const char* text, size_t size) {
  static_cast<std::string*>(out)->append(text, size);
}

const char* TypeOf(const network::ResourceRequest& request) {
  using network::mojom::RequestDestination;
  switch (request.destination) {
    case RequestDestination::kDocument:
      return "document";
    case RequestDestination::kFrame:
    case RequestDestination::kIframe:
    case RequestDestination::kFencedframe:
      return "subdocument";
    case RequestDestination::kScript:
    case RequestDestination::kWorker:
    case RequestDestination::kSharedWorker:
    case RequestDestination::kServiceWorker:
    case RequestDestination::kAudioWorklet:
    case RequestDestination::kPaintWorklet:
      return "script";
    case RequestDestination::kStyle:
      return "stylesheet";
    case RequestDestination::kImage:
      return "image";
    case RequestDestination::kFont:
      return "font";
    case RequestDestination::kAudio:
    case RequestDestination::kVideo:
    case RequestDestination::kTrack:
      return "media";
    case RequestDestination::kObject:
    case RequestDestination::kEmbed:
      return "object";
    case RequestDestination::kEmpty:
      return request.keepalive ? "ping" : "xmlhttprequest";
    default:
      return "other";
  }
}

std::string SourceOf(const network::ResourceRequest& request) {
  return request.request_initiator ? request.request_initiator->GetURL().spec() : std::string();
}

bool Asks(const GURL& url) {
  return g_on.load(std::memory_order_relaxed) && Host().ad_block_request &&
         url.SchemeIsHTTPOrHTTPS();
}

int AskHost(const GURL& url, const std::string& source, const char* type, std::string* answer) {
  const bc_host& host = Host();
  return host.ad_block_request(host.context, url.spec().c_str(), source.c_str(), type, &Append,
                               answer);
}

int Ask(const GURL& url, const std::string& source, const char* type, std::string* answer) {
  return Asks(url) ? AskHost(url, source, type, answer) : BC_AD_BLOCK_ALLOW;
}

int Ask(const network::ResourceRequest& request, std::string* answer) {
  if (request.destination == network::mojom::RequestDestination::kDocument ||
      !Asks(request.url)) {
    return BC_AD_BLOCK_ALLOW;
  }
  return AskHost(request.url, SourceOf(request), TypeOf(request), answer);
}

constexpr size_t kPagesCounted = 8;

constexpr base::TimeDelta kCountEvery = base::Seconds(1);

struct Counted {
  int64_t page = ukm::kInvalidSourceId;
  int blocked = 0;
};

std::map<int, std::vector<Counted>>& Counts() {
  static base::NoDestructor<std::map<int, std::vector<Counted>>> counts;
  return *counts;
}

struct Watched {
  int tab = 0;
  int64_t page = ukm::kInvalidSourceId;
  int watch = 0;
  base::TimeTicks sent;
  bool waiting = false;
};
Watched& Watching() {
  static Watched watched;
  return watched;
}

base::RepeatingCallback<void(int)>& Watcher() {
  static base::NoDestructor<base::RepeatingCallback<void(int)>> watcher;
  return *watcher;
}
int g_watch = 0;

void Heard(int watch, int blocked) {
  if (watch == g_watch && Watcher()) {
    Watcher().Run(blocked);
  }
}

void SendCount() {
  Watched& watched = Watching();
  if (!watched.tab) {
    return;
  }
  int blocked = 0;
  if (const auto tab = Counts().find(watched.tab); tab != Counts().end()) {
    if (const auto it = std::ranges::find(tab->second, watched.page, &Counted::page);
        it != tab->second.end()) {
      blocked = it->blocked;
    }
  }
  watched.sent = base::TimeTicks::Now();
  content::GetUIThreadTaskRunner({})->PostTask(FROM_HERE,
                                               base::BindOnce(&Heard, watched.watch, blocked));
}

void Watch(int tab, int64_t page, int watch) {
  Watched& watched = Watching();
  watched.tab = tab;
  watched.page = page;
  watched.watch = watch;
  SendCount();
}

void CountBlocked(int tab, int64_t page) {
  if (!tab || page == ukm::kInvalidSourceId) {
    return;
  }
  const auto counts = Counts().find(tab);
  if (counts == Counts().end()) {
    return;
  }
  std::vector<Counted>& pages = counts->second;
  auto it = std::ranges::find(pages, page, &Counted::page);
  if (it == pages.end()) {
    if (pages.size() == kPagesCounted) {
      pages.erase(pages.begin());
    }
    pages.push_back(Counted{.page = page});
    it = std::prev(pages.end());
  } else {
    it = std::rotate(it, it + 1, pages.end());
  }
  ++it->blocked;
  Watched& watched = Watching();
  if (watched.tab != tab || watched.page != page || watched.waiting) {
    return;
  }
  const base::TimeDelta wait = watched.sent + kCountEvery - base::TimeTicks::Now();
  if (!wait.is_positive()) {
    SendCount();
    return;
  }
  watched.waiting = true;
  Sequence()->PostDelayedTask(FROM_HERE, base::BindOnce([] {
                                Watching().waiting = false;
                                SendCount();
                              }),
                              wait);
}

class CountedTab : public content::WebContentsUserData<CountedTab> {
 public:
  ~CountedTab() override {
    Sequence()->PostTask(FROM_HERE, base::BindOnce([](int id) { Counts().erase(id); }, id_));
  }

  int id() const { return id_; }

 private:
  friend WebContentsUserData;
  explicit CountedTab(content::WebContents* contents)
      : WebContentsUserData(*contents), id_(++next_id_) {
    Sequence()->PostTask(FROM_HERE, base::BindOnce([](int id) { Counts().try_emplace(id); }, id_));
  }

  static inline int next_id_ = 0;
  const int id_;

  WEB_CONTENTS_USER_DATA_KEY_DECL();
};

WEB_CONTENTS_USER_DATA_KEY_IMPL(CountedTab);

int CountedTabOf(content::WebContents* contents) {
  CountedTab::CreateForWebContents(contents);
  return CountedTab::FromWebContents(contents)->id();
}

void Block(mojo::PendingRemote<network::mojom::URLLoaderClient> client) {
  mojo::Remote<network::mojom::URLLoaderClient>(std::move(client))
      ->OnComplete(network::URLLoaderCompletionStatus(net::ERR_BLOCKED_BY_CLIENT));
}

void StandIn(const GURL& url, mojo::PendingRemote<network::mojom::URLLoaderClient> pending) {
  std::string mime_type;
  std::string charset;
  std::string data;
  mojo::ScopedDataPipeProducerHandle producer;
  mojo::ScopedDataPipeConsumerHandle consumer;
  if (!net::DataURL::Parse(url, &mime_type, &charset, &data) ||
      mojo::CreateDataPipe(static_cast<uint32_t>(std::max<size_t>(data.size(), 1)), producer,
                           consumer) != MOJO_RESULT_OK ||
      (!data.empty() && producer->WriteAllData(base::as_byte_span(data)) != MOJO_RESULT_OK)) {
    Block(std::move(pending));
    return;
  }
  producer.reset();
  auto head = network::mojom::URLResponseHead::New();
  head->mime_type = mime_type;
  head->charset = charset;
  head->content_length = static_cast<int64_t>(data.size());
  head->headers = net::HttpResponseHeaders::TryToCreate(base::StrCat(
      {"HTTP/1.1 200 OK\nContent-Type: ", mime_type, "\nAccess-Control-Allow-Origin: *\n\n"}));
  mojo::Remote<network::mojom::URLLoaderClient> client(std::move(pending));
  client->OnReceiveResponse(std::move(head), std::move(consumer), std::nullopt);
  network::URLLoaderCompletionStatus status(net::OK);
  status.decoded_body_length = base::ByteSize(data.size());
  client->OnComplete(status);
}

class AtResponse : public network::mojom::URLLoaderClient {
 public:
  AtResponse(const AtResponse&) = delete;
  AtResponse& operator=(const AtResponse&) = delete;

  static mojo::PendingRemote<network::mojom::URLLoaderClient> Watch(
      const network::ResourceRequest& request,
      const std::string& names,
      mojo::PendingRemote<network::mojom::URLLoaderClient> client,
      int tab,
      int64_t page) {
    mojo::PendingRemote<network::mojom::URLLoaderClient> watched;
    new AtResponse(request, names, watched.InitWithNewPipeAndPassReceiver(), std::move(client),
                   tab, page);
    return watched;
  }

  void OnReceiveEarlyHints(network::mojom::EarlyHintsPtr early_hints) override {
    client_->OnReceiveEarlyHints(std::move(early_hints));
  }
  void OnReceiveResponse(network::mojom::URLResponseHeadPtr head,
                         mojo::ScopedDataPipeConsumerHandle body,
                         std::optional<mojo_base::BigBuffer> cached_metadata) override {
    if (Blocks(*head)) {
      Fail();
      return;
    }
    client_->OnReceiveResponse(std::move(head), std::move(body), std::move(cached_metadata));
  }
  void OnReceiveRedirect(const net::RedirectInfo& redirect_info,
                         network::mojom::URLResponseHeadPtr head) override {
    if (Blocks(*head)) {
      Fail();
      return;
    }
    std::string answer;
    switch (Ask(redirect_info.new_url, source_, type_, &answer)) {
      case BC_AD_BLOCK_BLOCK:
      case BC_AD_BLOCK_REDIRECT:
        Fail();
        return;
      case BC_AD_BLOCK_AT_RESPONSE:
        names_ = Names(answer);
        break;
      default:
        asking_ = false;
        break;
    }
    url_ = redirect_info.new_url;
    method_ = redirect_info.new_method;
    client_->OnReceiveRedirect(redirect_info, std::move(head));
  }
  void OnUploadProgress(int64_t current_position,
                        int64_t total_size,
                        OnUploadProgressCallback callback) override {
    client_->OnUploadProgress(current_position, total_size, std::move(callback));
  }
  void OnTransferSizeUpdated(int32_t transfer_size_diff) override {
    client_->OnTransferSizeUpdated(transfer_size_diff);
  }
  void OnComplete(const network::URLLoaderCompletionStatus& status) override {
    client_->OnComplete(status);
    delete this;
  }

 private:
  AtResponse(const network::ResourceRequest& request,
             const std::string& names,
             mojo::PendingReceiver<network::mojom::URLLoaderClient> receiver,
             mojo::PendingRemote<network::mojom::URLLoaderClient> client,
             int tab,
             int64_t page)
      : tab_(tab),
        page_(page),
        source_(SourceOf(request)),
        type_(TypeOf(request)),
        url_(request.url),
        method_(request.method),
        names_(Names(names)),
        receiver_(this, std::move(receiver)),
        client_(std::move(client)) {
    receiver_.set_disconnect_handler(base::BindOnce(&AtResponse::Gone, base::Unretained(this)));
    client_.set_disconnect_handler(base::BindOnce(&AtResponse::Gone, base::Unretained(this)));
  }
  ~AtResponse() override = default;

  static std::vector<std::string> Names(const std::string& names) {
    return base::SplitString(names, "\n", base::TRIM_WHITESPACE, base::SPLIT_WANT_NONEMPTY);
  }

  bool Blocks(const network::mojom::URLResponseHead& head) const {
    const bc_host& host = Host();
    if (!asking_ || !g_on.load(std::memory_order_relaxed) || !host.ad_block_response) {
      return false;
    }
    std::string headers;
    if (head.headers) {
      for (const std::string& wanted : names_) {
        size_t iter = 0;
        std::string name;
        std::string value;
        while (head.headers->EnumerateHeaderLines(&iter, &name, &value)) {
          if (base::EqualsCaseInsensitiveASCII(name, wanted)) {
            base::StrAppend(&headers, {wanted, ": ", value, "\n"});
            break;
          }
        }
      }
    }
    return host.ad_block_response(host.context, url_.spec().c_str(), source_.c_str(), type_,
                                  method_.c_str(), headers.c_str()) == BC_AD_BLOCK_BLOCK;
  }

  void Fail() {
    CountBlocked(tab_, page_);
    client_->OnComplete(network::URLLoaderCompletionStatus(net::ERR_BLOCKED_BY_CLIENT));
    delete this;
  }
  void Gone() { delete this; }

  const int tab_;
  const int64_t page_;
  const std::string source_;
  const char* const type_;
  GURL url_;
  std::string method_;
  std::vector<std::string> names_;
  bool asking_ = true;
  mojo::Receiver<network::mojom::URLLoaderClient> receiver_;
  mojo::Remote<network::mojom::URLLoaderClient> client_;
};

class Proxy : public network::mojom::URLLoaderFactory {
 public:
  Proxy(const Proxy&) = delete;
  Proxy& operator=(const Proxy&) = delete;

  static void Start(mojo::PendingReceiver<network::mojom::URLLoaderFactory> receiver,
                    mojo::PendingRemote<network::mojom::URLLoaderFactory> target,
                    int tab,
                    int64_t page) {
    new Proxy(std::move(receiver), std::move(target), tab, page);
  }

  void CreateLoaderAndStart(
      mojo::PendingReceiver<network::mojom::URLLoader> loader,
      int32_t request_id,
      uint32_t options,
      const network::ResourceRequest& request,
      mojo::PendingRemote<network::mojom::URLLoaderClient> client,
      const net::MutableNetworkTrafficAnnotationTag& traffic_annotation) override {
    std::string answer;
    switch (Ask(request, &answer)) {
      case BC_AD_BLOCK_BLOCK:
        CountBlocked(tab_, page_);
        Block(std::move(client));
        return;
      case BC_AD_BLOCK_REDIRECT:
        CountBlocked(tab_, page_);
        StandIn(GURL(answer), std::move(client));
        return;
      case BC_AD_BLOCK_REWRITE:
        if (const GURL to(answer); to.is_valid() && to.SchemeIsHTTPOrHTTPS()) {
          network::ResourceRequest rewritten(request);
          rewritten.url = to;
          target_->CreateLoaderAndStart(std::move(loader), request_id, options, rewritten,
                                        std::move(client), traffic_annotation);
          return;
        }
        break;
      case BC_AD_BLOCK_AT_RESPONSE:
        target_->CreateLoaderAndStart(std::move(loader), request_id, options, request,
                                      AtResponse::Watch(request, answer, std::move(client),
                                                        tab_, page_),
                                      traffic_annotation);
        return;
      default:
        break;
    }
    target_->CreateLoaderAndStart(std::move(loader), request_id, options, request,
                                  std::move(client), traffic_annotation);
  }
  void Clone(mojo::PendingReceiver<network::mojom::URLLoaderFactory> receiver) override {
    receivers_.Add(this, std::move(receiver));
  }

 private:
  Proxy(mojo::PendingReceiver<network::mojom::URLLoaderFactory> receiver,
        mojo::PendingRemote<network::mojom::URLLoaderFactory> target,
        int tab,
        int64_t page)
      : target_(std::move(target)), tab_(tab), page_(page) {
    receivers_.Add(this, std::move(receiver));
    receivers_.set_disconnect_handler(
        base::BindRepeating(&Proxy::OnProxyGone, base::Unretained(this)));
    target_.set_disconnect_handler(base::BindOnce(&Proxy::OnTargetGone, base::Unretained(this)));
  }
  ~Proxy() override = default;

  void OnProxyGone() {
    if (receivers_.empty()) {
      delete this;
    }
  }
  void OnTargetGone() { delete this; }

  mojo::ReceiverSet<network::mojom::URLLoaderFactory> receivers_;
  mojo::Remote<network::mojom::URLLoaderFactory> target_;
  const int tab_;
  const int64_t page_;
};

struct Page {
  std::string css;
  std::string script;
  std::string isolated;
  bool generic = false;
  std::string exceptions = "[]";
};

bool InOneRule(const std::string* text) {
  return text && text->find_first_of("{}") == std::string::npos &&
         text->find("/*") == std::string::npos;
}

void AppendRules(const base::ListValue& selectors, std::string& css) {
  for (const base::Value& selector : selectors) {
    const std::string* text = selector.GetIfString();
    if (InOneRule(text)) {
      base::StrAppend(&css, {*text, "{display:none!important}\n"});
    }
  }
}

void AppendStyles(const base::ListValue& styles, std::string& css) {
  for (const base::Value& style : styles) {
    const base::ListValue* pair = style.GetIfList();
    if (!pair || pair->size() != 2) {
      continue;
    }
    const std::string* selector = (*pair)[0].GetIfString();
    const std::string* declarations = (*pair)[1].GetIfString();
    if (InOneRule(selector) && InOneRule(declarations)) {
      base::StrAppend(&css, {*selector, "{", *declarations, "}\n"});
    }
  }
}

Page PageOf(const GURL& url) {
  Page page;
  const bc_host& host = Host();
  if (!g_on.load(std::memory_order_relaxed) || !host.ad_block_page) {
    return page;
  }
  std::string answer;
  host.ad_block_page(host.context, url.spec().c_str(), &Append, &answer);
  std::optional<base::DictValue> fields = base::JSONReader::ReadDict(answer, base::JSON_PARSE_RFC);
  if (!fields) {
    return page;
  }
  if (const base::ListValue* hide = fields->FindList("hide")) {
    AppendRules(*hide, page.css);
  }
  if (const base::ListValue* styles = fields->FindList("styles")) {
    AppendStyles(*styles, page.css);
  }
  if (const std::string* script = fields->FindString("script")) {
    page.script = *script;
  }
  if (const std::string* isolated = fields->FindString("isolated")) {
    page.isolated = *isolated;
  }
  page.generic = fields->FindBool("generic").value_or(false) && host.ad_block_hide;
  if (const base::ListValue* exceptions = fields->FindList("exceptions")) {
    page.exceptions = base::WriteJson(*exceptions).value_or("[]");
  }
  return page;
}

std::string HideOf(const std::vector<std::string>& classes,
                   const std::vector<std::string>& ids,
                   const std::string& exceptions) {
  std::string css;
  const bc_host& host = Host();
  if (!g_on.load(std::memory_order_relaxed) || !host.ad_block_hide) {
    return css;
  }
  const auto json = [](const std::vector<std::string>& names) {
    base::ListValue list;
    for (const std::string& name : names) {
      list.Append(name);
    }
    return base::WriteJson(list).value_or("[]");
  };
  std::string answer;
  host.ad_block_hide(host.context, json(classes).c_str(), json(ids).c_str(), exceptions.c_str(),
                     &Append, &answer);
  if (std::optional<base::Value> selectors = base::JSONReader::Read(answer, base::JSON_PARSE_RFC);
      selectors && selectors->is_list()) {
    AppendRules(selectors->GetList(), css);
  }
  return css;
}

constexpr size_t kMostNames = 4096;
constexpr size_t kLongestName = 256;

std::vector<std::string> Bounded(std::vector<std::string> names) {
  std::erase_if(names, [](const std::string& name) { return name.size() > kLongestName; });
  if (names.size() > kMostNames) {
    names.resize(kMostNames);
  }
  return names;
}

class PageSender : public content::WebContentsObserver,
                   public content::WebContentsUserData<PageSender>,
                   public mojom::AdBlockHide {
 public:
  PageSender(const PageSender&) = delete;
  PageSender& operator=(const PageSender&) = delete;
  ~PageSender() override = default;

  void Keep(int64_t navigation, Page page) { pages_[navigation] = std::move(page); }

  void ReadyToCommitNavigation(content::NavigationHandle* navigation) override {
    auto it = pages_.find(navigation->GetNavigationId());
    if (it == pages_.end()) {
      return;
    }
    Page page = std::move(it->second);
    pages_.erase(it);
    if (page.css.empty() && page.script.empty() && page.isolated.empty() && !page.generic) {
      return;
    }
    mojo::PendingRemote<mojom::AdBlockHide> hide;
    if (page.generic) {
      hides_.Add(this, hide.InitWithNewPipeAndPassReceiver(), std::move(page.exceptions));
    }
    mojo::AssociatedRemote<mojom::AdBlockPage> agent;
    navigation->GetRenderFrameHost()->GetRemoteAssociatedInterfaces()->GetInterface(&agent);
    agent->UseForNextDocument(navigation->GetURL().spec(), page.css, page.script, page.isolated,
                              std::move(hide));
  }
  void DidFinishNavigation(content::NavigationHandle* navigation) override {
    pages_.erase(navigation->GetNavigationId());
  }

 private:
  friend class content::WebContentsUserData<PageSender>;

  explicit PageSender(content::WebContents* contents)
      : content::WebContentsObserver(contents),
        content::WebContentsUserData<PageSender>(*contents) {}

  void Hide(const std::vector<std::string>& classes,
            const std::vector<std::string>& ids,
            HideCallback answer) override {
    Sequence()->PostTaskAndReplyWithResult(
        FROM_HERE,
        base::BindOnce(&HideOf, Bounded(classes), Bounded(ids), hides_.current_context()),
        std::move(answer));
  }

  std::map<int64_t, Page> pages_;
  mojo::ReceiverSet<mojom::AdBlockHide, std::string> hides_;

  WEB_CONTENTS_USER_DATA_KEY_DECL();
};

WEB_CONTENTS_USER_DATA_KEY_IMPL(PageSender);

bool BlocksPage(const GURL& url) {
  const bc_host& host = Host();
  if (!g_on.load(std::memory_order_relaxed) || !host.ad_block_request) {
    return false;
  }
  std::string answer;
  const int verdict = host.ad_block_request(host.context, url.spec().c_str(), url.spec().c_str(),
                                            "document", &Append, &answer);
  return verdict == BC_AD_BLOCK_BLOCK || verdict == BC_AD_BLOCK_REDIRECT;
}

enum class Decision {
  kLoad,
  kWarn,
  kClose,
};

Decision Decide(const GURL& url, const std::optional<GURL>& opener, bool warns) {
  const bc_host& host = Host();
  if (opener && g_on.load(std::memory_order_relaxed) && host.ad_block_request) {
    std::string answer;
    if (host.ad_block_request(host.context, url.spec().c_str(), opener->spec().c_str(), "popup",
                              &Append, &answer) == BC_AD_BLOCK_BLOCK) {
      return Decision::kClose;
    }
  }
  return warns && BlocksPage(url) ? Decision::kWarn : Decision::kLoad;
}

constexpr base::TimeDelta kLetThrough = base::Seconds(120);

class LetThrough : public base::SupportsUserData::Data {
 public:
  static LetThrough& For(content::BrowserContext* context) {
    auto* through = static_cast<LetThrough*>(context->GetUserData(kKey));
    if (!through) {
      auto made = std::make_unique<LetThrough>();
      through = made.get();
      context->SetUserData(kKey, std::move(made));
    }
    return *through;
  }

  void Let(std::string_view host) {
    until_[std::string(host)] = base::TimeTicks::Now() + kLetThrough;
  }

  bool Lets(std::string_view host) {
    const base::TimeTicks now = base::TimeTicks::Now();
    std::erase_if(until_, [now](const auto& entry) { return entry.second <= now; });
    for (;;) {
      if (auto it = until_.find(host); it != until_.end()) {
        it->second = now + kLetThrough;
        return true;
      }
      const size_t dot = host.find('.');
      if (dot == std::string_view::npos) {
        return false;
      }
      host.remove_prefix(dot + 1);
    }
  }

 private:
  static constexpr char kKey[] = "browser_core::AdBlockLetThrough";
  std::map<std::string, base::TimeTicks, std::less<>> until_;
};

struct Warned : public content::WebContentsUserData<Warned> {
  explicit Warned(content::WebContents* contents)
      : content::WebContentsUserData<Warned>(*contents) {}
  GURL url;
  WEB_CONTENTS_USER_DATA_KEY_DECL();
};

WEB_CONTENTS_USER_DATA_KEY_IMPL(Warned);

class GoneWatch : public content::WebContentsObserver {
 public:
  GoneWatch(content::WebContents* contents, base::OnceClosure gone)
      : content::WebContentsObserver(contents), gone_(std::move(gone)) {}
  void WebContentsDestroyed() override {
    Observe(nullptr);
    if (gone_) {
      std::move(gone_).Run();
    }
  }
  void Stop() {
    Observe(nullptr);
    gone_.Reset();
  }

 private:
  base::OnceClosure gone_;
};

class PopupHeld : public content::WebContentsUserData<PopupHeld>,
                  public content::WebContentsObserver {
 public:
  explicit PopupHeld(content::WebContents* contents)
      : content::WebContentsUserData<PopupHeld>(*contents),
        content::WebContentsObserver(contents) {}

  void Hold(content::WebContents* opener) {
    hold.Hold();
#if defined(USE_AURA)
    aura::Window* page = web_contents()->GetNativeView();
    if (hold.holding() && page && page->parent()) {
      page->parent()->RemoveChild(page);
    }
#endif
    if (hold.holding() && opener) {
      opener_ = std::make_unique<GoneWatch>(
          opener, base::BindOnce(&PopupHeld::OpenerGone, base::Unretained(this)));
    }
  }
  void OpenerGone() {
    hold.OpenerGone();
    Settled();
  }
  void Asking() { hold.Asking(); }
  void Decided(bool closes) {
    hold.Decided(closes);
    Settled();
  }
  void Ended() {
    hold.Ended();
    Settled();
  }

  void DidFinishNavigation(content::NavigationHandle* navigation) override {
    if (navigation->IsInPrimaryMainFrame()) {
      Ended();
    }
  }
  void PrimaryMainFrameRenderProcessGone(base::TerminationStatus status) override { Ended(); }

  PopupHold hold;

 private:
  void Settled() {
    if (hold.holding()) {
      return;
    }
    Observe(nullptr);
    if (opener_) {
      opener_->Stop();
      base::SequencedTaskRunner::GetCurrentDefault()->DeleteSoon(FROM_HERE, std::move(opener_));
    }
  }

  friend class content::WebContentsUserData<PopupHeld>;
  std::unique_ptr<GoneWatch> opener_;
  WEB_CONTENTS_USER_DATA_KEY_DECL();
};

WEB_CONTENTS_USER_DATA_KEY_IMPL(PopupHeld);

PopupHeld& PopupHeldFor(content::WebContents* contents) {
  PopupHeld::CreateForWebContents(contents);
  return *PopupHeld::FromWebContents(contents);
}

std::string WarningHtml(const GURL& url, bool can_open) {
  const std::string host = base::EscapeForHTML(url.host());
  const std::string address = base::EscapeForHTML(url.spec());
  return base::StrCat({R"html(<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1.0">
<title>Page blocked</title>
<style>
/* error_page.cc's: white words on the pane's colour, or in Light the palette's ink. */
:root { --ink: 255 255 255; }
@media (prefers-color-scheme: light) {
  :root { --ink: 22 20 15; }
}
html, body { height: 100%; margin: 0; background: transparent; }
body {
  display: flex; align-items: center; justify-content: center;
  font: 14px system-ui; color: rgb(var(--ink)); cursor: default; -webkit-user-select: none;
}
main {
  display: flex; flex-direction: column; align-items: center;
  max-width: 400px; padding: 0 24px; text-align: center;
}
h1 { margin: 0; font-size: 14px; font-weight: 500; }
p { margin: 4px 0 0; font-size: 13px; color: rgb(var(--ink) / 0.6); }
b { font-weight: 500; color: rgb(var(--ink)); }
#address {
  margin-top: 12px; max-width: 100%; overflow-wrap: anywhere; font-size: 11px;
  color: rgb(var(--ink) / 0.32); -webkit-user-select: text; cursor: text;
}
#actions { display: flex; gap: 8px; margin-top: 12px; }
button {
  height: 28px; padding: 0 12px; border: 0; border-radius: 6px;
  background: rgb(var(--ink) / 0.1); color: rgb(var(--ink)); font: 500 13px system-ui;
}
button:hover { background: rgb(var(--ink) / 0.12); }
[hidden] { display: none; }
</style>
</head>
<body>
<main>
<h1>Ad blocking stopped this page</h1>
<p><b>)html",
                       host, R"html(</b> is on a filter list in Settings › Ad blocking.</p>
<div id="address">)html",
                       address, R"html(</div>
<div id="actions">
<button id="back" hidden>Go back</button>
)html",
                       can_open ? base::StrCat({"<button id=\"open\" data-to=\"", address,
                                                "\">Open anyway</button>\n"})
                                : std::string(),
                       R"html(</div>
</main>
<script>
const back = document.getElementById('back');
if (history.length > 1) {
  back.hidden = false;
  back.onclick = () => history.back();
  back.focus();
}
// In this entry's place, so Go back from the page goes where the warning would have.
const open = document.getElementById('open');
if (open) {
  open.onclick = () => location.replace(open.dataset.to);
}
</script>
</body>
</html>
)html"});
}

void LogAgentWarned(content::WebContents* contents) {
  const Tab* tab = Tab::FromWebContents(contents);
  const Space* space = tab && IsAgentTab(contents) ? Space::Holding(tab->id()) : nullptr;
  if (!space || !space->agent() || !Host().agent_activity) {
    return;
  }
  const bc_agent_activity entry = {
      .agent = space->agent()->id.c_str(),
      .tab = tab->id(),
      .action = "blocked_page",
      .refused = "A filter list in Settings › Ad blocking names this page, and only the user "
                 "can open it anyway, in a tab of their own.",
  };
  Host().agent_activity(Host().context, &entry);
}

class PageThrottle : public content::NavigationThrottle {
 public:
  explicit PageThrottle(content::NavigationThrottleRegistry& registry)
      : content::NavigationThrottle(registry),
        page_of_tab_(!registry.GetNavigationHandle().GetParentFrameOrOuterDocument()) {}
  ~PageThrottle() override {
    if (PopupHeld* held = held_ ? PopupHeld::FromWebContents(held_.get()) : nullptr) {
      held->Ended();
    }
  }

  ThrottleCheckResult WillStartRequest() override { return Ask(true); }
  ThrottleCheckResult WillRedirectRequest() override { return Ask(false); }
  ThrottleCheckResult WillProcessResponse() override {
    if (!page_) {
      waiting_ = true;
      return DEFER;
    }
    Keep();
    return PROCEED;
  }
  const char* GetNameForLogging() override { return "browser_core::AdBlockPage"; }

 private:
  ThrottleCheckResult Ask(bool started) {
    page_.reset();
    const int asked = ++asked_;
    content::NavigationHandle* navigation = navigation_handle();
    const GURL& url = navigation->GetURL();
    bool checking = false;
    if (page_of_tab_) {
      content::WebContents* contents = navigation->GetWebContents();
      PopupHeld* held = PopupHeld::FromWebContents(contents);
      if (AdBlockingOffAt(contents->GetBrowserContext(), url)) {
        if (held) {
          held->Ended();
        }
        page_ = Page();
        return PROCEED;
      }
      const std::optional<GURL> opener = Opener();
      const bool warns = !LetThroughNow(url, started);
      checking = opener || warns;
      if (opener) {
        PopupHeldFor(contents).Asking();
        held_ = contents->GetWeakPtr();
      } else if (held) {
        held->Ended();
      }
      if (checking) {
        Sequence()->PostTaskAndReplyWithResult(
            FROM_HERE, base::BindOnce(&Decide, url, opener, warns),
            base::BindOnce(&PageThrottle::Checked, weak_factory_.GetWeakPtr(), asked));
      }
    }
    Sequence()->PostTaskAndReplyWithResult(
        FROM_HERE, base::BindOnce(&PageOf, url),
        base::BindOnce(&PageThrottle::Answer, weak_factory_.GetWeakPtr(), asked));
    return checking ? DEFER : PROCEED;
  }

  std::optional<GURL> Opener() {
    content::WebContents* contents = navigation_handle()->GetWebContents();
    content::NavigationEntry* shown = contents->GetController().GetLastCommittedEntry();
    if (!shown || !shown->IsInitialEntry() || !contents->HasLiveOriginalOpenerChain()) {
      return std::nullopt;
    }
    const GURL opener = contents->GetFirstWebContentsInLiveOriginalOpenerChain()
                            ->GetPrimaryMainFrame()
                            ->GetLastCommittedURL();
    if (!opener.SchemeIsHTTPOrHTTPS() ||
        AdBlockingOffAt(contents->GetBrowserContext(), opener)) {
      return std::nullopt;
    }
    return opener;
  }

  bool LetThroughNow(const GURL& url, bool started) {
    content::NavigationHandle* navigation = navigation_handle();
    content::WebContents* contents = navigation->GetWebContents();
    if (IsAgentTab(contents)) {
      return false;
    }
    LetThrough& through = LetThrough::For(contents->GetBrowserContext());
    if (started && OpensWarning(url)) {
      through.Let(url.host());
    }
    return through.Lets(url.host());
  }

  bool OpensWarning(const GURL& url) {
    content::NavigationHandle* navigation = navigation_handle();
    content::WebContents* contents = navigation->GetWebContents();
    const Warned* warned = Warned::FromWebContents(contents);
    content::RenderFrameHost* page = contents->GetPrimaryMainFrame();
    if (!warned || warned->url != url || !navigation->IsInPrimaryMainFrame() ||
        !navigation->IsRendererInitiated() || !navigation->HasUserGesture() ||
        !navigation->GetInitiatorFrameToken() || !page->IsErrorDocument() ||
        page->GetLastCommittedURL() != url) {
      return false;
    }
    return content::RenderFrameHost::FromFrameToken(content::GlobalRenderFrameHostToken(
               navigation->GetInitiatorProcessId(), *navigation->GetInitiatorFrameToken())) ==
           page;
  }

  void Checked(int asked, Decision decision) {
    if (asked != asked_) {
      return;
    }
    content::WebContents* contents = navigation_handle()->GetWebContents();
    if (PopupHeld* held = PopupHeld::FromWebContents(contents)) {
      held->Decided(decision == Decision::kClose);
    }
    if (decision == Decision::kLoad) {
      Resume();
      return;
    }
    if (decision == Decision::kClose) {
      base::SequencedTaskRunner::GetCurrentDefault()->PostTask(
          FROM_HERE, base::BindOnce(
                         [](base::WeakPtr<content::WebContents> tab) {
                           if (tab) {
                             tab->Close();
                           }
                         },
                         contents->GetWeakPtr()));
      CancelDeferredNavigation(CANCEL_AND_IGNORE);
      return;
    }
    const GURL url = navigation_handle()->GetURL();
    if (navigation_handle()->IsInPrimaryMainFrame()) {
      Warned::CreateForWebContents(contents);
      Warned::FromWebContents(contents)->url = url;
      LogAgentWarned(contents);
    }
    CancelDeferredNavigation(
        {CANCEL, net::ERR_BLOCKED_BY_CLIENT, WarningHtml(url, !IsAgentTab(contents))});
  }
  void Answer(int asked, Page page) {
    if (asked != asked_) {
      return;
    }
    page_ = std::move(page);
    if (std::exchange(waiting_, false)) {
      Keep();
      Resume();
    }
  }
  void Keep() {
    content::WebContents* contents = navigation_handle()->GetWebContents();
    PageSender::CreateForWebContents(contents);
    PageSender::FromWebContents(contents)->Keep(navigation_handle()->GetNavigationId(),
                                                std::move(*page_));
  }

  const bool page_of_tab_;
  std::optional<Page> page_;
  int asked_ = 0;
  bool waiting_ = false;
  base::WeakPtr<content::WebContents> held_;
  base::WeakPtrFactory<PageThrottle> weak_factory_{this};
};

}

bool NativeAdBlock() {
  static const bool native = base::CommandLine::ForCurrentProcess()->GetSwitchValueASCII(
                                 kEngineSwitch) == kNative;
  return native;
}

void HoldPopup(content::WebContents* popup,
               content::WebContents* opener,
               const GURL& url,
               bool in_front,
               bool agent) {
  content::BrowserContext* profile = popup->GetBrowserContext();
  const GURL& from = opener->GetPrimaryMainFrame()->GetLastCommittedURL();
  const PopupOpen open = {
      .page_made = true,
      .in_front = in_front,
      .agent = agent,
      .judged = url.SchemeIsHTTPOrHTTPS() && from.SchemeIsHTTPOrHTTPS(),
      .filtering = NativeAdBlock() && g_on.load(std::memory_order_relaxed) &&
                   !AdBlockingOffAt(profile, from) && !AdBlockingOffAt(profile, url),
  };
  if (HoldsPopup(open)) {
    PopupHeldFor(popup).Hold(opener);
  }
}

bool HoldPopupReport(content::WebContents* contents, base::OnceClosure report) {
  PopupHeld* held = PopupHeld::FromWebContents(contents);
  if (!held) {
    return false;
  }
  const base::TimeTicks kept = base::TimeTicks::Now();
  return held->hold.Report(base::BindOnce(
      [](base::OnceClosure report, base::TimeTicks kept, bc_id tab) {
        base::SequencedTaskRunner::GetCurrentDefault()->PostTask(
            FROM_HERE, base::BindOnce(
                           [](base::OnceClosure report, base::TimeTicks kept, bc_id tab) {
                             fprintf(stderr, "browser: pop-up %llu held %.2f ms\n",
                                     static_cast<unsigned long long>(tab),
                                     (base::TimeTicks::Now() - kept).InMillisecondsF());
                             std::move(report).Run();
                           },
                           std::move(report), kept, tab));
      },
      std::move(report), kept, Tab::IdOf(contents)));
}

void SetNativeAdBlockOn(bool on) {
  g_on.store(on, std::memory_order_relaxed);
}

void ProxyForNativeAdBlock(network::URLLoaderFactoryBuilder& factory_builder,
                           content::RenderFrameHost* frame,
                           int64_t page) {
  content::WebContents* contents =
      frame ? content::WebContents::FromRenderFrameHost(frame) : nullptr;
  const int tab = contents ? CountedTabOf(contents) : 0;
  auto [receiver, target] = factory_builder.Append();
  Sequence()->PostTask(
      FROM_HERE, base::BindOnce(&Proxy::Start, std::move(receiver), std::move(target), tab, page));
}

void WatchNativeAdBlocked(content::WebContents* contents,
                          base::RepeatingCallback<void(int)> blocked) {
  Watcher() = std::move(blocked);
  Sequence()->PostTask(
      FROM_HERE, base::BindOnce(&Watch, CountedTabOf(contents),
                                contents->GetPrimaryMainFrame()->GetPageUkmSourceId(), ++g_watch));
}

void StopWatchingNativeAdBlocked() {
  Watcher().Reset();
  Sequence()->PostTask(FROM_HERE, base::BindOnce(&Watch, 0, ukm::kInvalidSourceId, ++g_watch));
}

void AddNativeAdBlockPage(content::NavigationThrottleRegistry& registry) {
  registry.AddThrottle(std::make_unique<PageThrottle>(registry));
}

}
