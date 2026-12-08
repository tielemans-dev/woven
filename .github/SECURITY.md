# Security policy

woven is in beta on macOS, Windows and Linux. Its releases update themselves, and some people run
it from source. Report vulnerabilities privately and don't disclose them until a fix has had a
fair chance to ship.

## Where to report

**It reproduces in Chrome.** Then it's Chromium's. Report it to Chromium
([how](https://www.chromium.org/Home/chromium-security/reporting-security-bugs/)). We take the fix
with the Chromium release that carries it.

**It's woven's own.** Report it through
[GitHub's private vulnerability reporting](https://github.com/tielemans-dev/woven/security/advisories/new).
Never in a public issue, pull request or discussion. woven's own is:

- **The core**, our C++ in Chromium's browser process (`core/`), which runs outside the sandbox.
- **The C API** (`core/public/browser_core.h`) and the UI that calls it (`app/`).
- **The agent tools and their permission rules.** An agent must act only within the user's
  sessions. It's a vulnerability if one can read a password, cookie or autofill data, run its own
  JavaScript in a page, reach a page that isn't http(s), act without the required permission,
  confirmation or handoff, or act without an entry in the activity log. So is a page that can
  make an agent do any of these.
  An MCP client's token is plain text: woven writes it into the client's own config, or into the
  JSON that Copy MCP config puts on your clipboard, and keeps a copy in its agents file. Any
  process running as you can read it. It gives that client's connection to woven, under the same
  permission rules and confirmations as the client itself, and nothing else. Turning off Settings ›
  Providers › Let apps connect over MCP ends the client's sessions, and woven refuses its token
  until you turn it back on.
- **Updates**: how woven and its engine are fetched, pinned, packaged and installed
  (`engine/fetch.sh`, `engine/pins.ini`, `.github/workflows/release.yml`), and how a copy updates
  itself. On the Mac it's Sparkle, and on Windows woven's own updater
  (`app/platform/windows/updates.cc`): both read the same appcast and check each update's EdDSA
  signature against the key built in. On Linux the Flatpak updates from woven's Flatpak
  repository, which woven's key signs. A copy from the Microsoft Store is the Store's to update.
- **The engine patches** (`engine/series`, `engine/patches/`), including a Chromium protection they
  turn off.

## What a report needs

- The woven version and build, as Settings › About shows it, and the Chromium version: Copy Build
  Info copies both, with the system and the chip (Help › Troubleshooting on the Mac, the command
  bar elsewhere). Built from source, the commit and `chromium.version` in `engine/pins.ini`.
- The system: the macOS version and chip; the Linux distribution, install method (Flatpak or
  source) and session (Wayland or X11); or the Windows version and how woven was installed.
- Whether it reproduces in Chrome at the same version.
- Steps or a proof of concept on pages you control. Test only on your own machine, with throwaway
  profiles and accounts.
- The impact: what an attacker gains and what they need first (a visited page, an installed
  extension, a connected agent or local access).
- For agents: the MCP client, the tool calls and the permissions the agent had.

We prioritize woven's own security fixes ahead of other work and publish an advisory crediting you
(unless you prefer not to be named) once the fix is on `main`.

## Patch lag

The time between a Chrome security release and the same fixes in woven is what matters most for a
Chromium browser. A daily check picks up Chromium security point releases on our pinned major
automatically; major upgrades are reviewed before updating. Installed copies get fixes through
their updater, and builds from source have them once pulled and rebuilt.
