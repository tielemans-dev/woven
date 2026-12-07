# UX parity checklist

Open parity items not yet built or verified. For shipped behavior, the code (`app/src/`, `app/design/tokens.toml`, `core/`) is the source of truth; [ux-spec.md](ux-spec.md) holds measured Arc/Dia baselines, cross-cutting constraints and unbuilt specs. Completed items leave this list once verified; git history and merged PRs are the record.

- Only the integrator's daily `docs/parity-ticks-<date>` PR ticks or removes a row once the running app matches its target, checked against a capture of our window (`AGENTS.md` › Verifying). A feature PR names the rows it completes on its `Parity:` line (#2204).
- **Phase.** MVP is Phase 3, 4 is Phase 4, and later is not yet on the roadmap.
- **Target.** "measure" means no Arc value was captured (#2177 was closed not planned on 2026-11-28; unmeasured items follow [ux-principles.md](ux-principles.md) and Dia baselines unless measured).
- **Source.** `D›` is Ardia's `docs/dia-spec.md`, `P§` its `docs/dia-feature-parity.md`, `O` its `docs/omnibox-ux.md`.
- **Attribution.** Items marked Dia, Arc (Ardia) and Ardia are adapted from Ardia (https://github.com/mantrakp04/ardia) at `v0.2.40-nightly.5`, commit `fce3a02ffb917d2902af4ce47b398ce8b03a440d`, Copyright 2026 Mantra Patel, Apache-2.0. See `docs/ux-spec.md` › Attribution for the full notice.

## MVP

| Done | Item | Phase | Target | Source |
|---|---|---|---|---|
| [ ] | Settings › Ad Blocking | MVP | Built (#2107): section with global switch, allowed sites, My filters, grouped filter lists (annoyances/regional off by default) and admin policy locks, behind `core/ad_block.h` (#2069). To tick: `./check.sh adblock` passing on Mac, Linux and Windows | Ours |
| [ ] | Blocked count | MVP | Built (#2107): Site Controls' ad-block tile shows live blocked count on the page without polling. To tick: `./check.sh adblock` passing on Mac and Linux | Ours |
| [ ] | First launch (ad blocking) | MVP | The default native engine (#2111) blocks from a new profile's first page with no hold; on the uBlock Origin way back, requests pass for ~3 s until its lists load. To tick: `./check.sh adblock-native` on Mac, Linux and Windows | principle 1 |
| [ ] | Cost (ad blocking) | MVP | Page-load and memory numbers with vs without ad blocking against the performance gate (`./check.sh adblock-cost`) | principle 1 |
| [ ] | File › Share… | MVP | Built on Mac and Windows (none on Linux); `./check.sh clear` chooses it. To tick: capture of the macOS share sheet from the menu | Arc 1.170.0 menus |
| [ ] | Arc's command list and ⌘T over the page | MVP | ⌘T/⌘L panel with up to 15 rows (5 shown), ~110 Arc commands by name and hidden keywords. Built: 81 commands + New/View Boards (#3073). Remaining: ~40 commands waiting on their features; whole list needs an Arc recording | Arc 1.170.0 ax, cap |
| [ ] | Install, re-enable, new-permission dialog | MVP | Built (`core/install_question.h`) for install, update permission increase and re-enable. To tick: `./check.sh extensions` and `./check.sh store` captures on Mac; Arc's dialog: measure | Dia P§15 |
| [ ] | Arc: themes (import) | MVP | Built: colours, count, intensity, noise, texture and light/dark appearances. Remaining: translucency once ours exists | Arc 1.167 P§20 |
| [ ] | Arc: Today tabs (import) | MVP | Built (#453): imports each Space's Today tabs under Open tabs switch. To tick: verify `./check.sh import`'s `import-personal.png` on Mac | #453 |
| [ ] | Arc's other default keys | MVP | Built: ⌘↩, ⇧⌘A, ⇧⌘V, ⌘}/⌘{, ⌃⇧1–⌃⇧4. Remaining: ⌃⇧⌘C (Copy URL as Quote, needs core selection), ⌘E (clash between Open Extensions and Use Selection for Find — owner call), ⇧⌘O (Little woven), ⇧⌘D (toolbar) and ⌥⌘F (Find and Replace) with their features | Arc 1.170.0 Settings › Shortcuts |
| [ ] | Arc's page menu items | MVP | Built: link items in Arc's order, Cast…, Translate/Use Original (#671), Chrome clutter removed. Remaining: Capture Image… (needs image box from core), Open Link in Little woven, and a check that right-clicks an image | Arc 1.170.0 ax |
| [ ] | Arc's other menu items | MVP | Built: Arc titles and menus for built features, including Edit Theme…, New Profile, New/View Boards (#3073). Remaining: items waiting on their features (Manage Spaces, toolbar) | Arc 1.170.0 ax |
| [ ] | New Note / New Note Split in the profile's notes service | MVP | Built (#698): Settings › Features › New Note per profile (Notion, Google Docs, Word, Confluence), ⌃⇧N and command bar. To tick: running app on an engine with the core's notes service | Arc help centre, Arc 1.170.0 Settings › Shortcuts |
| [ ] | Everyday rows, the app's side | MVP | Built (#1636): General's Appearance and Dock icon takes Space's color, Tabs & Sidebar's profile-move prompt, edge reveal and Restore earlier sidebar, About's Show what's new. To tick: verify Dock icon on Mac with the switch off | Ours |
| [ ] | Arc's other tabs (Settings) | MVP | Built: Links and Peek's switch. Remaining: Icon (waits on alternate app icons, owner's call) | Arc 1.170.0 cap |
| [ ] | Translate a page in another language | MVP | Built (#671): URL field mark, prompt card, Always Translate, page menu items, on-device Apple Translation (macOS 26+). To tick: `./check.sh translate` on Linux and Mac, plus Apple Translation on macOS 26 with Spanish model | Arc help, Arc release notes |
| [ ] | Battery Saver | MVP | Built (#686): Chrome's Battery Saver below 20% on battery with toast, URL field leaf and command. `./check.sh battery` passes on synthetic battery. To tick: verified once on a MacBook below 20% on its real battery | Arc help (#686), Chrome |
| [ ] | Overlay scroller | MVP | Built: AppKit overlay scroller (4 pt knob, 3 in) and legacy 5 pt knob under Show scroll bars: Always. Legacy checked on hosted Mac. To tick: overlay knob verified on a Mac or VM with no mouse (`scroller.mp4`) | Arc 1.170 |
| [ ] | Theme picker haptics | MVP | Built (#688): single trackpad detent when handle, intensity or dial hits a stop, respecting Settings' haptics switch. To tick: felt on a Mac trackpad with haptics on and off | Arc, #688 |
| [ ] | The banner offers automatic updates | MVP | Built (#678): when automatic checks are off, the open update banner offers Update Automatically. To tick: capture on Mac (`PREVIEW_UPDATE=ready-open PREVIEW_UPDATE_CHECKS=off`) | Arc 1.170 |
| [ ] | Get nightly builds | MVP | Built (#871): Settings › About switch under the version, on by default on nightlies, never downgrades when turned off (`check/nightly.sh`). To tick: verify the first nightly offered to a release build opted in | ours |
| [ ] | Inactive, Reduce Transparency, Increase Contrast | MVP | Built: AppKit material follows active state and accessibility settings. Inactive and Reduce Transparency measured on VM. To tick: verify Increase Contrast via System Settings switch on a Mac VM | Dia 1.50.1 cap |
| [ ] | No gap switching loaded tabs | MVP | `./check.sh switch-frames` passes on Mac and Windows; fails on Linux under X11 where Space switches still blank (#1438) | Arc 1.171 RE |
| [ ] | ⌘W's note for an archived tab | MVP | Not shown; unverified whether Arc shows one | Arc 1.170 rec |

## Phase 4

| Done | Item | Phase | Target | Source |
|---|---|---|---|---|
| [ ] | Library's Boards | 4 | Arc's Easels & Notes counterpart (#3073): Library section after Spaces listing profile's Boards, Open/Delete menu, Window › View Boards…; none in private windows | Arc 1.170.0 cap |
| [ ] | Boosts: scripts per site | 4 | Second slice after dedicated security review; runs on next load | Arc, Flecha |
| [ ] | Boosts: seeing and turning off | 4 | Site Controls tile/switch/"…" items, command bar commands, Library › Boosts, Settings › Features toggle; Arc's look unmeasured | Arc |
| [ ] | Boosts: script changed outside the browser | 4 | Stays off until re-enabled in the browser (ships with Boost scripts) | principle 3 |
| [ ] | Peek: triggers | 4 | Arc's triggers unmeasured | — |
| [ ] | Peek: open, close, expand motion | 4 | Arc's timings unmeasured | — |
| [ ] | Little Arc: bar | 4 | Built: header bar, ⌘L/⌘T command bar inside, Copy Link, Open in Space ⌘O and 240 pt filterable Spaces menu. To tick: Arc's bar measured or woven's confirmed | Arc (Ardia), Ardia, #1407 |
| [ ] | Little Arc: archive | 4 | Built (#693): unused Little woven windows auto-archive (default 6 h, configurable in Settings › Features) and Archived Tabs filters to them. To tick: Arc's Filter menu measured or woven's confirmed | #693, ours |
| [ ] | Little Arc: a full window | 4 | Built: current macOS desktop, over full-screen windows, full-screen video, pinned extensions. To tick: verify bringing one back from another desktop | Arc help centre |
| [ ] | Little Arc: visuals and motion | 4 | Built on Mac: grows from 40 × 28 under pointer in 0.12 s without fade. To tick: Arc's size, radius, colours and closing measured or woven's confirmed | #1407 |
| [ ] | Mini Player at rest | 4 | Built (off Windows): 6 pt corners, 1 pt white 0.17 rim. To tick: `media` run capture and ~125 ms appear delay measured | Dia 1.50.1 rec |
| [ ] | Mini Player hover | 4 | Built: flat black 0.35 scrim over 200 ms, close top-left and back-to-tab top-right. To tick: `media` run capture under pointer | Dia 1.50.1 rec |
| [ ] | Mini Player throw | 4 | Built (#2099): > 350 pt/s or > 6 pt throw to corner ±45°, 10 in, spring 0.9 s / ζ 0.9, 40 pt side catch. To tick: `./check.sh media` captures on Mac and manual throw check on Windows | Dia 1.53.0 bin, owner |
| [ ] | Themes: texture | 4 | Built: four woven textures (Noise, Dust, Weave, Fleck), quarter strength when inactive, imported from Arc (picker currently offers none) | Arc 1.167, Arc 1.170 rec |
| [ ] | Agent confirmations, handoffs, take over, status, activity, allowed sites with Revoke | 4 | Built and driven in `./check.sh mcp` and `agents` except time limits (confirm 5 min, handoff 15 min). To tick: verify time limits (#2184) | Ours |

## Later

| Done | Item | Phase | Target | Source |
|---|---|---|---|---|
| [ ] | Environments: setup | later | Add, edit, remove a project's origins in Settings | Flecha |
| [ ] | Environments: switching | later | ⌥⌘E (*interim*); swaps origin only, command bar lists other origins | Flecha |
| [ ] | Environments: badge | later | URL field names the origin's environment; production red | Flecha |
| [ ] | Environments: agents on production | later | Ask first on production origins, as for pay and send; owner to confirm | Ours |
| [ ] | Swipe back/forward overlay | later | Follows system setting; scrollable carousels keep the gesture | Dia P§8 |
| [ ] | Scripts | later | Built (#704): woven's macOS AppleScript dictionary behind Settings › Agents' switch (off by default), logged under What scripts did, never Chromium's dictionary or page JS. To tick: `check/scripting.sh` on hosted Mac | Ours |
