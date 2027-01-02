# Desktop UI implementation guide

This is the practical procedure for changing the OpenSCL4 Slint window. `desktop/ui/UI_KIT.md` is the normative
component, token, state, responsive and translation contract; this file is the order of work and the checks.
`.agents/skills/use-openscl4-ui-kit/SKILL.md` is the same workflow written for an agent, and `desktop/ui/SOURCE.md`
records what came from the SoundcoreNext donor.

Read `UI_KIT.md` and `SOURCE.md` before editing a page, a shared component or a token, then read the whole component
you are changing.

## 1. Find the change

| If the change is…                                                   | Start in                                                                                                                 |
| ------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ |
| a colour, size or type value                                        | `desktop/ui/theme.slint` — a token change is a global visual change, so search its consumers first                       |
| a reusable control, layout primitive, text role or feedback element | `desktop/ui/components/basics.slint`                                                                                     |
| a setting row, a settings panel or a segmented choice               | `desktop/ui/components/settings.slint`                                                                                   |
| a drop-down, a slider or a sound-mode panel                         | `desktop/ui/components/select.slint`, `range_slider.slint`, `modes.slint`                                                |
| a page's composition                                                | `desktop/ui/pages/*.slint`; a page's own dialogs stay beside that page                                                   |
| the sidebar, the page heading or the status bar                     | `desktop/ui/shell.slint`                                                                                                 |
| the route, the error banner, the toast or a dialog overlay          | `desktop/ui/app.slint`                                                                                                   |
| what a page shows or what it can ask for                            | the Rust model and wiring (`desktop/src/model/`, `desktop/src/app/`, `desktop/src/bindings/`) — the view only renders it |
| a phrase the model sends                                            | `desktop/ui/messages.slint` and `desktop/src/messages.rs`                                                                |
| a name or value the device supplies                                 | `desktop/ui/components/localized.slint`                                                                                  |
| a page title, slogan or shared word                                 | `desktop/ui/strings.slint`                                                                                               |
| a user-visible sentence the window writes itself                    | the page or component, as a `@tr` source                                                                                 |

Reference consumers: **Overview** for configurable content, grids and quick toggles; **Diagnostics** for a step flow,
progress, status and a review; **Settings** for shortcuts above desktop controls and a full-width About strip;
**My devices** for a model-driven layout.
Count the records in `AppState.devices`, including a virtual entry when present. Use the empty state for zero, a compact
row for one and a grid for two or more. Keep Add outside the grid. Check the real component with
`cargo test --locked -p openscl4-desktop --lib device_cards`.

Use **Sound and effects** as the reference for a shared menu item with separate Overview targets.
Exercise each supported target in the minimum window. Check that the corresponding control is visible.

## 2. Add or change a shared component

1. Search `components/` and `pages/` for an existing equivalent. Reuse it when only the content or the surrounding
   layout differs.
2. If the pattern is genuinely shared, add one component to `basics.slint` (or the owning shared component file)
   with a small semantic API. Prefer `compact`, `wide` or an explicit kind over a page-name switch.
3. Use `Theme.space-*`, `radius-*`, `control-height-*`, `icon-*` and `font-*`. These lengths already include
   `Theme.content-scale`; never multiply one by the scale again.
4. Define the states the control draws: default, hover, focus, selected, disabled and result. Interactive controls
   need pointer and keyboard activation and an accessible name; declare the state that is drawn with the matching
   accessibility property (`accessible-enabled`, `accessible-checkable` before `accessible-checked`,
   `accessible-value`). A display (`StatusIcon`, `MetricTile`, `ProfileCurve`) must not be announced as a button.
5. Put user-visible copy behind `@tr`. A sentence the model composes is a `UiMessage` key resolved by `Messages.text`;
   the model carries no English sentence. A sentence that quotes a translatable word passes that word's key as an
   argument (`subject.*`, a shared setting id, `reason.*`) instead of the word.
6. Replace existing local copies only after the shared component supports their actual behaviour; do not change a
   callback, a device write or a device rule as a side effect.
