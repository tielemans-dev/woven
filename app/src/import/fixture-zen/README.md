# A made-up Zen profile

A home folder holding one Zen profile, laid out as the Mac keeps it
(`Library/Application Support/zen`), for the tests of ilo's Zen reader (`../zen_tests.rs`) and
`check/import/zen.sh`. It holds no real account or browsing data: every address is on
example.com, example.org or a made-up subdomain, and nothing in it was ever any person's Zen.

**Format.** Written as Zen 1.18 and later write `zen-sessions.jsonlz4`, learned from Zen's own
source (`zen-browser/desktop` at `d0d7cd2bdf3d63821278fefb85df6de7aed4db3f`) and Firefox 160.0.1's
`IOUtils` framing. No code came from either.

**Files.**
- `sessions.json` is the session, readable. `make.py` frames it as
  `Profiles/made-up.Default (release)/zen-sessions.jsonlz4`: `mozLz40\0`, the JSON's length as a
  little-endian u32, then one LZ4 block. After changing `sessions.json`, run
  `python3 -I src/import/fixture-zen/make.py`; a test fails until the frame matches.
- `containers.json` is Firefox's containers: the four defaults by `l10nId`, an internal one that
  isn't public, and Studio Clients by name.

**What it holds.**
- Three workspaces: Home (🏡, a two-colour gradient, no container), Studio (a `chrome://` icon, no
  colours, the Studio Clients container) and Work (💼, one colour, the Work container).
- Home's pinned tabs: Docs at its pinned URL under the name the user gave it; a Reading folder with
  a nested Later folder, placed by `prevSiblingInfo`; a side-by-side split of two; a grid split of
  four; a tab in the Shopping container; `about:preferences`; a Glance tab; an empty tab; and a live
  folder.
- Work's pinned tabs: a Projects folder at the start, a tab, and a stacked split of three.
- Essentials in no container, Banking and Work, one URL twice, and a folder in Essentials.
- Unpinned tabs: one in a Firefox tab group that isn't a Zen folder, a new tab page, and one in a
  container other than its workspace's.
- One tab's `formdata` and `storage`, holding made-up values the reader must never keep.
