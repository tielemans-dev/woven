# woven

An open-source, Arc-style browser built on Chromium and Rust: fast to use, and built to be the browser AI agents work in.

<img alt="woven showing the Work Space sidebar on the left (favorites, pinned tabs, a Launch folder, Today tabs, and the Space switcher at the foot) beside the Tailwind CSS website on the right" src="docs/images/woven.webp">

## What makes woven different

### Your sidebar and Spaces

In woven 2.0, swipe left or right with two fingers over the sidebar to preview the next Space. Complete the swipe to switch, or slide back to stay put. Click the current Space to search, scroll through all Spaces, or create one. Use the arrow keys to choose a Space and Enter to switch. Spaces in a profile share logins, cookies, extensions, and Favorites. Each Space keeps its own pinned tabs, folders, and regular tabs.

Favorites stay at the top of the sidebar, with up to three in each row. When pins come first, scrolling through the tabs keeps the pins in view. Long lists of Favorites and pins scroll independently. Woven remembers the tab and pin positions when you switch Spaces.

Click a Favorite or pin to return to the exact address you saved. To keep the page you've navigated to, right-click the item and choose **Use Current Address**. You can undo that change. To switch between open pages while keeping your place, use `Ctrl+Tab`.

Press `⌘S` / `Ctrl+S` to expand or collapse the sidebar, even when typing on a page. Press `⌘T` / `Ctrl+T` for a full-page search and Ask field. It stays open when you click a blank area and only adds a tab when you open a new page. Press Escape to return. The Tasks section shows three recent tasks by default. Click the heading to expand it or use its menu to reach Projects.

In **Settings → General**, use **Page zoom** to choose a default from 25% to 500%. Zooming a site saves its own size. Press `⌘0` on Mac or `Ctrl+0` on Linux and Windows to return it to the default. **Match tab bar color to the page** adds a subtle tint to the sidebar and horizontal tabs. It starts off and skips private windows and protected sites.

Open **History** with `⌘Y` on Mac. Search visits in the current profile, choose **Today** for recent visits, or switch to **Archive** to reopen closed tabs. Removing a visit affects only that address on that day. Both lists support Undo. The sidebar’s clock shows recent closures.

On Mac, choose a name in **Profiles** to switch to a Space in that profile. **Add Profile…** opens a new Space and keeps your current tabs where they are. **Spaces → Change Profile** moves the current Space and reloads its tabs with the other profile’s logins.

Use **Edit → Find → Use Selection for Find** on a regular web page to find a phrase without putting it on the clipboard. The command skips private windows, protected sites and form fields. **Search the Web…** opens an empty search field. You choose what to send.

On Mac, right-click a regular web page and choose **Open in Reading Mode** for a text view. Use **A−** and **A+** to adjust the type, Page Up and Page Down to scroll, and the arrow keys to move between sections. Escape returns to the page. Woven skips form values and keeps the text in memory while you read. Long pages may be shortened.

Select a passage on a page in another language to translate just the selection or the whole page. Selection translation requires an installed language pair on macOS 26 or later. **Original** switches back to the selected words without changing the page. **Open Vault…** opens the local vault without copying the selection. Private windows, protected sites and web forms leave these actions out.

Use **Window → Name Window…** on Mac to give a window a name until it closes. Clear the name to follow the current tab again. **Help → Troubleshooting** has separate browser and update events for this session. Review a section before saving it as a local text report. The preview excludes raw logs, addresses, prompts and credentials.

Right-click a tab and choose **Split Right** or **Split Below** to place it beside the focused page. With the latest engine, you can combine rows and columns for up to four pages, resize each branch and undo detaching a pane. Older engines support three pages along one axis.

The sidebar shows media controls for tabs in the current profile, including other Spaces. Click a title to return to its tab, or open **More** to mute it, change the volume or dismiss the player. Sites that support them also provide track controls. Hovering over a playing video’s title previews it in the rail. Turn off **Hover video preview** in Settings to keep only the controls.

For supported video, **Picture in Picture when you switch tabs** opens a floating player and returns it when you come back. Change the automatic setting for one site in **Site Controls**. Manual Picture in Picture still works with automatic playback off. When a protected video needs another engine or a playback module, the sidebar explains the options.

To keep inactive tabs open, choose **Settings → General → Spaces & Profiles → Archive inactive tabs → Never**. Older engine builds can close a tab with an edited form or an unsent Ask draft. Restoring a tab from Archive may reopen only its address. If a sleeping tab reloads, review its current page before sharing it with a model.

