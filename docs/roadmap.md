# Roadmap

Open parity rows live in [ux-parity.md](ux-parity.md); per-OS check coverage is reported by `tools/runs-per-os.py`.

## Phases

- **Phase 0 (UX spec)** — *Partly met*: Arc 1.170 core surfaces in [ux-spec.md](ux-spec.md); unmeasured items follow [ux-principles.md](ux-principles.md) and Dia baselines (#2177 closed).
- **Phase 1 (GPUI + Chromium spike)** — *Met* (`91ddfe6`).
- **Phase 2 (Prebuilt ungoogled-chromium engine + Linux core compile)** — *Met* (`engine/fetch.sh`, #2010).
- **Phase 3 (Daily-driver MVP on Mac)** — *Partly met*: signed/notarized Sparkle builds shipped through ilo 0.3.0 (woven 0.1.0 next); open MVP rows in [ux-parity.md](ux-parity.md) (#2178); performance gate not yet held.
- **Phase 4 (Polish, parity, agents)** — *Partly met*: built Peek, Little woven, link rules, themes, Boosts (CSS/Zap/editor/Arrange), passkeys, Mac FairPlay & Linux Widevine DRM, agents stack (#1481, #1750, #1858). Open: sync (#589), Mac/Windows Widevine (#649), Boards (#3073), Boost scripts, open [ux-parity.md](ux-parity.md) rows.
- **Phase 5 (Windows & Linux)** — *Partly met*: both ship with updates; Windows builds unsigned (#2180), some per-OS runs open (#2179), performance gate not yet held. (On wlroots XWayland, use native Wayland so panels keep focus, #1646.)

## Performance gate

**Not held** (`./check.sh perf`, #2142; release-time comparison #456 open). Current gaps: 10/20-tab memory 12–62% over Chrome (#2138), 15–20 ms tab switch.

| Metric | Target |
|---|---|
| Cold launch → window on screen | ≤ Chrome |
| Tab switch → shown | ≤ 16 ms (Chrome: 8 ms) |
| New tab → first paint | ≤ Chrome |
| Memory at 1, 10 and 20 tabs | ≤ Chrome |
| Idle CPU and wakeups, 20 tabs | ≤ Chrome |