7. Update the component or state rows in `UI_KIT.md` and, for a material change to an adapted file, its entry in
   `SOURCE.md`.

Example of the shared input field:

```slint
import { AppState, Actions, ProfileSaveState } from "../types.slint";
import { TextField } from "../components/basics.slint";

name := TextField {
    label: @tr("Profile name");
    placeholder: @tr("My sound");
    edited => { AppState.eq-save-state = ProfileSaveState.editing; }
    accepted => { Actions.save-equalizer-profile(name.text, AppState.eq-save-state == ProfileSaveState.confirm-replace); }
}
```

Use `text <=> model` only when the model itself is intentionally two-way. For a dialog-local name, pass
`name.text` to the action, as above.

## 3. Add or change a page or dialog

1. Define the page in the `Page` enum (`desktop/ui/types.slint`), give it its title, slogan, description, icon and
   section in `strings.slint`, and route it in `app.slint`. Do not create a parallel navigation system.
   To combine existing pages, keep their original targets in `view::page_of` and the Overview blocks. Enable the
   pair in `view::SECTIONS` only with its complete screen. Use `AppState.page` for the owning page and
   `AppState.page-target` to reveal the requested block after navigation. Test each target alone and together,
   including a model without either target. In `ComfortSection` the power target follows the comfort and volume
   rows at narrow widths. Test that the shortcut reveals it and the final control keeps focus when resizing.
2. Add only state the backend can really publish. A control the model has no data for stays absent rather than
   becoming a decorative one; a disabled row needs a reason from state, not an invented explanation.
3. Compose with `Panel`, `PanelHeading`, `BodyText`, `CaptionText`, `Button`, `Chip`, `Banner`, `Note`, `Tag`,
   `StatusIcon`, `ProgressBar` and `ScrollArea` before introducing a page-local primitive.
4. Put page copy behind `@tr`. A sentence the controller composes arrives as a `UiMessage` and is rendered with
   `Messages.text`; never put an English sentence in a Rust model field.
5. Use `DialogFrame` from `components/dialog.slint`. Place a growing list in `DialogBody` and keep its
   `DialogActions` outside the scroll area. Check all actions and the last row at the minimum window size.
6. Wire the callback in Rust and add tests for the accepted, rejected, cancelled, stale-result and disconnected
   paths that exist. A page never writes the device itself.
7. Add or extend a headless component/accessibility test when the change defines a new accessibility binding or a
   layout invariant, and drive the page in the UI Automation scenario when it is a user-visible screen.

### Choose the order of a device section

Use the order in `pages/sections.slint` for the one-column reading and Tab sequence.
For example, Controls puts the selected earbud and its `Segmented` choice in a single
`SectionHeader` above the settings. About groups the confirmed `BatteryTile` readings from Overview beside the identity.
Pass the image and caption from the page. Put each extra group inside the header as a
child so it can wrap as a unit. Omit the entire header when there is nothing to show.
For case readings, keep each label and its confirmed value in the same `SettingRow`.
Pass them to `CopyValue` as `name` and `value`. The catalog owns units and precision.
Test missing readings as well as a reported zero and keep the settings stable when a value changes.

For copyable readings use `CopyValue` with a localized name. In About, verify a single firmware
version and a left/right/case set with matching left and right versions. Copy each value and the
combined sequence with the keyboard, then switch devices and check for stale readings.

On Connections, put the system links before `MainColumn` in one column and after it when
they sit to its right. Keep the data fields mounted and restore the active link if it moves.
Explanations follow the settings. Check both sides of the wrap threshold and Tab to the
last action at 800×600. Then remove the optional group and check the remaining width.

## 4. Change layout, alignment, adaptivity or a token

- Change a token only after searching every consumer: it is a global change.
- Keep the row's divider in normal flow with its content and take the row's height from that content
  (`SettingRowView` is the reference). A wrapped label, description or reason then grows the row instead of running
  over the next divider.
- In a managed layout, use `alignment`/`cross-axis-alignment` instead of assigning a child's `x`/`y`; the layout
  overrides manual coordinates.
