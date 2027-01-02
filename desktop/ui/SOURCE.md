# Source record: SoundcoreNext UI kit adapted into the OpenSCL4 window

This file records the actual direction of the transfer, the donor revision, the licence and what did and did not
cross into `desktop/ui/`. It is the provenance record for the files marked as adapted and for `desktop/ui/UI_KIT.md`
and `desktop/ui/GUIDE.md`.

## Direction and donor

- **Direction:** SoundcoreNext → OpenSCL4. The donor is the research project
  [SoundcoreNext](https://github.com/SckraT/SoundcoreNext), `master` / published `v2.0.0`, commit
  `c1bf3e6881d2806972bf1fbe7f52fd5589997462` ("Prepare the repository for publication"). The OpenSCL4 window is
  this project's own; donor files were read and adapted, not copied wholesale.
- **Licence:** GNU General Public License v3.0 or later. The donor's root `LICENSE` and `NOTICE` carry the terms
  and the notice Copyright (C) 2026 Soundcore research contributors. OpenSCL4 is GPL-3.0-or-later as well, so the
  adapted parts stay under the same licence; the full text is the repository's root `LICENSE.txt`, and the adapted
  parts keep the donor's copyright notice.
- **Attribution:** the provenance record is [`docs/history/upstream.md`](../../docs/history/upstream.md), which
  names the donor revision, licence and copyright and lists each adapted area, together with this file. The files
  and documents whose header or origin section carries the full donor notice (revision, licence and copyright) are
  `desktop/ui/UI_KIT.md`, `desktop/ui/GUIDE.md`, `desktop/ui/messages.slint`, `desktop/src/messages.rs`,
  `desktop/ui/components/localized.slint` and `.agents/skills/use-openscl4-ui-kit/SKILL.md`; `desktop/ui/theme.slint`,
  `desktop/ui/components/basics.slint` and `desktop/ui/components/modes.slint` name the donor and GPL-3.0-or-later in
  a comment and point here. Not every file under `desktop/ui/` carries a donor header: most pages and components are
  this window's own markup, and only the adapted parts are attributed. No separate third-party licence file is
  added, because the donor is GPL-3.0-or-later like this repository and its licence is already the root
  `LICENSE.txt`.
- **Correction of the donor's own record:** the donor's `desktop/ui/SOURCE.md` described the opposite direction —
  OpenSCL4's window vendored upstream into SoundcoreNext at `01276e08`. That narrative belongs to the donor project
  and is not carried over; the direction that matters for this repository is the one above.
- **What is not here:** no closed or proprietary donor source is copied. The donor's Rust controller, its
  model/wiring, its demo device, its translations and its separate window are not part of the transfer.

## What crossed, by area

The donor revision below is the same `c1bf3e6` for every entry unless stated otherwise.

| Area                                                                        | OpenSCL4 files                                                                                                 | What was adapted                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| --------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Size and type tokens (#313)                                                 | `desktop/ui/theme.slint`                                                                                       | The donor's semantic spacing, radius, control-height, icon-size and device/metric type tokens. Every dimensional token includes `Theme.content-scale`; the colour palette stays the window's own and was not part of the transfer. `desktop/src/presentation.rs` pins the 100 % values and the single multiplication.                                                                                                                                                                                                                                                                                         |
| Composition, type and display primitives (#313)                             | `desktop/ui/components/basics.slint`                                                                           | `Stack`, `Row`, `Spacer`, `BodyText`, `CaptionText`, `CodeText`, `StatusIcon` with `StatusKind`, `ProgressBar` and `MetricTile`. The primitives are displays where the donor's are; `Icon`, `Button`, `Chip` and `Panel` use the size tokens.                                                                                                                                                                                                                                                                                                                                                                 |
| Shared input and control states (#316)                                      | `desktop/ui/components/basics.slint`, `range_slider.slint`, `settings.slint`, `select.slint`, `pages/*.slint`  | The donor's single-line input became the window's `TextField` (surface, focus ring, accessible label and placeholder), and the standard `LineEdit` in the Add device, equalizer and preset dialogs was replaced by it. `RangeSlider` gained `accessible-action-set-value` with the drag's bounds and step. The segmented choices, the drop-down rows, the preset editor's checkbox rows, `Chip`, `Toggle` and `CheckRow` declare the state they draw. `SettingRowView` became a flow row with the divider as its first layout child.                                                                          |
| Disabled state of the shared controls (#345)                                | `desktop/ui/components/basics.slint`, `settings.slint`, `range_slider.slint`                                   | The donor's later commit `25717bbbd9d7d12e759ef21cbd0dd97fe7ddd7a4` ("Accept the Windows client on the demo device and fix what it found", 2026-11-23, same GPL-3.0-or-later terms and copyright) binds `accessible-enabled` on the controls that draw a disabled state: `Button`, the `Segmented` options and `RangeSlider`. OpenSCL4 already declared it on `Chip`, `Toggle` and `Select` from #316; `CheckRow` and the other pointer controls have no `enabled` property and declare no disabled state. No visual, callback or device behaviour changed.                                                   |
| Runtime message catalog (#317, #319)                                        | `desktop/ui/messages.slint`, `desktop/ui/types.slint`, `desktop/src/messages.rs`, `pages/*.slint`, `app.slint` | The donor's `UiMessage { key, arg0, arg1 }`, `Messages.text` and `MessageParts` shape. The branch set is this window's phrases: connection failures, the recovering/lost link, the failed-change banner and its unconfirmed variant, the Add dialog's generic cause and the diagnostics probe states. The donor's other branches (quick-toggle and spatial-audio reasons, saved-profile writes, demo mode, the donor's Add dialog and diagnostics copy) are not copied. The Rust bindings publish `UiMessage` values.                                                                                         |
| Runtime label localization (#318)                                           | `desktop/ui/components/localized.slint`                                                                        | The donor's localization global: a setting's name by its shared id with the model's label as fallback, an option value by the displayed English value the model publishes, a sound mode's name by its protocol code. The branch set is the OpenSCL4 setting catalog; the donor's branch set is not copied. `desktop/src/bindings/app_settings.rs` and `sound_modes.rs` publish displayed values instead of protocol codes.                                                                                                                                                                                    |
| Diagnostics page (#320)                                                     | `desktop/ui/pages/diagnostics.slint`, `types.slint`, `app.slint`, `shell.slint`, `pages/settings.slint`        | The donor's diagnostics page is the reference for the Device → Capture → Review → Done step flow, the probe rows with typed statuses and the archive review; no donor file is copied. The OpenSCL4 page is its own markup, copy and backend over the adapted primitives, the message catalog's probe-status branches and the core's read-only probes and export (`#333`). The sidebar and Settings open the same page. #675 aligns the results with the shared heading.                                                                                                                                       |
| Overview hero, quick toggles, grids and the home-screen editor (#321, #322) | `desktop/ui/pages/overview.slint`, `desktop/src/overview.rs`, `desktop/src/overview_layout.rs`                 | This project's own work: the hero keeps the identity and the batteries, the quick toggles are their own landmark panel with bounded cells, and the quick-toggle and shortcut grids derive their column count from the available width and the content scale. The home-screen editor lists the blocks the backend fills; the stored `overviewLayout`/`quickToggles` format is unchanged. No donor file is copied; the donor's overview page informed the block-and-shortcut vocabulary only.                                                                                                                   |
| My devices card grid (#342)                                                 | `desktop/ui/pages/devices.slint`                                                                               | The donor's card grid keeps its cell height proportional to the content scale (`360px * Theme.content-scale`; the donor's own acceptance fix `25717bb`), so two-line names and the connected action stay inside the card at every content scale; the port had kept a fixed 340 px cell. The card also publishes a `region` landmark named after the device — this window's own addition, so its identity, state and action are one section in the accessibility tree. The count-based empty state, single row, record-only grid and focus after removal are local changes (#676).                             |
| Contract documents and the agent skill (#323)                               | `desktop/ui/UI_KIT.md`, `desktop/ui/GUIDE.md`, this file, `.agents/skills/use-openscl4-ui-kit/SKILL.md`        | Adapted from the donor's `desktop/ui/UI_KIT.md`, `desktop/ui/GUIDE.md`, `desktop/ui/SOURCE.md` and `.agents/skills/use-soundcore-ui-kit/SKILL.md` at the same revision. The OpenSCL4 documents are rewritten for this window: the donor-only pages, tools, 150 % scale, `.scratch` preview harness, `tools/ui-capture` and donor translation documents are removed; the OpenSCL4 diagnostics page, message catalog, localization rules, overview grids, evidence workflow and access checks are added. The skill was renamed for this repository while its order of work and verification rules were adapted. |
| Breadcrumb centring (#343)                                                  | `desktop/ui/shell.slint`                                                                                       | The donor's later commit `08a3d1b0a263ee9a80845ad4a238f4e7cd3554ab` ("Lay out the breadcrumb and setting rows in flow"): `PageHeading`'s breadcrumb is a managed `HorizontalLayout` with `cross-axis-alignment: center`, and the chevron loses its manual `y`, so the device name, the arrow and the section name are centred by the layout at every content scale. OpenSCL4's heading takes that rule for its breadcrumb only; its title, slogan, description and action column stay this window's own, and the same donor commit's setting-row and Diagnostics changes are not part of this adaptation.     |
| Tray footer button options (#441)                                           | `desktop/ui/components/basics.slint`                                                                           | OpenSCL4's own additive `Button` properties `quiet` (a muted foreground for a secondary action) and `text-weight` (default 500) let the tray panel draw its accent Open action at 600 and the muted Quit action at 400. Every earlier consumer keeps the existing defaults; no donor text is copied for this.                                                                                                                                                                                                                                                                                                 |

The section header and ordering of system actions, settings and explanations (#671) are local to
OpenSCL4. `components/section_header.slint` extracts the identity from `pages/sections.slint` and
uses the existing `Row` and `Stack` primitives. The Controls layout (#678) keeps the side selection
in this header and separates common actions from assignments using the existing panel kinds. The named `CopyValue` action and the case reading groups
(#679, #680) are OpenSCL4 additions using the same primitives, `IconButton` and the existing keyboard focus ring.
The responsive OS links and source actions bound to stable ordinals (#681) are also local to OpenSCL4.

The monotonic page-width and single-instance responsive layouts (#621) in the shell, ScrollArea and page
components are OpenSCL4's own changes. They use Slint's runtime layout positions and direction; no further donor source was copied.
The two sidebar widths, compensating margins, compact tooltips and keyboard device switch (#672) are also
OpenSCL4's own additions to `app.slint` and `shell.slint`.
Settings (#677) uses OpenSCL4's own shortcut rows, responsive tray controls, selected palette check
and About strip in `pages/settings.slint`. The heading and checkbox label wrapping in
`components/basics.slint` is opt-in.

The Equalizer layout (#674) adapts OpenSCL4’s `Panel` and `DialogFrame` components to the approved desktop
prototype. The profile list and transfer controls share the same implementation across widths. The export
checklist reuses `ScrollFocus` in `CheckRow` to keep keyboard focus visible when the dialog resizes.

The combined Sound and effects and Comfort and power layouts and their block navigation (#682, #683) are OpenSCL4's own additions to
`pages/sections.slint` and `app.slint`. The mode and setting controls keep their existing sources.

About (#680) shares the Overview `BatteryTile` through `components/battery_tile.slint`
and uses the section `SectionHeader` for identification.
The firmware panel combines OpenSCL4’s `PanelHeading`, `SettingRowView` and `CopyValue`
with component versions published from the confirmed session.

## What did not cross

- The donor's Rust controller and its model/wiring, its session rules, its demo device and its own `overview.rs`.
  The OpenSCL4 modular core and its session bindings are this project's own.
- The donor's separate window and its components (`device_card.slint`, `sound_mode.slint` and `equalizer.slint`).
- The donor's translations and `.po` documents. The window's static text is translated per language in
  `desktop/translations/`; the model-sourced catalogs maintain Russian first, and the wording is this project's
  own.
- The donor's preview and screenshot tooling (`.scratch/ui-preview`, `.scratch/make_ui_sheets.py`,
  `tools/ui-capture/`). The window's checks are the headless accessibility tests, the translation test and
  `scripts/desktop-app-check.ps1`.
- The donor's documentation of its own device-specific pages, its 150 % content scale option, its diagnostics
  backend and its future Android mapping. None of those claims are made for this window.

## Current limitations of the transfer

- The content scale choices are 100 %, 110 % and 125 %; 150 % was never added here.
- The donor's accessibility rule is applied to the state a control draws: a control without a declared state is not
  given a new one by the transfer. The disabled state is declared where it is drawn: `Button`, the `Segmented`
  options and `RangeSlider` bind `accessible-enabled` (#345), as `Chip`, `Toggle` and `Select` already did; a
  pointer-only control such as `IconButton`, `TextLink` or `CheckRow` has no `enabled` property and declares no
  disabled state.
- Some vendored controls still carry their original fixed geometry; the semantic tokens are the contract for new
  and touched layouts, and `Theme.content-scale` is applied once through them.
- A setting's read-only reason is translated by the shared library (`lib/i18n/`), not by the desktop catalogs.
- The donor's device-specific case/controls detail and its two-simultaneous-connection list remain outside this
  window's contract.

## Maintenance

When a donor file is adapted further, update the donor notice it carries in its header or comment, add the change to
[`docs/history/upstream.md`](../../docs/history/upstream.md) and to the table above. When the donor stops being the
reference for an area, record that here instead of deleting the history. When a document in this directory stops
describing the window, fix the document; the window is the source of truth for this record.
