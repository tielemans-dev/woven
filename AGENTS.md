# woven

Open-source Arc-style browser: ungoogled-chromium (`engine/`, C++ core in `core/`), GPUI Rust UI (`app/`), Swift/WebKit iPhone app (`mobile/ios/`), static website (`site/`).

## Product invariants

1. **Speed is the product.** Meet `docs/roadmap.md`'s hot-path gate (tab switch, new tab, command bar, launch): no JS UI runtime, no off-screen page rendering, no idle polling timers, no avoidable per-tab work.
2. **Cannot be taken away.** GPL-3.0-or-later (`site/` is MIT). No license/entitlement checks, paid features, ads, or data selling; user-data services stay self-hostable.
3. **Agents get sessions, never secrets.** Agents act in logged-in http(s) sessions, never read passwords, cookies, or autofill (an opt-in `sign_in` fills unseen), or run arbitrary page JS. New agent capabilities ship with permission check, confirmation UI, and activity log.
4. **Arc's feel, woven's look.** Arc's structure/behavior/timings (Dia's command bar & motion, 1-frame open) are the baseline unless strictly better and justified in its PR. Look (`app/design/tokens.toml`) is woven's own; never import other browsers' assets or names. Follow `docs/ux-principles.md` for unmeasured surfaces. **Woven 2.0** (Blueprint) supersedes Arc/Dia where they differ: neutral Liquid Glass floating rail with page-aware auto-slimming, 34 px cell grammar, One Field (`⌘T`/`⌘F`), global Agents with Co-Browse Split and amber handoff, Stage Overview, 5-room Settings. Cite this direction instead of per-difference Arc justification; Arc timings still hold elsewhere.
5. **Privacy strict by default.** Crash reports (EU Sentry) and daily counts are opt-in; WebRTC uses `default_public_interface_only` (or relay behind proxy); web platform defaults stay strict.

## Glossary

- **Space** (tabs, pinned tabs, theme color) vs **profile** (cookies, history, logins, extensions; shared by multiple Spaces).
- **Agent**: external MCP client, or a thread on the user's own login or API key for any provider at full parity (their `claude`/`codex` CLI, or woven's own loop for an API-key account; no woven-hosted AI account), working in an **Agent Space**. **Handoff**: pausing an agent tab for user sign-in, 2FA, or CAPTCHA.

## Owner-machine safety

- Never send synthetic keys/clicks outside the app: use `BROWSER_DRIVE=1` stdin commands (`app/platform/mac/drive.mm`), or confirm our app is frontmost right before each event.
- Never run plain `screencapture` over the desktop: use `tools/window-screenshot.sh <pid> out.png` or `tools/window-record.sh <pid> <seconds> out.mp4`.
- Open dev/preview windows off main monitor: `BROWSER_DISPLAY=builtin` or `HEADLESS_STAGE_DISPLAY=<id>` (fail-closed) on Mac, `tools/headless.sh` on Linux.
- Test with throwaway profiles (`~/Library/Caches/browser-app`); never touch real Chrome/Arc profiles or logged-in accounts without sign-off.
- Ask before starting a fresh Chromium checkout or a Chromium major version bump. You may adjust GN (Generate Ninja) build arguments within the requested work without separate approval. Explain the effect and verify the affected build profiles. Build via `engine/build.sh` (never plain `ninja`, which can OOM/panic the Mac). Read `engine/README.md` before changing pins or patches.
- Never edit `app/.deps/` in place (shared read-only cache); use `ILO_SETUP_LOCAL=1 ./setup.sh` and regenerate patches.
- Never create folders in `~/Projects`; scratch/downloads go in gitignored `.deps/` or `~/.cache`.
- Never run `lldb` (auth prompt); diagnose hangs with `sample <pid>`, crashes with `~/Library/Logs/DiagnosticReports` (`___forwarding___` = freed ObjC object).

## Cross-surface checklist

Walk before calling work done:
- **UI & agents**: one core API (agent paths: invariant 3).
- **UI primitives (`woven-primitives`)**: check `app/crates/woven-primitives/CATALOG.md` before hand-rolling UI behavior; skin via `.style_part`/`.unstyled().render`, and follow `app/crates/woven-primitives/AGENTS.md` for new reusable behavior.
- **Keyboard focus**: test with focus in both the page and GPUI (`tab_key_before_page` / `tab_key_unhandled`).
- **Overlays over pages**: child windows (`AddOver`); close on outside click before dispatch, reclaim keyboard if Chromium steals focus on commit, draw before showing, start motion on first visible frame (`window.is_visible()`).
- **Text & windows**: Japanese IME (GPUI + pages), resize, fullscreen.
- **Profiles vs Spaces**: logins/cookies/extensions/sensitive sites belong to profile; tabs to Space.
- **Platforms**: keep per-OS code in `app/platform/` / `core/platform/`; run `engine/check-linux.sh` for core changes.
- **Hot paths & docs**: include before/after gate timings for hot-path changes; update `site/` or `README.md` on user-visible changes.
- **Reverse states**: every way in needs a way out and inspection.

## Dev, verify, and taste

- `app/`: `./setup.sh` (`ui`/`dev`), `cargo test --profile fast --lib` (`--release` before push), `./build.sh`, `./check.sh [runs...]`, `cargo run --profile fast --bin preview`, `BROWSER_CHECK=1`. Stop spawned processes (`pgrep -fl Browser.app` empty); report skipped driven checks.
- Resize captures (`sips -Z 1000`) before inspecting. Run `python3 -I tools/check-lints.py`.
- Taste: simple systems, smallest unsurprising model, no speculative complexity; put the why in commit messages.
- For requested changes, you may commit (`git commit -s`, conventional title, human authorship), push the task branch and open a PR without separate approval. Merges and releases still need explicit approval. Keep one issue per worktree from `origin/main` and scratch notes out of the repo. Ask before breaking a conflicting rule.