- A keyboard focus ring is sized by the control it indicates, not by a group that contains it: take its width and
  height from the control's own cell, never from the component root. The `Segmented` ring wraps the focused option
  (#354), so Tab moves it from option to option; a ring that spans the whole row is the regression this rule
  prevents.
- Give grid children explicit cell dimensions and derive the column count from the available width. Long labels
  elide or wrap inside the cell; a label shrinks before an action does.
- Keep wide and narrow branches on the same domain model: a responsive branch changes the arrangement, not what the
  device supports.
- Use `ScrollArea` for content that can overflow and bind the content width to `visible-width`. A dialog list owns
  its own overflow; a page, its panels and its aside do not — they take their height from their content, and the
  window's own scroll owns the page's overflow. Never size a second `ScrollArea` by the preferred height of the same
  content it holds: the layout settles a line short and clips the last line of the last card (#355).
- Check the change at the minimum window (800×600), the default window (1280×820), both themes and the
  100/110/125 % content scales, in the longest translation you can produce (Russian is maintained here).

## 5. Add or change translatable text

1. Static text: write `@tr("Source sentence")` and add the same source to every
   `desktop/translations/<language>/LC_MESSAGES/openscl4-desktop.po`. Missing or empty translations fail the test.
2. Model-sourced text: add a constant and constructor in `desktop/src/messages.rs`, a matching branch with its
   English source in `desktop/ui/messages.slint`, and the source's Russian translation to the `.po` documents. The
   other languages fall back to the English source until the catalogs reach parity.
3. Device-supplied labels and option values: add the branch to `desktop/ui/components/localized.slint` and the
   Russian translation. The model must publish displayed values and stable ids; the window does not translate a
   protocol code.
4. Keep placeholders, line breaks, plural forms and operating-system names of the source in the translation. The
   test fails on a mismatch, on an unused translation and on a duplicate identifier.

```sh
cargo test --locked -p openscl4-desktop --test translations
```

### The compact Windows tray panel (#441)

`desktop/ui/tray_panel.slint` is a root component, not a page: it imports `Theme`, `Icons`, `Strings` and the shared
controls, never references `AppState`/`Actions` itself (the shared components import `types.slint` transitively),
and exposes the tray view contract (`TrayPanelConnection`,
`TrayPanelBattery`, `TrayPanelMode`, `TrayPanelPreset` and the `TrayPanel` properties and callbacks listed in
`UI_KIT.md`). `build.rs` compiles it as its own Slint unit with the same bundled translations; `tray_panel_ui` in
`desktop/src/lib.rs` re-exports `TrayPanel`, its types, `Theme` and `PaletteChoice`. The root file also exports
`Theme`/`PaletteChoice`, so a host window can set the unit's `Theme.dark`, `Theme.palette` and
`Theme.content-scale`. When the component is placed in a `Window` (as #445 does), that window keeps the application's
`default-font-family: "Onest"` and `default-font-size: Theme.font-body`, so the shared `Button` and `Banner` text
uses the same family as the panel's own text.

`available-height` (default `0px`) is the height budget for the W2 work-area placement: `0` keeps the natural height
of the present sections, a positive value caps the panel and scrolls its whole content in an 8 px bar at the right
edge. The bar overlays the right edge (`bar-overlay`) without a gutter and is inset by `Theme.radius-control`; the
root `clip: true` follows the same 12 px control radius as the sound-mode tiles. The 16 px side paddings and the
full-width divider stay the mockup's, and the footer actions use that same side padding so Quit stays clear of the
rounded edge and its focus ring. A transparent overlay `Rectangle` after the `ScrollArea` draws the 1 px
`Theme.line` outline in both themes. The device card draws its batteries as compact `TrayBatteryTile`s (the main
window's `BatteryTile` surface, metric value and 3 px progress bar), each pinned to
`max(68 px × scale, content.preferred-height)`: a plain `HorizontalLayout` at ≤100 % content scale keeps the 68 px
row compact, while above 100 % a `FlexboxLayout` wraps long translations; the identity row has an
`80 px × scale` minimum height so it is not squeezed. The optional tray Airplane Mode switch is applied by W7's
shared `apply_airplane_mode_visibility` view helper to the Windows panel and tray menu.
Linux publishes no optional menu sections or composition switches and leaves saved values intact.
A pending hidden AirplaneMode stays in `pending-mode` and busy until its accepted command settles
by its original stamp/key; legacy retries do not confuse a successful confirmation with a failure. A focused
control, including the shared Button's outward 3 px ring, is scrolled into view by the
shared `ScrollArea`/`Flickable` when Tab reaches it. W7 passes the available height; W3 does not choose a work area
itself.

The panel's actions are only callbacks — `choose-mode(string key)`, `apply-stored-quick-preset(string key)`, `connect()`,
`retry()`, `open()` and `quit()`; it never opens a session, a transport or a command. The test seam is the compiled
component:

W7 (#445) adds the additive preset-detail properties (`preset-confirmed`, `preset-unconfirmed`, `preset-stop`,
`preset-unavailable-reason`, `preset-skipped`) and the frameless `TrayPanelWindow` wrapper in
`desktop/ui/tray_panel_window.slint`, compiled as its own unit because a Slint unit exporting a Window only
generates code for its window components. The wrapper forwards the panel's properties and callbacks, sets the
application font, and exposes `panel-width` / `panel-height` for W2. Its window unit has its own `Theme` and
`PaletteChoice` globals; the shared host (`desktop/src/app/tray_panel_host.rs`) sets them from the resolved
presentation and passes only `TrayPanelView::preset_notice()` fields when a preset result owns the notice. The
component tests for that detail are in `desktop/tests/tray_panel.rs`; the host mapping/placement tests are in
`tray_panel_host.rs`.

- `cargo test --locked -p openscl4-desktop --test tray_panel` — the headless accessibility suite through
  `i-slint-backend-testing`: identity, art, battery states, connection states, enabled/disabled and pending states,
  keys passed to callbacks, pending on selected/applied tiles, long lists, bounded-height scrolling through Tab,
  empty-space rules, notices, language/theme/110/125 % content scale, the 15-locale translation checks and Tab order
  with the visible focus ring.
- `cargo test --locked -p openscl4-desktop --test tray_panel_visual` — a software-rendered probe
  (`MinimalSoftwareWindow`) that counts the light, dark, sage, 110 % and 125 % token colours, including the pending
  ink on a confirmed primary tile, that the panel actually draws.

Its static sources — W3's five (“Quick controls”, “Reconnecting…”, “Unknown”, “Waiting for confirmation” and “The
command did not complete. Try again.”), the sound-mode notice sources for a refusal before transmitting a write frame
and an unconfirmed change (“The change was rejected. The device kept its previous value.” and “The device did not confirm
the change. Its current value is unknown.”) and W7's preset-detail lines (the availability, neutral
not-confirmed, stopped-before-send and unconfirmed-after-send sentences, the fieldless NotConfirmed/Interrupted
reasons and the confirmed/skipped notes) — are translated in every language document like the window's text. Notice
values 3 and 4 are these sound-mode outcomes; 1 remains the generic command failure and 2 the partial preset. The
unconfirmed wording deliberately names only the missing confirmation: `tone_of_outcome` also returns it for
`Disconnected` and session errors that can arrive before a frame is sent, while the refusal wording is used only
for `RejectedBeforeWrite`, `QueueTimeout` and a synchronous `DispatchError`. The [UIA archive](../../docs/evidence/screenshots.md)
contains the `441-*.png` series for [the tray panel report](https://github.com/SckraT/OpenSCL4/blob/8deca0437a59418d61a0ba61cec79b4a14c41895/docs/evidence/441-tray-panel.txt).

## 6. Verify

From the repository root, on the changed tree:

```sh
cargo fmt --all --check
cargo test --locked -p openscl4-desktop
cargo clippy --locked -p openscl4-desktop --all-targets -- -D warnings
```

Add `-p openscl4-lib` to the test and clippy commands when shared client behaviour changed (ADR-0001), and run the
repository checks for scripts and documentation when those changed:

```sh
python3 -m unittest discover -s scripts/tests -v
just format-check
```

`cargo test -p openscl4-desktop` covers the first three seams below. The window has four verification seams, and a
UI change is not done while one of them fails or is unaccounted for:

1. **Unit tests** of the model and wiring: a state the page draws comes from the model, and an action a backend does
   not implement stays hidden.
2. **Headless accessibility tests** (`desktop/src/accessibility.rs`): they read the real components' accessibility
   properties through the testing backend — a label on the shared field, the checked state of a segmented choice and
   a drop-down row, the slider's set-value bounds and step, a settings row that grows with its content, and the
   segmented choice's focus ring, which the test drives with Tab and measures against the focused option at every
   content scale. A screenshot cannot prove a missing binding.
3. **Translation completeness** (`desktop/tests/translations.rs`): every `@tr` source in each language its file
   requires, every model key with a branch and a non-empty Russian translation, no unused entry, matching
   placeholders, line breaks, plural forms and operating-system names.
4. **UI Automation scenario** (`scripts/desktop-app-check.ps1`): drives the real window over the modular backend in
   English and Russian. It starts the app with an isolated configuration, connects the virtual devices, drives
   pages, the settings document, the home-screen editor, the diagnostics flow and the tray, reads states through
   the accessibility tree and writes a check log plus UIA tree dumps and screenshots.

```powershell
pwsh scripts/desktop-app-check.ps1 -Language en -EvidenceSet <issue-number> -ExePath <debug>/openscl4.exe
pwsh scripts/desktop-app-check.ps1 -Language ru -EvidenceSet <issue-number> -ExePath <debug>/openscl4.exe
```

The script starts `AppWindow` without arguments, checks the accessibility tree and follows the SOUND and
DEVICE sidebar groups to **Sound and effects** and **Quick presets**. Run the same script with `-WindowLayout`
for layout checks, `-SettingsOnly` for preferences, `-FocusOnly` for keyboard navigation or `-TrayOnly` for
close and reopen.

Both Windows scenarios create an isolated configuration directory for the debug virtual opener. A manual launch
with `OPENSCL4_TEST_OPENER` also requires `OPENSCL4_CONFIG_DIR` to point to a dedicated existing directory
under the system temporary directory. The regular OpenSCL4 configuration directory is excluded. Fixture records
are inserted after the profile import and catalog load succeed, and their addresses never replace existing records.

5. **Windows tray panel acceptance** (`scripts/tray-panel-check.ps1`): drives the real notification-area icon with
   Win32 mouse input, reads the panel through UI Automation and its native right-click menu through the `#32768`
   popup's Win32 menu (the popup exposes no UIA menu items on Windows), and checks the first-show size, modes,
   presets, Open, Quit, repeated click, Escape, outside click, second launch and the session log.
   Use `-Device A3954|A3062|A3949`, `-Language en|ru`, `-Theme light|dark` and `-ContentScale 100|110|125`.
   Choose Quit from the panel or menu with `-EndWith panel|menu`. The script starts the debug executable
   without arguments. `-TestOpener virtual` is the default responder.
   `-Device A3949 -TestOpener virtual-one-earbud` uses the debug `VirtualA3949OneEarbud` responder.
   The main window shows `1 earbud`, the left battery and a dash for
   the missing right earbud with the unavailable-equalizer/LDAC note, while the panel shows `Left: 100 %` and
   `Right: Unknown`; it is never selected by a release build. `-Scenario fault -TestOpener virtual-fault` runs the
   focused A3954 link-loss/recovery acceptance. The script creates an isolated directory for
   `OPENSCL4_TEST_FAULT_DIR` under the system temp directory or an explicit `-FaultDir` parent.
   The debug responder consumes `drop` to break the link and deny new connections. It consumes `recover`
   to allow another attempt. The two scripts read the `event` field of `openscl4_desktop::session` log records.
   The fault scenario requires `opened`, `lost`, `recovered` and `closed` in that order. Recovery is recorded
   when a new state is confirmed, after the session has observed the loss.
   The scenario checks Reconnecting with disabled mode tiles, refuses a real click on the disabled Normal tile,
   checks the held recovery state opens no new session, then writes `recover` and checks the same session returns to
   Connected without replaying the refused command (the pre-fault slider stays 11 before an intentional post-recovery
   Normal click moves it to 6). A switch from A3954 to a saved A3062 or A3949 record must log
   `opened,closed,opened`. The panel and menu must clear the previous name and case battery. The scenario also
   checks Open, tray-item settings, mode-entry visibility and battery labels. It reads the host's window DPI,
   work area and taskbar. Report display scales and multiple-monitor layouts only when exercised on the host.

    The results directory contains `<issue>-tray-<device>-<endWith>[-one-earbud|-fault]-<language>-<theme>-{checks,uia}.txt`
    and `<issue>-tray-...png`. `scripts/tests/test_tray_panel_check.py` covers the geometry, menu, accessibility
    tree, session log, quit outcome and evidence scrubbing.

**Evidence.** Regenerate the UIA set on the merged tree when the window or scenario changes. Each run gets
its own `.local/uia/<run>` unless you specify `-OutDir`. Use `-EvidenceSet` for the log and screenshot names.
Keep the PNGs in the run artifact. The UIA log names the screenshots and masks local paths. Save the scrubbed
`<issue>-app-check-<language>-{checks,uia}.txt` logs and `<issue>-gate-windows.txt` with commands and exits in
`docs/evidence/`. Record artifact access, expiry and any permanent examples in the report as described in the
[UIA archive](../../docs/evidence/screenshots.md#new-runs).

**Real-device acceptance is separate.** UIA over a virtual device, a screenshot and a software renderer cannot prove
that a real device applies a write, reconnects after a link loss, or reports a state; report those items separately
and only after a run on a paired device.

## 7. Windows release checklist

Automated:

- [ ] Formatting, check and Clippy pass without new UI warnings.
- [ ] Desktop tests pass (model, headless accessibility, translations, entrypoints); the library tests pass when a
      shared rule changed.
- [ ] UI Automation passes in English and in Russian for every page and dialog the change touches.
- [ ] No page content is clipped horizontally at 100/110/125 % and at the minimum window size; primary actions stay
      reachable by scrolling and keyboard.
- [ ] Selected and checked state (and any declared disabled state) is read from the accessibility tree, not only
      screenshotted.
- [ ] `UI_KIT.md`, `GUIDE.md` or `SOURCE.md` reflect a material contract change.
- [ ] No device capability, value or success state is inferred from demo or virtual data.

Real device, reported separately:

- [ ] Add, connect, disconnect, reconnect and retry.
- [ ] Every changed setting writes and re-reads the device state; a failure keeps the confirmed value on screen.
- [ ] Tray Open/Quit and close-to-tray behaviour, and the saved window presentation across a restart.
- [ ] Keyboard-only navigation, accessible names and the 100/110/125 % content scales on Windows.
- [ ] A diagnostics capture and archive with no serial number or Bluetooth address.

## 8. Boundaries

- Behaviour and shared rules stay in `lib` and Rust (`ADR-0001`); the page renders state and callbacks.
- No third-party UI framework and no page-local copy of a shared control.
- No new navigation system, dialog shell or theme: extend the existing shell, `DialogFrame` and `Theme`.
- Keep inherited files' attribution: the donor revision, licence and copyright are recorded in
  `docs/history/upstream.md` and `SOURCE.md`, which list the files that carry the donor notice in their header or
  origin section. A header is not universal: only files with adapted donor code or text carry one, and a page or
  component that is this window's own work carries none.

## Origin

Adapted from SoundcoreNext `v2.0.0` (`desktop/ui/GUIDE.md`,
`c1bf3e6881d2806972bf1fbe7f52fd5589997462`), GPL-3.0-or-later, Copyright (C) 2026 Soundcore research contributors.
The procedure was rewritten for this window; `desktop/ui/SOURCE.md` and `docs/history/upstream.md` record the donor
and what did not cross.
