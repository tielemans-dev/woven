#ifndef BROWSER_CORE_PLATFORM_HISTORY_SWIPES_H_
#define BROWSER_CORE_PLATFORM_HISTORY_SWIPES_H_

namespace content {
class RenderWidgetHost;
}

namespace browser_core::platform {

void* SwipingDelegateFor(content::RenderWidgetHost* host);

}

#endif
