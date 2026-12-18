# Rune on Woven's macOS test display

This experiment mounts a floating rail and One Field above real Chromium pages. Woven keeps
the run loop, page views, glass, tab model and navigation. Each child panel owns a Metal layer
and a Rune `LayerHost`. The normal build has no Rune dependency.

From the repository root on a Mac with the usual Woven build tools and Screen Recording access, run

```sh
app/platform/mac/rune/build.sh
tools/ui-smoke.sh --rune
cargo test --release --locked --manifest-path app/platform/mac/rune/Cargo.toml -- --test-threads=2
```

The build uses the dev bundle in `app/build/Browser.app` and makes one if missing. After an
engine change, rebuild the dev bundle first. The test drives a separate `app/build/Rune.app`
on a private display with a fresh disposable profile. Use the script to launch it. The driver
commands `rune on`, `rune state` and `rune off` work only in the experimental build on the stage.

The rail shows up to three tabs from the current Space, with initials for icons. ⌘T filters
open tabs by title. Return selects the first match or opens the entered address through Woven.
⌘F and Return find text on the page. Escape and outside clicks dismiss the field. The collapsed
GPUI rail stays visible. This single-window prototype covers basic editing and composition.
It lacks the full suggestion system, Ask mode and native text services such as reconversion.

## Reading the smoke results

Run `RUNE_OPENS=60 tools/ui-smoke.sh --rune` for a longer sample. The default is ten
opens per surface. The two timing runs finish before the first screenshot. On the private
display, taking a screenshot just before a batch delayed the next one or two opens on both
surfaces. Keep capture and resize work out of timing runs.

The output directory contains every measured open in order in `GPUI-ms.txt` and
`Rune-ms.txt`. GPUI logs its first visible frame. Rune logs AppKit window visibility.
Both include window management. Neither measures when pixels reach the display. Setup
precedes each series. The first Rune field open is included.

For an outlier, find the corresponding `key t cmd` step in `browser.log`. Compare
`rune: field phases ms` with `rune: field visible` in that step. The phase line splits
synchronous work into preparing the field, drawing, attaching the child window, ordering
it, making it key and assigning the first responder. The draw time covers the CPU call,
which can reuse a frame. Visibility can arrive during that work or later. Both timings
start when the host begins opening the field, so adding them would double-count time.

Each ten-second idle sample follows its open series and includes the app and its helpers.
The script fails if Rune requests any frames during idle. Helper counts and startup work
can vary between samples. These are diagnostics for a hybrid build. The release performance
gate still requires separate builds with equivalent UI, representative tab counts and
matching timing boundaries.