Use **Settings → General → Link Routing** to choose where links from other apps open. Set a default destination and add a rule for a site such as `example.org`. New site rules include subdomains. A link mentioning the site only in its path or query does not match. Imported rules keep their original matching mode. The first matching rule with an available destination wins.

WebRTC calls use the public interface by default. **Settings → Privacy → Block direct UDP for WebRTC calls** applies the stricter policy that Woven already uses behind a proxy. Some calls may fail when this is on.

Use **Settings → Permissions → Blocked sites** to keep a site off limits to agents in that profile. You can paste a web address. Woven keeps the site name and leaves out its path and query.

Split view, Peek, Little Window, link rules, and Space themes are built in. Underneath is [ungoogled-chromium](https://github.com/ungoogled-software/ungoogled-chromium), so sites work as they should, extensions install from the Chrome Web Store, and a built-in ad blocker on uBlock Origin's lists blocks ads and trackers from the first page. Passwords, autofill, passkeys, and import from other browsers (plus exported passwords) come included.

Open the puzzle piece in the toolbar to run an extension, pin its action or change a keyboard shortcut. In narrow windows, use the same menu to reach actions that no longer fit. Each profile has its own extensions.

On first launch, you can skip import, model sign-in, password managers and developer tools. Switching source browsers or choosing **Skip** clears the import preview, even while Woven is reading the source. Only the import you keep is applied when you choose **Open Woven**. Installing the command leaves browser access off unless you turn on **Local MCP Server**. Review or revoke access in **Settings → Developers**.

Choose **Import** for a one-time copy from another browser. Review the categories, destination profiles and Spaces before you start. If one profile’s history or addresses can’t be read, Woven reports the problem and can bring in the other selections. **Choose folders** lists each profile’s folders separately, including same-named folders. **Try Again** checks the source again for missing items and remembers the folders you left out. Imports need a regular window.

On Mac and Linux, choose **Open Site for Temporary Sign-In** on a regular web tab to use a second account. A fresh Private window opens the site’s home address without the original path or query. Close other Private windows for this profile first. Choose **End temporary session** to clear its site data. Downloads stay on your computer. Temporary sessions also close after about an hour of inactivity. On Linux, typing, switching tabs and using window controls reset the timer. If you’re only reading or clicking inside a page, use **Keep open** when the warning appears.

### Speed is the product

Hot-path UI is compiled Rust using [GPUI](https://www.gpui.rs/), drawn directly beneath Chromium's native page views. There is no JavaScript UI runtime, no off-screen page rendering, and no background polling waking an idle browser. Every hot path is tracked against Chrome in the [performance gate](docs/roadmap.md#performance-gate).

### Ask with your own models

Choose **New Tab** or press `⌘T` on macOS or `Ctrl+T` on Linux. Use `Tab` to switch between Search and Ask. On Mac, `⇧⌘E` opens the same field in Ask mode and `⌘E` asks about the current page. On Linux, use `Ctrl+Shift+E` and `Ctrl+E`.

In **Settings → Models → Task defaults**, you can set access and reasoning effort before enabling tasks. Private Ask is off by default. To use it, enable tasks, choose a personal chat model in Models and turn on **Allow Private Ask**. Each private conversation asks for consent. Sending shares what you type and previous turns in that conversation with your provider. The provider may retain the request or charge for it. Closing the conversation or turning the permission off clears the conversation locally.

Use **+** in Ask for attachments and tools. When the prompt matches a skill’s keywords, choose **Attach** to add it. You can review or remove it before sending. Connect a provider you already use, a local model, or a self-hosted endpoint in **Settings → Models**. You can also connect an MCP client to the browser's local server. No Woven account or paid tier is required. Your provider may charge for its services.

On macOS, choose the microphone in Ask’s tools and **Start listening** for up to 55 seconds of on-device dictation. This requires an installed speech language and microphone access. Choose **Stop** and review the transcript before **Insert**. You can edit the draft, retry, or cancel. Sending stays disabled during recording and review.

On Linux, English dictation uses the same controls. It requires the local PipeWire service, `/usr/bin/pw-record`, `/usr/bin/whisper-cli` from whisper.cpp and `ggml-base.en.bin` in `/usr/share/whisper.cpp/models` or `/usr/share/whisper.cpp`. Woven downloads nothing. Audio goes directly from memory to the local recognizer. Cancel or leave the active window to stop recording or transcription. Dictation is unavailable in private Ask.

Use **Add connection** in Models to choose an API or a local server. Provider API billing is separate from chat subscriptions. Keep a key in the **API key** field only. Woven saves the server address, model IDs and connection name. Keys default to **Session only**. To replace a key, disconnect that connection and add it again.

New Tab shows recent tasks for your current profile, keeping pinned tasks first and following the order you chose in Settings. Choose **Tasks → Archived tasks** to search, restore or permanently delete an archived conversation.

A task can start up to four parallel helpers per message. Expand the strand count in the conversation to see which helper took each step. Helpers inherit the task’s permissions and can’t start more helpers. **Stop** ends them all. If you quit during a saved task, you can reopen its history. Work stays stopped until you reply. A local or API model receives the conversation text when you continue, without replaying unfinished tool calls.

One Field and Ask show the reasoning levels each model supports. **Default** lets the model decide. A compatible local server can list `reasoning_effort` in `supported_parameters` and name the available levels in `supported_reasoning_efforts` on each model returned by `/models`. Woven only offers the levels listed there.

For **ChatGPT via Codex**, open the model menu in Ask and choose **Response speed** when the connected model offers it. Check the provider’s usage terms before choosing a speed for this task. Woven skips options with no usable cost information and checks the account, model and terms again before each turn. The override stays with this task and its follow-ups during the connection. Choose **Use default** to reset it. Switching models clears it. Helpers and routines keep their defaults.

If a local model stops responding, Woven leaves the request with that server. Check the server before retrying. When a provider reports a limit, Ask shows its retry time if available. If a model is retired, choose another in the model picker. Changing the default leaves a draft with the model you started with.

**Disconnect** stops tasks using that connection, ends their folder access and cancels outstanding approvals. Saved conversations stay available. To continue with a different provider, choose a model, review what it could receive and send your next message. Switching alone sends nothing. Daily request and spending stops for a Codex model carry over when you sign in again.

Home keeps an unsent Ask draft in memory for the current Space and profile until you send it, discard it, or close the window. To review an email, event, or post locally, select **Review draft** on a formatted reply or **+ → More tools → Review a draft** in Ask. You can edit the text and copy the body or the complete draft. Attachments are listed by name only.

In Ask, type **@** to attach a tab or **/** or **$** to insert a skill. These shortcuts work from the New Tab field and inside a task. When titles match, use the site, tab number, Space or folder to tell them apart. Only the picker uses these location labels. Choose **+ → More tools → Tab group** to review several pages. Removing a tab from the draft leaves it open. Woven skips protected addresses such as sign-in and payment pages. Before sending, it checks that each page is still the one you selected and stops if it detects credentials, payment card numbers or sign-in codes in the page text. Check the content yourself before sharing.

Start a line in Ask with **/** to see task commands. Use **/new** for a fresh task or **/clear** to clear the draft. Both ask before discarding unsent work. Saved tasks stay in History. In an eligible conversation, try **/compact keep the decisions and dates** to shorten what the model sees on the next turn. Review the model and focus before sending. The latest exchange stays in context, and you can still read the original messages. **/feedback** opens a report with editable diagnostic details. Review it before continuing to GitHub. Posting is a separate step.

To make or edit a picture, choose **Create image or text** in Ask. Check the image model, prompt and optional source before sending. Woven removes image metadata and clears the color values of fully transparent pixels. Check the visible picture for personal details. Attaching the result to your draft takes a separate send action to share it. You can save the PNG and opt in to listing it in **Saved outputs**. If you move a listed file, use **Locate** to reconnect the matching copy.

To turn a set of instructions into a skill, choose **Skill** in the draft editor. Give it a name, describe when to use it and review each step in **Preview**. Choose **Save disabled skill** to keep a copy in this profile. It has no triggers or extra permissions. You can edit and enable it in **Settings → Capabilities → Skills**. If you have enabled skill sync on both computers, the other computer can review the text.

While a task runs, choose **••• → Side chat** to ask a separate question. Choose a directly connected model. This text-only chat has no access to the first task’s pages, files or tools. **Attach original question** shows a redacted copy for you to check before you send it. Each chat has its own Stop button and its own entry in Tasks.

In a task’s browser preview, **Copy full address** copies the current web address. **Edit URL or search** opens a field with the address selected. Press Escape to cancel or choose **Take over and go**. The tab stays under your control until you give it back. Woven cancels the edit if the page changes.

When a task asks a question, choose **Answer** to review the choices, write a reply or skip it. Your regular chat draft stays separate. Woven checks the question, suggestions and replies for signs of private input. A blocked reply leaves the question open and shares no tabs. Enter passwords, verification codes and payment details only on the website. When a task gives you the tab, it waits for you to hand it back, even after a redirect.

In Ask, choose **+ → Attach files or images** or **Add files from a folder** to attach read-only copies. Preview each file before sending. A folder pick skips subfolders and protected files. Open one of its previews to remove all copies from that pick. The originals stay in place. Use **Task access** separately to review requests for ongoing folder access.

Choose **+ → Window image** in Ask or Mini to review a single screenshot. Select a saved PNG or JPEG, or use the system window picker on macOS 14 or later. Locking the screen cancels an open system window picker. Check the preview for private details, then choose **Attach image**. Woven strips file metadata and attaches a copy to this draft. Remove it with × before sending. Sharing an image gives the task no control or ongoing access to that app.

Open **Settings → Mini popup → Open Mini** for a separate Ask window. Use **⌘N** on macOS or **Ctrl+N** on Linux and Windows for a fresh draft. The arrows switch between drafts, and **Escape** hides the window. Reopen Mini in the same profile to continue your draft. The optional system-wide shortcut is available on macOS.

Choose **+ → Open a document** in Ask to review a local file up to 16 MB. Edit text runs in DOCX and PPTX, change text or numbers in visible XLSX cells, or add page notes to a PDF on Mac. Choose **Apply** and **Save a copy**. The original stays untouched. Open the copy in your spreadsheet app to recalculate formulas. The text view skips unsupported sections and does not render page layouts. Protected files, macros and very large documents are unsupported. To share an excerpt, attach that section to your draft and review it before sending.

To filter a list in Settings, type next to the magnifying glass above the list. Press **Esc** or click **×** to show everything again.

In **Settings → Projects**, open a project to search its tasks and routines, edit `AGENTS.md` and review the changes before saving. Attach an existing routine to use those instructions. Editing instructions or archiving a project pauses its automatic runs. Archiving also revokes event triggers and stops their active runs. After restoring a project, review each schedule or set up a new trigger to start again. Detach routines before deleting a project. Original files and task conversations stay intact.

**Copy file** saves up to 64 KB of plain text or Markdown in this profile. **Link folder** points to an approved folder on this device. Choose **Check** to verify it or **Locate** to replace a missing link. Instructions and links grant no file access. In a project task, choose **+ → From this project** to preview a copy or a redacted excerpt from another task in the same project. Review the text before sending. Later messages stay separate.

In **Settings → Memories**, write Markdown or link a file, notes folder or Obsidian vault. Local files start read-only. For a Git folder you can opt in to review edits, commits and pushes. Woven indexes notes in memory for the current profile and checks files for changes before sharing. Add a short briefing (`MEMORY.md`) and preferences (`USER.md`) to choose together in Ask. Click an attachment to review it or remove it before sending. Turning off memories stops local indexing without deleting your notes. **Combine notes** lets you review selected text, then ask a model on this device for a draft now or once later. It never falls back to a remote model. The draft stays separate from your original notes until you review and save it.

In **Memories → Linked notes**, choose **Letta Code** and enter one agent ID to read its local Markdown. Letta is always read-only. For **GBrain** or **Supermemory Local**, enter the loopback address, source ID or namespace, and a session credential. **Check now** reads up to 32 GBrain pages or 100 completed Supermemory documents. Snapshots expire after 24 hours. Supermemory stays read-only. Choose **Ask first** on GBrain to review individual replacements. Disconnecting clears that source’s local index and credential. Linked sources stay out of sync, library transfers and external client searches.

In **Settings → Capabilities**, create a personal skill or choose **Import** and select a Markdown file or a folder with `SKILL.md`. A package starts with a `---` line, a `name` field and optional single-line `description`, `keywords`, `sites`, `disabled` and `resources` fields. Put the instructions after a second `---` line. Use a comma-separated list of up to 16 relative Markdown or text files for `resources`. Woven combines them into one editable document of up to 64 KB. Review it before saving. Import never runs scripts. **Save file** exports the combined Markdown.

In **Settings → Context Awareness**, unlock a local timeline for one profile. It starts with the domain of each eligible foreground page. You can turn on readable page text, pause collection, exclude sites and delete visits. Focusing a web field clears recent text for that tab. Review visits before summarizing them with your chosen Light model. Save a summary as a separate memory only if you want to keep it after the visits expire.

**Submitted web searches** can save a short query from New Tab or the address field when the matching results load. On systems with local text recognition, enable **On-device text recognition in Lasso** and choose **Review text for timeline…** on a selected page area. Only the text you approve is saved. These two permissions start off and end when the timeline locks. External clients can't read these entries. The timeline never records keystrokes, web form values, screenshots or activity in other apps.

Use **Settings → Memories → Transfer…** to move an encrypted library file between computers. Choose memories, personal skills, project instructions and private briefing notes separately. Each category starts off. Review each project and briefing note individually. Imported skills start disabled. A new project gets a fresh identity, and tasks, routines, linked sources and permissions stay on the original device. Keep the passphrase separate from the file.

Use **+ → More tools → Research with sources** to compare open pages. Choose two to eight tabs and a request limit. Review the quoted text and return to the source before attaching the report. **Settings → Usage** shows requests by model, lets you add prices to estimate cost, and can stop new requests at a daily limit.

Turn on **List in Outputs** when you save a summary, image, report or reviewed conversation. **+ → More tools → Saved outputs** lets you find, pin and preview those files, attach a copy, or reconnect a moved file. Woven keeps a local link and a file fingerprint. Research links include source site names. Removing a link leaves the file on disk.

To share a saved conversation, open **••• → Export text…**, edit the filtered text and save a local copy or choose **Create link…** with [a host you control](docs/task-links.md). Anyone with the link can read that snapshot. Later messages stay out of it. Use **Ask → + → More tools → Shared task links** to revoke access. Copies already downloaded can’t be recalled.

Each scheduled routine starts a separate text-only task while Woven is open. In **Settings → Routines**, set the number of runs per 24 hours and the time allowed for each run. Runs start at least 15 minutes apart. Add a note for future runs or review and save a past result as routine memory. Changing the note, prompt or linked project pauses automatic runs for review.

Open **Run history** to compare the latest two results or reopen a task. For runs with local usage records, Woven shows the number of requests and estimates the cost using the rates you set in **Usage**. Clearing usage removes those estimates. When routine notifications are on, Woven alerts you about the first failure and waits for a successful run before alerting you about another failure.

Choose **Local event** to let a program on this computer start one routine. Review the profile, model, instructions and limits first. Open **Developers → Local clients → Show setup** for the command. Replace `guide` with `fire <key>` and give each event a unique key. A repeated key returns the original run ID. The sender receives no answer text and can’t supply a prompt or open an inbox. Other programs running as your operating system user can use the same local connection file.

An event connection lasts up to 30 days across restarts. Locking a Mac revokes it. Woven must be open to accept events. It won’t queue missed events or move work to another computer. **Suspend** blocks future runs until you resume. **Revoke** also stops the current run. Check **Run history** if a run times out or needs attention.

Agents work in isolated tabs of their own while you keep browsing, never stealing your focus or cursor. You choose what each thread can do (*Look only*, *Work on pages*, or *Full access*), block sites you want off limits, step in at logins, 2FA, or CAPTCHAs, and inspect every action in the activity log. Agents never read your passwords, cookies, or autofill data, and stay off until you turn them on.

In **Settings → Permissions**, set a tool to **Ask** to review each use. A decision covers one request for up to 90 seconds. Editing or navigating the page cancels that review. **Never on this site** also blocks page reads. For recognized purchases, messages, publication, deletion, permission changes and uncertain form submissions, **Review on page** gives you the tab to finish the action yourself. Check the recipient, account and contents there. Sites can use unfamiliar controls that woven cannot identify. Use **Look only** when you only need a page read.

Browser sign-in starts off. Enable **Let agents sign in with saved passwords** in **Settings → Vault** for the current profile, or allow it for a single task. Turning off the profile setting clears existing task permissions for that profile. Set the `sign_in` tool to **Ask** to confirm each use. Private tasks and insecure pages cannot use it. If the browser cannot sign in, take over the tab. The separate personal vault stays under your control.

On engines that cannot tie a login to the approved document, agent sign-in is paused. You can still sign in yourself and remove existing permissions in **Settings → Vault**. Woven skips saved passwords, password manager lookups and one-time vault approvals on these engines.

Select one message or thread on a web page, right-click, and choose **Ask about message…**. When the engine can’t supply the selection on Linux or Windows, copy it first, choose **Ask about a copied message…**, and paste it into the review field. Include the sender and subject if available. If Woven can’t recognize the layout, you can still attach the exact text. Review the text and site name before attaching them in place of the whole page. Sending requires a separate confirmation.

On macOS and Linux, open **Settings → Lasso** to customize shortcuts for selected text and page areas. For a crop, turn on **Lasso selection** and choose **Select on current page**. An image shortcut opens a draft for review. On Linux, local text recognition needs the system Tesseract executable and English language data. Restart Woven after installing them. Image prompts work without Tesseract. Text shortcuts in the page menu require an engine that supplies the selection.

### Local developer tools

In **Settings → Capabilities → MCPs**, add an HTTPS server or a loopback test server. Choose a bearer token, X-API-Key or a custom credential header such as X-Service-Token. Only the header name is saved. Enter the value when you connect and review the destination before approving. Cancelling a review, leaving the connection or letting the 90-second review expire clears the credential. If access expires, enter a fresh token and review the request again. Woven does not retry the call automatically.

**Settings → Developers** shows which browser profile the command uses. Install, inspect, repair or remove the command there. Browser tools use the same site permissions and access levels over the command line and MCP. Agents can open HTTP and HTTPS pages and search by keyword. Woven refuses links to other apps, local files and browser settings before they can become searches. Add `--json` to a browser command to read its result in a script.

For read-only access, create a named local client for memory, skills or both. History needs its own grant and an unlocked Timeline. Review each request for an item’s text in Woven. Revoking a grant stops pending reads. The setup instructions include a client handle. Other programs running as your operating system user can also access that client’s local connection file.

Under **Browser CLI and MCP → Inspect setup**, choose **Save tasks** separately from the default profile. By default, browser command sessions appear in Tasks only when they need your attention. See their status or stop them in Developers. Temporary sessions and their agent tabs disappear after 15 idle minutes. Woven waits for active calls to finish. Saving keeps a task history that can include page titles, addresses and actions. Activity remains visible with either setting. Woven cleans up automatic CLI screenshots after seven days without use, on startup or the next capture. Save a permanent copy with `-o`. Flatpak saves to Downloads.

Choose **Add local client → Text-only tasks** for a separate, profile-bound command or MCP connection. Pick a chat model in Models first. The client can’t use browser tools, files or library items. Review prompts, follow-ups and each request for an answer. Use the command shown in setup with `task submit <key> -` to read a prompt from standard input. Reuse the same key and text to check a submission without starting it twice. Use `task wait <id> <seconds>` to wait up to 45 seconds. A timeout leaves the task running. The setup guide lists the remaining commands. Revoking the client stops its active task. Only tasks you chose to save remain in Woven.

### Pair a personal assistant

In **Settings → Channels**, turn on **Private pairing** for the current profile. Choose a chat model in Models first. The desktop connects out to a command you run on a device you control. No Woven account or public relay is required.

1. On the other device, run `woven host listen Laptop 192.168.1.20:0`. Replace the address with that device’s private IP. Port zero picks an available port. Use `127.0.0.1:0` for two programs on the same computer.
2. Choose **Pair a sender** in Woven. Exchange the request and response directly or over a trusted channel. Check the device, profile, model and role. Compare the verification codes on both devices before connecting. Unanswered requests expire in an hour.
3. Keep the listening terminal open. Run `woven host list`, `woven host status Laptop` or `woven host profiles Laptop` on that device. Use `woven --host Laptop task list` for tasks or `woven --host Laptop --mcp` for MCP. After `woven host use Laptop`, you can select the same pairing with `--host @`. A missing or offline device returns an error.

The connection uses TLS 1.3 and verifies both temporary public keys. Programs running as your user on the paired device can use the connection. Woven asks before sending each prompt to your provider and again before sharing the answer. The sender can only work with its own text tasks. Browser sessions, tools, files and library items stay out of reach.

Pairing starts with one owner. Allow additional senders to add a member or a status-only device. **Status alerts** can go to the latest sender or to all devices you allow in **Details**. Run `woven host alerts Laptop` to see status and time. Up to 48 missed alerts wait for manual reconnection.

**Pause** disconnects a sender while approved work finishes. **Reconnect** checks the same keys. **Revoke** stops that sender’s tasks and removes its temporary conversations. Turning off pairing revokes all paired senders for this profile. Access ends after eight hours, on quit, or when the Mac locks. Type `stop` in the listening terminal to end the connection there. Use `woven host forget Laptop` to remove its offline record and alerts.

#### Send a message from a paired device

Use the `channel_message` MCP tool or pass one JSON object on standard input to `woven --host Laptop message`. For example, an adapter on Laptop could send the following group message.

```json
{"sender":"Laptop","bot":"desk","thread":"planning","id":"update-1","kind":"group","author":"human","text":"@desk Review the dates","follow_up":"queue","attachments":[{"name":"Plan.md","text":"Draft due on Tuesday."}]}
```

Match the sender to the paired name. Use a fresh delivery ID for each message. Woven remembers up to 256 deliveries and 64 conversations until the pairing ends. Direct and group conversations are separate for each bot, sender and thread. Mark automated posts as `bot` so Woven ignores them. Direct messages use `"kind":"direct"`. Groups require a mention every time unless you allow replies without one after the first approved message. Attach up to two inline `.txt` or `.md` documents of 8 KiB each. The combined message must fit in 16 KiB.

A follow-up steers the active task by default. Choose `queue` to wait for the current turn. Use `/status`, `/usage`, `/stop`, `/new` or `/sessions` in the same conversation. Use `/sessions 1` to select the most recent session. Changing `/model` or `/effort` starts a fresh session on the next send. The owner chooses which models are available at pairing. Each send still needs approval. Use `woven --host Laptop task read <id>` to request the answer separately.

#### Run a routine on a private worker

On a computer you control, start a local model server with an OpenAI-compatible API. Use the private address of that computer, its local model port and the exact model ID in a command such as `woven host work Studio 192.168.1.20:0 http://127.0.0.1:11434/v1 my-model`. The worker accepts one owner. It only uses a loopback model endpoint without an API key, proxy, redirects or retries. Use a model server you trust to process text locally.

In **Settings → Channels**, enable private pairing and choose **Pair a worker**. Check the names and compare the verification codes. **Details** shows the operating system, processor architecture, available CPU count, model and its reported context size. Use **Check now** to refresh.

In **Routines**, open a saved routine and choose **Run on worker**. Review the destination, exact instructions, prompt, saved routine memory and linked project instructions. The other computer can keep a copy. Approving sends one text request. Woven keeps the result in task history and applies the routine’s run limits. Each additional run needs a fresh review. Automatic schedules stay on this computer.

Use **Stop** in Routines or **Stop run** in Channels. Pausing, revoking, losing the connection or typing `stop` in the worker terminal also stops the run. Reconnection never resends a prompt. Revoking removes the pairing here. Close the other terminal to discard the worker’s temporary keys there.

### Local vaults

**Settings → Capabilities → Integration** shows password manager extensions for the current browser profile. Check 1Password, Bitwarden and, depending on your system, iCloud Passwords or KeePassXC. Open the extension to check its account and unlock it. The separate **Agent sign-in** controls govern saved browser logins and the 1Password and Bitwarden command-line tools.

If you allow external sign-in, choose one command-line manager per profile in **Woven Vault**. When both are selected, Woven leaves those choices in place and skips both external lookups. If the browser has no saved login, complete sign-in yourself or turn one manager off.

**Settings → Woven Vault** stores logins, codes, notes, identifiers and API keys in an encrypted file for each profile. The offline password check flags short, simple and reused passwords. Website autofill is separate. Agents cannot read vault items.

Once unlocked, choose **Current site** to filter the selected vault to matching logins for the regular HTTPS tab. You can also type the exact HTTPS site, including any custom port. This only filters the list. Woven keeps the password hidden and sends nothing to the page.

Use **Lock** before stepping away. When Woven receives a session lock or sleep notification, it closes the vault and clears pending reviews. On Linux this depends on the desktop screen saver or the system login service sending the event. Unlocking the computer leaves the vault locked.

To pick one account for a task, save a **Login** with its account and use **Add website** to enter the exact HTTPS site, including any custom port. Allow saved sign-in for that task and set the `sign_in` tool to **Ask** in Permissions. When a request is pending, open **Woven Vault**, select the matching login, unlock again and confirm **Sign in once**. The browser fills and submits that one login. A failed attempt won’t try a different account. The request expires after 90 seconds. Private tasks, other sites, verification codes and payment confirmations stay with you.

Choose **Files** on a saved item to add up to four PDF, PNG, JPEG or text files of up to 512 KB each. The vault and its encrypted backups include the attachments. Saving an attachment outside the vault creates an unencrypted copy. Locking the vault leaves that copy on disk.

Choose **Back up** to create a portable encrypted file with its own passphrase. Anyone with both can read the items without this device. Choose **Restore** to review additions, duplicates and conflicts before importing. Restoring keeps the local versions of conflicting items. Changing the vault passphrase leaves older backup files and their passphrases unchanged.

Before retiring a computer, open **Woven Vault → Verify a backup** on the new computer while its vault is locked or off. Select the encrypted file and enter the backup passphrase. Woven checks the archive offline and shows the vault, item and attachment counts. Nothing is imported. To restore, create or unlock a local vault and choose **Restore**. Keep the original file until you’ve checked the restored items. Woven can’t recover a lost passphrase.

### Free, open source, and yours to keep

Crash reports and daily counts start off. In **Settings → Privacy → Storage by site**, check cookie counts and disk use on this device. When clearing data from a tab, choose **Site usage…** to inspect that site first. Review which data will be removed and whether you might be signed out. Cancel leaves it in place.

woven is licensed under the GPL-3.0-or-later, with no paid features, no license checks, no ads, and no data selling. Choose **Get started** to use woven locally. You can move data between computers without a woven account.

### Sync with your woven account

Open **Settings → Devices → Sign in to Woven** and finish signing in from the new window. When adding another device, approve it from a trusted device or enter your 24 recovery words. Browser sync is optional.

### Use your own sync server

In **Settings → Devices → Use my own server**, save the HTTPS address of a compatible server you control, then choose **Sign in to server**. Keep the server address and 24 recovery words safe. On your next device, connect to the same server and compare the six digits on both devices before approving. You can also use your recovery words. **Show devices** lists connections reported by the server. Revoking one stops future sync and leaves copies already stored on it.

## Install

Open **Settings → About Woven** to see your version and how this installation gets updates. On builds with a built-in updater, the available action changes as an update is checked, downloaded and prepared for restart. If your store or package manager supplies updates, use it to update Woven.

> [!NOTE]
> woven's first build isn't out yet. Until it is, the latest download is [ilo 0.3.0](https://github.com/tielemans-dev/woven/releases/tag/ilo-v0.3.0), woven's earlier release.

Releases are published on [GitHub Releases](https://github.com/tielemans-dev/woven/releases) for macOS, Windows, and Linux (beta). Once installed, woven updates itself on macOS and Windows, and on Linux through Flatpak or, for the native install, by checking for a newer release each time it starts and offering Restart to Update.

- **macOS** (macOS 15 Sequoia or later, Apple silicon): download the `.dmg` from GitHub Releases, open it, and drag the app into Applications. Protected video plays through macOS's own engine.
- **Windows** (64-bit Windows 10 1809 or later): download and run the `-setup.exe` installer from GitHub Releases. Builds aren't signed yet, so Windows may warn before running. Protected video is untested on real Windows hardware.
- **Linux** (x86-64, native Wayland and X11), two ways. Protected video uses Google's Widevine module, downloaded only if you opt in.
  - **Flatpak:** install it from GitHub Releases (`flatpak install --user <file>.flatpak` or open it in your software center). Flatpak updates it.
  - **Native, without Flatpak:** one line, no root, installs a build in your home folder (`~/.local/share/woven`, with `woven` in `~/.local/bin` and an entry in your app launcher) that runs Chromium's own sandbox. It checks for a newer release when it starts and verifies it before offering Restart to Update; running the line again updates it too.

    ```sh
    curl -fsSL https://github.com/tielemans-dev/woven/releases/latest/download/install.sh | sh
    ```

    It checks the download's SHA-256 and stops with the reason when the machine can't run woven: another architecture, an older glibc than the build needs, or no user namespaces for the sandbox (on Ubuntu 24.04 and later it prints the AppArmor step that allows them; woven never runs unsandboxed). `… | sh -s -- --uninstall` removes it and keeps your profile in `~/.config/woven`.

## Build from source

`app/setup.sh` downloads a prebuilt Chromium engine so you don't need to compile Chromium:

```bash
cd app
./setup.sh
./build.sh
```

- **macOS:** makes `app/build/Browser.app`.
- **Linux:** makes `app/build/Browser`; `tools/flatpak.sh` packs it as a Flatpak, and `tools/linux-tarball.sh` as the native tarball for `tools/linux-install.sh`.
- **Windows:** run `./setup.sh` and `./build.sh` in Git Bash to make `app/build/Browser` (`chrome.exe` loads `Browser.dll`).

For UI-only work without the engine, run `cargo run --profile fast --bin preview` and `cargo test --profile fast --lib` in `app/`. To build the Chromium engine itself, see [engine/README.md](engine/README.md).

## Contributing

woven is in beta on macOS, Windows, and Linux. Report bugs in [Issues](https://github.com/tielemans-dev/woven/issues/new/choose); in woven, **Help › Report a Problem…** opens a sheet that prefills your build details for you to edit before anything opens.

Read [CONTRIBUTING.md](CONTRIBUTING.md) before opening a pull request. Focused bug fixes, reliability, and performance work are likeliest to land; new features start with an agreed issue. Contributions use [DCO sign-off](CONTRIBUTING.md#sign-off) (`git commit -s`), not a CLA.

## Documentation

- [Roadmap](docs/roadmap.md): phases and the performance gate.
- [Building the engine](engine/README.md): Chromium pins and woven's patches.
- [Releasing](docs/releasing.md): release branches, nightlies, and packaging.
- [Managed policies](docs/policies.md): where an administrator sets woven's policies on each OS.

## License

GPL-3.0-or-later, except the website in `site/`, which is MIT ([site/LICENSE](site/LICENSE)). See [LICENSE](LICENSE), and [NOTICE](NOTICE) for third-party projects woven uses and carries; in the app, **Settings › About** opens both.

The name `woven` and its icon are the project's trademarks and aren't covered by the license. Forks are welcome under their own name: replace `app/branding/` and recompile the icon with `app/icon.sh`. On Windows, the engine carries the name too, so a fork builds its own Windows engine ([engine/README.md](engine/README.md)).
