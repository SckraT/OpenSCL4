# Origin and historical material

OpenSCL4 is an independent fork of [OpenSCQ30](https://github.com/Oppzippy/OpenSCQ30), originally developed by Kyle Scheuing and contributors. SckraT maintains this fork at [SckraT/OpenSCL4](https://github.com/SckraT/OpenSCL4). Existing copyright notices and the [GPL-3.0-or-later license](../../LICENSE.txt) are retained; bundled dependencies and fonts keep their own licenses.

## What remains under upstream names

- Rust crates and Kotlin source packages retain `openscq30` / `com.oppzippy.openscq30` names. The command line target is `openscl4-cli` and the public command is `openscl4`; those names do not determine the installed application's identity.
- `gui/` is the inherited libcosmic GUI. Its `com.oppzippy.OpenSCQ30` AppStream/desktop resources, Windows version resources and install recipes describe that client, not the Slint release. Its AppStream CI check is a legacy metadata check.
- The old release record is preserved in [upstream-changelog.md](upstream-changelog.md). It includes the case-battery entry recovered during branch cleanup. Its version numbers do not prove that this fork published those releases.
- `fastlane/metadata/android/en-US/changelogs/` and its screenshots are inherited store history/assets. The current English title/descriptions identify OpenSCL4, but the directory is not a ready-to-publish store listing; see [its notes](../../fastlane/README.md).
- `screenshots/` contains legacy GUI illustrations. They do not represent the current Slint interface. Current OpenSCL4 1.0.0 screenshots under [`docs/images/`](../images/) were captured from the 1.0.0 packages; they are not inherited assets. Historical demonstrations: [upstream desktop video](https://github.com/user-attachments/assets/3df615f5-2e5d-44e8-9604-f5175c11ea5b) and [upstream Android video](https://github.com/user-attachments/assets/bf48a9f3-db73-4f26-b1e7-edac5f3fba32).
- Upstream URLs inside dependency patches and regression-test references identify the actual source of that dependency or evidence. They are not fork support links and should not be replaced mechanically.

## Transferred SoundcoreNext UI-kit components

The closed desktop pilot's device card, sound-mode tiles and equalizer components were adapted from SoundcoreNext
`v2.0.0` (`c1bf3e6881d2806972bf1fbe7f52fd5589997462`), licensed GPL-3.0-or-later, Copyright (C) 2026 Soundcore
research contributors. That project's `desktop/ui` tree is itself vendored from OpenSCL4 commit `01276e08` and
keeps this repository's GPL-3.0-or-later terms, so the adaptation adds only the same-project attribution and that
project's separate copyright notice; no new license text is introduced.

The transferred and adapted files are `desktop/ui/components/device_card.slint` (from
`desktop/ui/pages/overview.slint` and `desktop/ui/pages/devices.slint`), `desktop/ui/components/sound_mode.slint`
(from `desktop/ui/components/modes.slint`) and `desktop/ui/components/equalizer.slint` (from
`desktop/ui/pages/equalizer.slint`). The generic UI-kit primitives and design tokens added to
`desktop/ui/components/basics.slint` and `desktop/ui/theme.slint` (composition, type, field, status, progress and
metric components; semantic spacing, control, icon and type tokens) come from the same revision's
`desktop/ui/components/basics.slint` and `desktop/ui/theme.slint`. Each file header names its donor path and the
changes made; the pilot's bindings, session rules and protocol behavior remain this project's own and were not
transferred.

For the `--desktop-pilot` release-window integration the transfer is narrowed to improvements of components the
existing `AppWindow` already uses: its mode tiles in `desktop/ui/components/modes.slint` gain the donor's selected
state exposed to assistive technology and the donor's localized tile names, and the shared controls in
`desktop/ui/components/basics.slint` (button, chip, toggle, check row) gain the donor's accessibility state
bindings. The pilot-window component files (`device_card.slint`, `sound_mode.slint`, `equalizer.slint`) belong to
the previous comparison window only and are not part of the release-window result.

## Current identity and support

The current clients install as OpenSCL4. The Android release ID is `io.github.sckrat.openscl4`; Windows installer/app identity and Linux desktop ID are separate from upstream. Desktop data lives under `openscl4/` in the platform configuration directory; Android uses its own application sandbox. There is no automatic data import from OpenSCQ30. See [ADR 0003](../adr/0003-separate-application-identity.md).

Report fork problems to [OpenSCL4 Issues](https://github.com/SckraT/OpenSCL4/issues), and submit translations as pull requests to this repository. Upstream stores, translation hosting, signing keys and the upstream maintainer's email are not this fork's distribution or support services. The inherited GitHub funding configuration has been removed rather than representing the upstream author's sponsorship as funding for OpenSCL4.

## Documentation snapshots

The [accepted plan](../cross-platform-release-plan.md) and [implementation log](../implementation-status-2026-10-19.md) retain earlier observations and measurements as dated history. Read their status notes and latest sections; older paragraphs about source state, signing preparation or unbuilt packages are not claims about the current checkout. The current operational instructions are [the release guide](../build-release.md) and its platform guides.
