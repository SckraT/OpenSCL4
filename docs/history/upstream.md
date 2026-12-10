# Origin and historical material

OpenSCL4 is an independent fork of [OpenSCQ30](https://github.com/Oppzippy/OpenSCQ30), originally developed by Kyle Scheuing and contributors. SckraT maintains this fork at [SckraT/OpenSCL4](https://github.com/SckraT/OpenSCL4). Existing copyright notices and the [GPL-3.0-or-later license](../../LICENSE.txt) are retained; bundled dependencies and fonts keep their own licenses.

## What remains under upstream names

- Rust crates and Kotlin source packages retain `openscq30` / `com.oppzippy.openscq30` names. The command line target is `openscl4-cli` and the public command is `openscl4`; those names do not determine the installed application's identity.
- `gui/` is the inherited libcosmic GUI. Its `com.oppzippy.OpenSCQ30` AppStream/desktop resources, Windows version resources and install recipes describe that client, not the Slint release. Its AppStream CI check is a legacy metadata check.
- The old release record is preserved in [upstream-changelog.md](upstream-changelog.md). It includes the case-battery entry recovered during branch cleanup. Its version numbers do not prove that this fork published those releases.
- `fastlane/metadata/android/en-US/changelogs/` and its screenshots are inherited store history/assets. The current English title/descriptions identify OpenSCL4, but the directory is not a ready-to-publish store listing; see [its notes](../../fastlane/README.md).
- `screenshots/` contains legacy GUI illustrations. They do not represent the current Slint interface. Current OpenSCL4 1.0.0 screenshots under [`docs/images/`](../images/) were captured from the 1.0.0 packages; they are not inherited assets. Historical demonstrations: [upstream desktop video](https://github.com/user-attachments/assets/3df615f5-2e5d-44e8-9604-f5175c11ea5b) and [upstream Android video](https://github.com/user-attachments/assets/bf48a9f3-db73-4f26-b1e7-edac5f3fba32).
- Upstream URLs inside dependency patches and regression-test references identify the actual source of that dependency or evidence. They are not fork support links and should not be replaced mechanically.

## SoundcoreNext improvements adapted into the OpenSCL4 window

The closed desktop pilot's `--desktop-pilot` start opens the existing OpenSCL4 window (`desktop/ui/app.slint`) on the
modular session. The transfer from SoundcoreNext `v2.0.0`
(`c1bf3e6881d2806972bf1fbe7f52fd5589997462`, GPL-3.0-or-later, Copyright (C) 2026 Soundcore research contributors) is
limited to improvements of components that window already uses:

- `desktop/ui/components/modes.slint` (`ModeTile`): the selected mode is exposed to assistive technology
  (`accessible-checkable` and `accessible-checked`), following the donor's `ModeTile` pattern. The tile label stays
  the window's own localized settings option: the protocol values already reach the page localized, so no
  protocol-to-text mapping was added;
- `desktop/ui/components/basics.slint`: `Chip` and `Toggle` expose `accessible-enabled` and
  `accessible-checkable`, and `CheckRow` exposes `accessible-checkable`, so the state they already draw reaches
  assistive technology. `Button` and the other shared primitives keep their existing `accessible-role`, label and
  default action; this transfer does not add a state they do not draw.

The donor's separate pilot-window components (`device_card.slint`, `sound_mode.slint`, `equalizer.slint` and its
`pilot.slint` composition) are not part of this transfer; that earlier work was superseded by the window-level
integration. The pilot's bindings, session rules and protocol behavior remain this project's own.

### Size tokens and shared primitives (#313)

The first wave of the larger UI-kit transfer adapts the donor's own size tokens and reusable components from the
same revision. The donor is GPL-3.0-or-later (root `LICENSE`, `NOTICE`: Copyright (C) 2026 Soundcore research
contributors); OpenSCL4 is GPL-3.0-or-later as well, so the adapted parts stay under the same license and the
attribution is kept in this section and in the affected file headers.

- `desktop/ui/theme.slint`: the semantic size tokens — `space-1` … `space-8`, `radius-small`,
  `control-height`, `control-height-compact`, `icon-small`, `icon-medium`, `icon-large`, `font-device` and
  `font-metric`. Every dimensional token already includes `Theme.content-scale`; a page must not multiply a
  token by the scale a second time. The colour tokens are the window's own palette and were not part of the
  transfer. `desktop/src/presentation.rs` pins both the 100 % values and the single multiplication for every
  token;
- `desktop/ui/components/basics.slint`: the composition primitives `Stack` (vertical rhythm), `Row`
  (horizontal rhythm) and `Spacer`; the type primitives `BodyText`, `CaptionText` and `CodeText` (Consolas
  stays reserved for commands and file names); the display primitives `StatusIcon` with `StatusKind`,
  `ProgressBar` and `MetricTile`. `StatusIcon` and `MetricTile` are displays, not buttons. The existing
  `Icon`, `Button`, `Chip` and `Panel` now use the icon, control-height and panel-padding tokens instead of
  their fixed sizes, so they scale with the rest of the window;
- `desktop/ui/pages/overview.slint`: the page's local dimensions were replaced with the size tokens (or with
  `Npx * Theme.content-scale` where the semantic scale has no step), the page's text and composition use
  `Stack`, `Row`, `BodyText` and `CaptionText`, and the device identity is centred by layout
  (`cross-axis-alignment`) instead of a manual child `y`. The page structure, callbacks, device strings and
  device behavior are unchanged. The hero, quick-toggle and grid redesign is `#321`/`#322`; the shared input
  field, the controls' accessibility states and the flow settings row are `#316`; the diagnostics page that
  consumes `StatusIcon`, `ProgressBar` and `MetricTile` is `#320`.

