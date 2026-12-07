#ifndef BROWSER_CORE_SYSTEM_ENGINE_H_
#define BROWSER_CORE_SYSTEM_ENGINE_H_

#include <string>
#include <vector>

#include "base/files/file_path.h"
#include "base/functional/callback_forward.h"
#include "browser_core/platform/system_page.h"
#include "browser_core/public/browser_core.h"
#include "browser_core/system_engine_choices.h"
#include "url/gurl.h"

class PrefRegistrySimple;
class Profile;

namespace content {
class NavigationThrottleRegistry;
}

namespace browser_core::system_engine {

void RegisterProfilePrefs();

bool Available();

bool On();
void SetOn(bool on);

bool Allowed(bc_id tab);

bool Previewing(bc_id tab);

bool Remembered(Profile* profile, const GURL& url);
void Remember(Profile* profile, const GURL& url);
void Forget(Profile* profile, const GURL& url);

bool NoteClosed(Profile* profile, const GURL& url);
void CloseNote(Profile* profile, const GURL& url);

bool KeptInChromium(Profile* profile, const GURL& url);

std::vector<std::string> Sites(Profile* profile);
std::vector<std::string> KeptSites(Profile* profile);
void UseSite(Profile* profile, const std::string& site, bool on);

void ForgetChoices(Profile* profile, const GURL& url);

platform::SystemStore StoreOf(Profile* profile);
bool StoreUsed(Profile* profile);

void CopyToSystemEngine(Profile* profile,
                        const GURL& url,
                        base::OnceCallback<void(platform::StorageByOrigin)> done);
void ReturnToChromium(Profile* profile, const GURL& url);
// Copies `page`'s storage and its site's system cookies back into Chromium
// without handing any tab back; `done` runs once they are written.
void CopyPageBack(Profile* profile, platform::SystemPage& page, base::OnceClosure done);

void DeleteStore(const base::FilePath& path, base::OnceClosure then);
void RegisterLocalStatePrefs(PrefRegistrySimple* registry);
void MarkNewDataFolder();
void SweepStores();

void WriteStoresAtQuit();

void CreateThrottlesForNavigation(content::NavigationThrottleRegistry& registry);

}

#endif
