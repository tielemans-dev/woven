#include "browser_core/agent_permissions.h"

#include <cstdint>
#include <string>
#include <utility>

#include "base/functional/bind.h"
#include "base/location.h"
#include "base/logging.h"
#include "base/task/single_thread_task_runner.h"
#include "base/time/time.h"
#include "browser_core/agent_space_page.h"
#include "browser_core/cast_dialog.h"
#include "browser_core/handed.h"
#include "browser_core/host.h"
#include "browser_core/space.h"
#include "browser_core/tab.h"
#include "chrome/browser/download/download_confirmation_result.h"
#include "chrome/browser/printing/print_preview_dialog_controller.h"
#include "chrome/browser/ui/webui/print_preview/print_preview_ui.h"
#include "components/permissions/permission_request.h"
#include "components/permissions/request_type.h"
#include "components/web_modal/web_contents_modal_dialog_manager.h"
#include "content/public/browser/document_user_data.h"
#include "content/public/browser/download_item_utils.h"
#include "content/public/browser/media_stream_request.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/web_contents.h"
#include "content/public/browser/web_ui.h"
#include "content/public/browser/web_ui_controller.h"
#include "third_party/blink/public/common/mediastream/media_stream_request.h"
#include "third_party/blink/public/mojom/mediastream/media_stream.mojom-shared.h"
#include "ui/shell_dialogs/selected_file_info.h"
#include "url/origin.h"

namespace browser_core {

namespace {

using agent_permission_rule::Kind;

Kind KindOf(ContentSettingsType type) {
  switch (type) {
    case ContentSettingsType::MEDIASTREAM_CAMERA:
      return Kind::kCamera;
    case ContentSettingsType::CAMERA_PAN_TILT_ZOOM:
      return Kind::kCameraPanTiltZoom;
    case ContentSettingsType::MEDIASTREAM_MIC:
      return Kind::kMicrophone;
    case ContentSettingsType::GEOLOCATION:
    case ContentSettingsType::GEOLOCATION_WITH_OPTIONS:
      return Kind::kLocation;
    case ContentSettingsType::CLIPBOARD_READ_WRITE:
      return Kind::kClipboardRead;
    case ContentSettingsType::CLIPBOARD_SANITIZED_WRITE:
      return Kind::kClipboardWrite;
    case ContentSettingsType::DISPLAY_CAPTURE:
    case ContentSettingsType::DISPLAY_MEDIA_SYSTEM_AUDIO:
      return Kind::kScreenCapture;
    case ContentSettingsType::NOTIFICATIONS:
      return Kind::kNotifications;
    case ContentSettingsType::MIDI:
    case ContentSettingsType::MIDI_SYSEX:
      return Kind::kMidi;
    case ContentSettingsType::LOCAL_FONTS:
      return Kind::kLocalFonts;
    case ContentSettingsType::WINDOW_MANAGEMENT:
      return Kind::kWindowManagement;
    case ContentSettingsType::IDLE_DETECTION:
      return Kind::kIdleDetection;
    case ContentSettingsType::SENSORS:
      return Kind::kSensors;
    case ContentSettingsType::LOCAL_NETWORK_ACCESS:
    case ContentSettingsType::LOCAL_NETWORK:
    case ContentSettingsType::LOOPBACK_NETWORK:
      return Kind::kLocalNetwork;
    case ContentSettingsType::CAPTURED_SURFACE_CONTROL:
      return Kind::kCapturedSurfaceControl;
    case ContentSettingsType::SPEAKER_SELECTION:
      return Kind::kSpeakerSelection;
    case ContentSettingsType::KEYBOARD_LOCK:
      return Kind::kKeyboardLock;
    case ContentSettingsType::POINTER_LOCK:
      return Kind::kPointerLock;
    case ContentSettingsType::AUTOMATIC_FULLSCREEN:
      return Kind::kAutomaticFullscreen;
    case ContentSettingsType::VR:
      return Kind::kVr;
    case ContentSettingsType::AR:
      return Kind::kAr;
    case ContentSettingsType::HAND_TRACKING:
      return Kind::kHandTracking;
    case ContentSettingsType::WEB_APP_INSTALLATION:
      return Kind::kWebAppInstallation;
    case ContentSettingsType::NFC:
      return Kind::kNfc;
    case ContentSettingsType::SMART_CARD_GUARD:
    case ContentSettingsType::SMART_CARD_DATA:
      return Kind::kSmartCard;
    case ContentSettingsType::WEB_PRINTING:
      return Kind::kWebPrinting;
    case ContentSettingsType::WAKE_LOCK_SCREEN:
    case ContentSettingsType::WAKE_LOCK_SYSTEM:
    case ContentSettingsType::PROTECTED_MEDIA_IDENTIFIER:
    case ContentSettingsType::STORAGE_ACCESS:
    case ContentSettingsType::PERSISTENT_STORAGE:
    case ContentSettingsType::BACKGROUND_SYNC:
    case ContentSettingsType::PERIODIC_BACKGROUND_SYNC:
    case ContentSettingsType::BACKGROUND_FETCH:
    case ContentSettingsType::PAYMENT_HANDLER:
      return Kind::kLeftAsToday;
    default:
      return Kind::kOther;
  }
}

class Entries : public content::DocumentUserData<Entries> {
 public:
  ~Entries() override = default;

