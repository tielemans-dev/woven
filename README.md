# woven

An open-source, Arc-style browser built on Chromium and Rust: fast to use, and built to be the browser AI agents work in.

<img alt="woven showing the Work Space sidebar on the left (favorites, pinned tabs, a Launch folder, Today tabs, and the Space switcher at the foot) beside the Tailwind CSS website on the right" src="docs/images/woven.webp">

## What makes woven different

### Arc's sidebar and Spaces, on Chromium

Your tabs live in a sidebar organized into Spaces. Favorites sit at the top, each Space keeps its own pinned tabs, folders, and Today tabs that archive automatically when left alone, and profiles stay separate from Spaces so several Spaces can share cookies, logins, and extensions.

A command bar (`⌘T` / `Ctrl+T`) opens pages, tabs, and commands. Split view, Peek, Little Window, link rules, and Space themes are built in. Underneath is [ungoogled-chromium](https://github.com/ungoogled-software/ungoogled-chromium), so sites work as they should, extensions install from the Chrome Web Store, and uBlock Origin blocks ads and trackers from the first page. Passwords, autofill, passkeys, and import from other browsers (plus exported passwords) come included.

### Speed is the product

Hot-path UI is compiled Rust using [GPUI](https://www.gpui.rs/), drawn directly beneath Chromium's native page views. There is no JavaScript UI runtime, no off-screen page rendering, and no background polling waking an idle browser. Every hot path is tracked against Chrome in the [performance gate](docs/roadmap.md#performance-gate).

### The browser AI agents work in: sessions, never secrets

Ask your own Claude Code or Codex CLI from the command bar, using your existing Claude or ChatGPT plan, or connect any MCP client to woven's built-in local MCP server. woven has no AI service or assistant of its own.

Agents work in isolated tabs of their own while you keep browsing, never stealing your focus or cursor. You choose what each thread can do (*Look only*, *Work on pages*, or *Full access*), block sites you want off limits, step in at logins, 2FA, or CAPTCHAs, and inspect every action in the activity log. Agents never read your passwords, cookies, or autofill data, and stay off until you turn them on.

### Free, open source, and yours to keep

woven is licensed under the GPL-3.0-or-later, with no paid features, no license checks, no ads, and no data selling. Sync your Spaces, bookmarks, passwords, and open tabs between devices end-to-end encrypted with 24 recovery words, using woven's sync server or one you host yourself.

## Install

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
