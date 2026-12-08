# Engine

Chromium built as Chrome's framework from ungoogled-chromium + `engine/series`.

## Local commands

- **No core changes**: `engine/fetch.sh` downloads a prebuilt engine from `engine/prebuilt.ini` (`MartinPTielemans/ilo-engine`): first one published under HEAD's core key (`tools/core-key.sh`: a hash of `core/`, `engine/series`, `engine/patches` without `*.md`, and `chromium.version`; the engine workflows tag each release with it via `tools/engine-key-publish.sh`), from any history, else the nearest by ancestry. Releases set `ENGINE_FETCH_STRICT=1` and take only a key-matched engine; key an older release built from the same core with `tools/engine-key-publish.sh <os> <commit>`. `tools/core-same.sh --abi` allows comment/whitespace and additive `browser_core.h` changes (appending to `bc_host`, `bc_api`, enums, or new constants/types; put new functions in `bc_api`, never new `BC_EXPORT`s).
- **Mac local build**: `./setup.sh` + `./build.sh` (`Release`), or `./setup.sh dev` + `./build.sh dev` (`Dev`, faster relinks + DCHECKs). Never use plain `ninja` (`build.sh` caps memory).
- **Security point releases** (same major): auto-detected daily by `engine.yml`'s `point-release` job (`point-release.sh`). Update in place with `./setup.sh update` (and `update dev`), then build incrementally. New Chromium majors wait for owner sign-off.
- **Core unit tests (Linux runner)**: `gh workflow run engine.yml --ref <branch> -f job=core-tests [-f filter=...]` or push `core-tests/<name>`. Local core syntax check: `engine/check-linux.sh`.
- **Publish Mac prebuilt**: `tools/mac-engine-publish.sh` (requires clean `engine/` and `core/` pushed to GitHub; strips local checkout paths from `core-syntax.tar.zst`; `local_dsyms` required to publish local dSYMs containing `$HOME`). Nightly daemon: `tools/mac-nightly.sh install|status|uninstall`.

## Platform & toolchain traps

- **macOS SDK**: requires the universal Xcode SDK version pinned in Chromium's `build/config/mac/mac_sdk.gni` (26.5 for Chromium 156/157), even when a newer Xcode is installed (macOS 27 SDK stubs break pinned LLVM's linker). `chromium-xcode-build-define.patch` prevents Xcode bumps from forcing full rebuilds.
- **Linux**: `engine.yml`'s `linux` job runs on self-hosted runner (`$ILO_ENGINE_ROOT/linux`, ~100 GB). `linux/test.sh` pins test fonts from `chromium-fonts` (update pin on major bump).
- **Windows cross-build (on Linux)**: `engine.yml`'s `windows-cross` job (`$ILO_ENGINE_ROOT/windows`, ~150 GB). Requires non-redistributable VS + Windows SDK zip in `$ILO_ENGINE_ROOT/windows-toolchain` unpacked into a case-insensitive `ciopfs` mount (`vs_files`; never upload or redistribute). Build zip via `depot_tools\win_toolchain\package_from_installed.py <VS> -w <SDK> --noarm` matching Chromium's `build/vs_toolchain.py`. Sets `enable_playready=true` for DRM.

## Patch & privacy rules

- Keep Chromium patches minimal hooks; put new logic in `//browser_core`, and pure policy in `app/crates/` behind a `bc_host` question the core asks (as `agent_permission` with `woven-agents`' `permission`), so changing it needs no engine build. Domain substitution runs before `series`, so patches needing real hosts write them in full.
- Lagging platform repos keep rebased copies in `patches/<repo>/` (empty file = dropped patch) and delete that directory once the platform tags the version. Diff Helium/Ardia series each release.
- **What reaches Google** (Ardia patches):
  1. Security components only (`CRLSet`, `PKI Metadata`, `SSL error assistant`) via `update.googleapis.com` (1 min after launch, every 5 h, CUP + CRX3 verified, no cookies/pings/cohorts; Linux opt-in adds Widevine `oimompecagnajdejgnnjijobebaeigek`).
  2. Chrome Web Store (`chromewebstore.google.com`, `clients2.google.com`, `clients2.googleusercontent.com`) for user-confirmed installs, 5 h update checks, and malware kill-switch.
- **Crash reports**: Crashpad writes minidumps locally (Mac starts handler async to save ~670 ms launch); core uploads only when user opts in (`app/branding/crash-reports`, EU Sentry, prod builds only), omitting page URLs and heap memory.