The donor's `TextField` and diagnostics page are not part of this wave; `messages.slint` is #317, and the
localization global (`components/localized.slint`) is adapted by the #318 wave below.

### Setting names, option values and sound-mode names (#318)

The #318 wave adapts the donor's localization global (`desktop/ui/components/localized.slint`) from the same
revision (`c1bf3e6881d2806972bf1fbe7f52fd5589997462`). The donor is GPL-3.0-or-later (root `LICENSE`, `NOTICE`:
Copyright (C) 2026 Soundcore research contributors), and the adapted file keeps the attribution in its header and
this section.

- `desktop/ui/components/localized.slint` (`LocalizedText`): a setting's name by its shared setting id with the
  model's label as the fallback, an option value by the displayed English value the model publishes, and a sound
  mode's name by its protocol code with a fallback. Protocol identifiers and product names have no branch, so they
  are not translated as words;
- the model publishes displayed values instead of protocol codes: `desktop/src/pilot/app_settings.rs` and
  `app_modes.rs` resolve setting names and option values through that catalogue, and the shared settings catalog
  (`lib/src/client/catalog.rs`) publishes each option's displayed value next to its stable code, so a page shows
  words while the command and CLI contract keep the codes. The two settings that share a code keep their own
  displayed values: the high-volume limiter's refresh rate ("Every reading", "Every 10 seconds", "Every minute") and
  Easy Chat's wait time ("5 seconds", "10 seconds", "15 seconds"). The Russian wording of a setting name matches the
  library catalog it replaces, so the window keeps its current English and Russian text;
- the donor's own branch set is not copied: the branches are the OpenSCL4 setting catalog and the option values this
  client produces. The retired two-argument protocol-code table (`PilotText.setting-option(setting, option)`) is
  replaced by the catalogue, and the new catalog strings need only the maintained Russian translation under the
  #314 rule.

## Current identity and support

The current clients install as OpenSCL4. The Android release ID is `io.github.sckrat.openscl4`; Windows installer/app identity and Linux desktop ID are separate from upstream. Desktop data lives under `openscl4/` in the platform configuration directory; Android uses its own application sandbox. There is no automatic data import from OpenSCQ30. See [ADR 0003](../adr/0003-separate-application-identity.md).

Report fork problems to [OpenSCL4 Issues](https://github.com/SckraT/OpenSCL4/issues), and submit translations as pull requests to this repository. Upstream stores, translation hosting, signing keys and the upstream maintainer's email are not this fork's distribution or support services. The inherited GitHub funding configuration has been removed rather than representing the upstream author's sponsorship as funding for OpenSCL4.

## Documentation snapshots

The [accepted plan](../cross-platform-release-plan.md) and [implementation log](../implementation-status-2026-10-19.md) retain earlier observations and measurements as dated history. Read their status notes and latest sections; older paragraphs about source state, signing preparation or unbuilt packages are not claims about the current checkout. The current operational instructions are [the release guide](../build-release.md) and its platform guides.
