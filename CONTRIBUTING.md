# Contributing

woven is in beta on macOS, Windows, and Linux with one maintainer and limited review capacity. Meeting this guide makes a PR eligible for review, not guaranteed to merge. Focused bug fixes, reliability, and performance work are likeliest to land.

## Where things go

- **Bugs / site breakage / crashes / agent issues / feature ideas**: GitHub Issues using the matching form (reproduce on public pages; never post private URLs, cookies, or account data). For agent-assisted triage, follow [.github/triage/PLAYBOOK.md](.github/triage/PLAYBOOK.md).
- **Conduct**: we follow the [Code of Conduct](CODE_OF_CONDUCT.md); it says how to report a problem privately.
- **Security vulnerabilities**: [Private vulnerability reporting](https://github.com/tielemans-dev/woven/security/advisories/new) ([SECURITY.md](.github/SECURITY.md)), never a public issue. Bugs reproducing in Chrome go to [Chromium's tracker](https://issues.chromium.org).

## Before opening a PR

- **Agree on scope first**: features and behavior changes require maintainer approval in an issue; substantial bug fixes link a triaged issue; tiny obvious bug fixes explain why no prior issue was needed.
- **Off the table**: Electron, WebKit/Gecko on desktop, closed source, paid features, ads, license checks.
- **One problem per PR**: split independent problems; use `closes #N` only for the issue actually fixed.
- **Vouching**: [.github/VOUCHED.td](.github/VOUCHED.td) tracks trusted/denounced contributors (`/recheck-vouch` re-runs); denounced authors are closed without review.

## Evidence & triage

- State how you reproduced the problem, what checks you ran, and what you could not check. Include before/after captures (`tools/window-screenshot.sh` / `tools/window-record.sh`, uploaded to GitHub, never committed) for UI/motion changes, and before/after timings against [docs/roadmap.md](docs/roadmap.md) for hot-path changes.
- Issue states (mutually exclusive): `needs-triage` → one of `ready`, `needs-repro`, `needs-mac-repro`, `needs-decision` (requires question + 2–3 options + recommendation), `needs-more-info` (closes after 7 quiet days), or `on-hold` (decided, parked until a later milestone or a second sighting). Record decisions in place and remove `needs-decision`; in the same step set the next status (`ready` if the work can start now, `on-hold` if it waits for a milestone or a second sighting, or close it if declined or a duplicate), so the issue always has exactly one status.

## Sign-off & third-party code

- Sign off every commit (`git commit -s`, [DCO](https://developercertificate.org/)). Human authorship only (no AI `Co-Authored-By` or "Generated with" lines; enforced by CI).
- Licenses: `site/` is MIT, everything else GPL-3.0-or-later. Copied code must keep its license/copyright header, name its source and upstream commit, and update `NOTICE` if required. Never import other browsers' assets or names.