  agent_permission_rule::EntriesMade made;

 private:
  explicit Entries(content::RenderFrameHost* frame) : DocumentUserData(frame) {}

  friend DocumentUserData;
  DOCUMENT_USER_DATA_KEY_DECL();
};

DOCUMENT_USER_DATA_KEY_IMPL(Entries);

static_assert(static_cast<int>(Kind::kCamera) == BC_AGENT_PERMISSION_CAMERA);
static_assert(static_cast<int>(Kind::kOther) == BC_AGENT_PERMISSION_OTHER);
static_assert(static_cast<int>(Kind::kLeftAsToday) == BC_AGENT_PERMISSION_LEFT_AS_TODAY);

uint32_t Fact(bool known, uint32_t fact) {
  return known ? fact : 0;
}

uint32_t TabFacts(content::WebContents* contents) {
  const agent_space_rule::Tab tab = RuleTabOf(contents);
  return Fact(tab.agents, BC_AGENT_PERMISSION_FACT_AGENTS) |
         Fact(tab.held, BC_AGENT_PERMISSION_FACT_HELD);
}

uint32_t TabFacts(content::RenderFrameHost* frame) {
  return TabFacts(content::WebContents::FromRenderFrameHost(frame));
}

uint32_t HandedFacts(content::RenderFrameHost* frame) {
  content::WebContents* contents =
      frame ? content::WebContents::FromRenderFrameHost(frame) : nullptr;
  content::WebContents* outermost = contents ? contents->GetOutermostWebContents() : nullptr;
  const Tab* tab = outermost ? Tab::FromWebContents(outermost) : nullptr;
  const handed::Mark* mark = tab ? handed::Of(tab->id()) : nullptr;
  if (!mark) {
    return 0;
  }
  const url::Origin& given = mark->given_on;
  content::RenderFrameHost* page = outermost->GetPrimaryMainFrame();
  return BC_AGENT_PERMISSION_FACT_HANDED |
         Fact(!given.opaque() && frame->GetLastCommittedOrigin() == given &&
                  page->GetLastCommittedOrigin() == given,
              BC_AGENT_PERMISSION_FACT_ON_GIVEN_ORIGIN) |
         Fact(mark->users_press, BC_AGENT_PERMISSION_FACT_USERS_PRESS) |
         Fact(mark->camera, BC_AGENT_PERMISSION_FACT_CAMERA) |
         Fact(mark->microphone, BC_AGENT_PERMISSION_FACT_MICROPHONE) |
         Fact(mark->call_in.AsRenderFrameHostIfValid() == page,
              BC_AGENT_PERMISSION_FACT_CALL_DOCUMENT);
}

int Answer(bc_agent_permission_question question, Kind kind, uint32_t facts, int strict) {
  if (!Host().agent_permission) {
    return facts & BC_AGENT_PERMISSION_FACT_AGENTS ? strict : 0;
  }
  return Host().agent_permission(Host().context, question, static_cast<int>(kind), facts);
}

bool Refused(bc_agent_permission_question question, Kind kind, uint32_t facts) {
  return Answer(question, kind, facts, 1) != 0;
}

bool Refused(Kind kind, uint32_t facts) {
  return Refused(BC_AGENT_PERMISSION_REFUSES, kind, facts);
}

void Enter(std::string agent, bc_id tab, std::string action, const char* reason) {
  if (!Host().agent_activity) {
    return;
  }
  const bc_agent_activity entry = {
      .agent = agent.c_str(),
      .tab = tab,
      .action = action.c_str(),
      .refused = reason,
  };
  Host().agent_activity(Host().context, &entry);
}

}

bool NoPermission(content::RenderFrameHost* frame, ContentSettingsType type) {
  return Refused(BC_AGENT_PERMISSION_REFUSES_STATUS, KindOf(type),
                 TabFacts(frame) | HandedFacts(frame));
}

void PermissionRefused(content::RenderFrameHost* frame, ContentSettingsType type) {
  if (frame && NoPermission(frame, type)) {
    NoteRefused(KindOf(type), frame);
  }
}

bool TakesPermissionRequest(content::RenderFrameHost* frame,
                            permissions::PermissionRequest* request) {
  const bool offer = request->request_type() == permissions::RequestType::kRegisterProtocolHandler;
  switch (Answer(BC_AGENT_PERMISSION_TAKES_REQUEST, Kind::kOther,
                 TabFacts(frame) | Fact(offer, BC_AGENT_PERMISSION_FACT_LINK_HANDLER_OFFER),
                 BC_AGENT_PERMISSION_TAKEN_CANCELLED)) {
    case BC_AGENT_PERMISSION_TAKEN_NO:
      return false;
    case BC_AGENT_PERMISSION_TAKEN_DROPPED:
      NoteRefused(Kind::kOther, frame);
      return true;
    default: {
      const Kind kind = KindOf(request->GetContentSettingsType());
      NoteRefused(kind == Kind::kLeftAsToday ? Kind::kOther : kind, frame,
                  true);
      request->Cancelled();
      return true;
    }
  }
  return false;
}

bool NoMediaAccess(content::WebContents* contents, const content::MediaStreamRequest& request) {
  const uint32_t facts =
      TabFacts(contents) | HandedFacts(content::RenderFrameHost::FromID(
                               request.render_process_id, request.render_frame_id));
  bool refused = false;
  const auto ask = [&](bool wanted, Kind kind) {
    if (wanted && Refused(BC_AGENT_PERMISSION_REFUSES_ASK, kind, facts)) {
      refused = true;
      NoteRefused(kind, contents);
    }
  };
  ask(blink::IsScreenCaptureMediaType(request.video_type) ||
          blink::IsScreenCaptureMediaType(request.audio_type),
      Kind::kScreenCapture);
  ask(request.video_type == blink::mojom::MediaStreamType::DEVICE_VIDEO_CAPTURE, Kind::kCamera);
  ask(request.audio_type == blink::mojom::MediaStreamType::DEVICE_AUDIO_CAPTURE, Kind::kMicrophone);
  return refused;
}

bool NoClipboardWrite(content::RenderFrameHost* frame) {
  if (!Refused(Kind::kClipboardWrite, TabFacts(frame))) {
    return false;
  }
  NoteRefused(Kind::kClipboardWrite, frame);
  return true;
}

bool NoFileHandle(content::GlobalRenderFrameHostId id, bool site_storage) {
  content::RenderFrameHost* frame = content::RenderFrameHost::FromID(id);
  if (!frame ||
      !Refused(BC_AGENT_PERMISSION_REFUSES_FILE_HANDLE, Kind::kFileHandle,
               TabFacts(frame) | Fact(site_storage, BC_AGENT_PERMISSION_FACT_SITE_STORAGE))) {
    return false;
  }
  NoteRefused(Kind::kFileHandle, frame);
  return true;
}

bool NoColorPicker(content::RenderFrameHost* frame) {
  if (!frame || !Refused(Kind::kColorPicker, TabFacts(frame))) {
    return false;
  }
  NoteRefused(Kind::kColorPicker, frame);
  return true;
}

bool NoPrint(content::RenderFrameHost* frame, bool by_users_command) {
  if (!frame || !Refused(Kind::kPrint, TabFacts(frame))) {
    return false;
  }
  if (!by_users_command) {
    NoteRefused(Kind::kPrint, frame);
  }
  return true;
}

void ClosePrintPreview(content::WebContents* contents) {
  if (!contents || !Refused(Kind::kPrint, TabFacts(contents))) {
    return;
  }
  auto* previews = printing::PrintPreviewDialogController::GetInstance();
  content::WebContents* preview =
      previews ? previews->GetPrintPreviewForContents(contents) : nullptr;
  content::WebUI* ui = preview ? preview->GetWebUI() : nullptr;
  if (!ui || !ui->GetController()) {
    return;
  }
  if (auto* print_preview = ui->GetController()->GetAs<printing::PrintPreviewUI>()) {
    print_preview->OnClosePrintPreviewDialog();
  }
}

bool NoClientCertificate(content::WebContents* contents, bool any_to_offer) {
  if (!contents ||
      !Refused(BC_AGENT_PERMISSION_REFUSES_CLIENT_CERTIFICATE, Kind::kClientCertificate,
               TabFacts(contents) | Fact(any_to_offer, BC_AGENT_PERMISSION_FACT_ANY_TO_OFFER))) {
    return false;
  }
  NoteRefused(Kind::kClientCertificate, contents->GetOutermostWebContents());
  return true;
}

bool RefusesPagePopup(content::WebContents* contents, bool system_menu, bool users_press) {
  return Refused(BC_AGENT_PERMISSION_REFUSES_PAGE_POPUP, Kind::kOther,
                 TabFacts(contents) | Fact(system_menu, BC_AGENT_PERMISSION_FACT_SYSTEM_MENU) |
                     Fact(users_press, BC_AGENT_PERMISSION_FACT_USERS_PRESS));
}

bool NoPagePopup(content::RenderFrameHost* frame, bool system_menu) {
  if (!frame) {
    return false;
  }
  // The user's own press in a thread's page opens its popups, which a click there doesn't take
  // over (#4811); an agent's press, or the page alone, opens none.
  content::WebContents* contents = content::WebContents::FromRenderFrameHost(frame);
  const Tab* tab = contents ? Tab::FromWebContents(contents->GetOutermostWebContents()) : nullptr;
  const bool users_press =
      tab && tab->presses().UsersLast(frame->GetPageUkmSourceId(), base::TimeTicks::Now());
  return RefusesPagePopup(contents, system_menu, users_press);
}

bool TakesDownloadQuestion(download::DownloadItem* download,
                           const base::FilePath& suggested_path,
                           DownloadConfirmationReason reason,
                           DownloadTargetDeterminerDelegate::ConfirmationCallback* callback) {
  const uint32_t facts =
      TabFacts(content::DownloadItemUtils::GetWebContents(download)) |
      Fact(reason == DownloadConfirmationReason::SAVE_AS, BC_AGENT_PERMISSION_FACT_USERS_SAVE_AS) |
      Fact(reason == DownloadConfirmationReason::PREFERENCE,
           BC_AGENT_PERMISSION_FACT_USERS_SETTING);
  switch (Answer(BC_AGENT_PERMISSION_DOWNLOAD_QUESTION, Kind::kOther, facts,
                 BC_AGENT_PERMISSION_DOWNLOAD_CANCELLED)) {
    case BC_AGENT_PERMISSION_DOWNLOAD_GOES_ON:
      std::move(*callback).Run(DownloadConfirmationResult::CONTINUE_WITHOUT_CONFIRMATION,
                               ui::SelectedFileInfo(suggested_path));
      return true;
    case BC_AGENT_PERMISSION_DOWNLOAD_CANCELLED:
      std::move(*callback).Run(DownloadConfirmationResult::CANCELED, ui::SelectedFileInfo());
      return true;
  }
  return false;
}

bool NoCast(content::WebContents* contents) {
  if (!contents || !Refused(Kind::kCast, TabFacts(contents))) {
    return false;
  }
  NoteRefused(Kind::kCast, contents);
  return true;
}

bool NoShare(content::RenderFrameHost* frame) {
  if (!frame || !Refused(Kind::kShare, TabFacts(frame))) {
    return false;
  }
  NoteRefused(Kind::kShare, frame);
  return true;
}

bool NoAppInstall(content::WebContents* contents) {
  if (!contents || !Refused(Kind::kAppInstall, TabFacts(contents))) {
    return false;
  }
  NoteRefused(Kind::kAppInstall, contents->GetOutermostWebContents());
  return true;
}

bool NoDigitalIdentity(content::WebContents* contents) {
  if (!contents || !Refused(Kind::kDigitalIdentity, TabFacts(contents))) {
    return false;
  }
  NoteRefused(Kind::kDigitalIdentity, contents->GetOutermostWebContents());
  return true;
}

bool NoFederatedSignIn(content::WebContents* contents) {
  if (!contents || !Refused(Kind::kFederatedSignIn, TabFacts(contents))) {
    return false;
  }
  NoteRefused(Kind::kFederatedSignIn, contents->GetOutermostWebContents());
  return true;
}

bool NoExtensionInstall(content::WebContents* contents) {
  if (!contents || !Refused(Kind::kExtensionInstall, TabFacts(contents))) {
    return false;
  }
  NoteRefused(Kind::kExtensionInstall, contents->GetOutermostWebContents());
  return true;
}

void CloseTabDialogs(content::WebContents* contents) {
  if (!contents || !Refused(Kind::kClientCertificate, TabFacts(contents))) {
    return;
  }
  CastDialog::CloseFor(contents);
  if (auto* dialogs = web_modal::WebContentsModalDialogManager::FromWebContents(contents)) {
    dialogs->CloseAllDialogs();
  }
}

void NoteRefused(agent_permission_rule::Kind kind,
                 content::RenderFrameHost* frame,
                 bool cancelled_question) {
  content::WebContents* contents = content::WebContents::FromRenderFrameHost(frame);
  const Tab* tab = contents ? Tab::FromWebContents(contents->GetOutermostWebContents()) : nullptr;
  const Space* space = tab ? AgentSpaceOf(tab->id()) : nullptr;
  if (!space) {
    return;
  }
  const char* reason =
      Answer(BC_AGENT_PERMISSION_USERS_HOLD_ENTRY, kind,
             TabFacts(contents) | HandedFacts(frame) |
                 Fact(cancelled_question, BC_AGENT_PERMISSION_FACT_CANCELLED_QUESTION),
             0)
          ? agent_permission_rule::kEntryReasonUsersHold
          : agent_permission_rule::kEntryReason;
  Entries* entries = Entries::GetOrCreateForCurrentDocument(frame->GetOutermostMainFrame());
  if (!entries->made.First(kind, reason)) {
    return;
  }
  LOG(ERROR) << "browser: permission " << tab->id() << " " << agent_permission_rule::CodeWord(kind)
             << " refused: an agent's tab";
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(&Enter, space->agent()->id, tab->id(),
                                std::string(agent_permission_rule::kEntryAction) +
                                    agent_permission_rule::CodeWord(kind),
                                reason));
}

void NoteRefused(agent_permission_rule::Kind kind, content::WebContents* contents) {
  if (contents) {
    NoteRefused(kind, contents->GetPrimaryMainFrame());
  }
}

}
