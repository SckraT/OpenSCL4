# OpenSCL4 desktop UI kit

This is the normative contract for the Slint window in `desktop/ui/`: its tokens, shared components, control
states, responsive rules and translation sources. It describes the window as this revision draws it; it is not a
target design. If a page is not in [Screens](#7-screens), it is not in the window.

- `desktop/ui/GUIDE.md` — how to make a change against this contract.
- `desktop/ui/SOURCE.md` — what was adapted from the SoundcoreNext donor, what was not, and under which licence.
- `.agents/skills/use-openscl4-ui-kit/SKILL.md` — the agent workflow for a UI change.

The window is one application for Windows and Linux. Behaviour is not defined here: setting availability, grouping, battery interpretation, sound-mode scales,
equalizer validation, presets and quick-toggle rules live in `lib/src/client/` and are consumed by both clients
(ADR-0001). The window renders that state; it does not recompute it.

## 1. Layers

| Layer              | File                                                                             | Holds                                                                                                                                                                              |
| ------------------ | -------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Theme              | `theme.slint`                                                                    | colour palette, `content-scale`, dimensional and type tokens                                                                                                                       |
| Layout rules       | `layout_rules.slint`                                                             | `GridRules`, `ControlRowRules`, `ToastRules`: the pure column, grid, control-row and toast arithmetic every page reads                                                             |
| Primitives         | `components/basics.slint`                                                        | composition, type, input, controls, feedback and structure primitives                                                                                                              |
| Shared controls    | `components/settings.slint`, `select.slint`, `range_slider.slint`, `modes.slint` | setting rows and panels, segmented choice, drop-down, slider, sound-mode tiles/scale                                                                                               |
| Overflow           | `components/scrollarea.slint`                                                    | the window's scroll container and its bar                                                                                                                                          |
| Runtime labels     | `components/localized.slint`                                                     | `LocalizedText`: device-supplied setting names, option values, mode names                                                                                                          |
| Runtime sentences  | `messages.slint`                                                                 | `Messages.text(UiMessage)` and `MessageParts`, the phrase catalog                                                                                                                  |
| Window model       | `types.slint`                                                                    | `UiMessage`, `Page`, row/panel/block structures, `AppState`, `Actions`; no device logic                                                                                            |
| Window words       | `strings.slint`                                                                  | page titles, slogans, descriptions, sections, icons and shared words                                                                                                               |
| Tray panel         | `tray_panel.slint`                                                               | `TrayPanel`: the compact Windows panel root component, its view structures and its own `TrayPanelText` words; compiled as a Slint unit of its own, with no `AppState` or `Actions` |
| Shell              | `shell.slint`                                                                    | sidebar, page heading, status bar                                                                                                                                                  |
| Dialogs            | `components/dialog.slint`                                                        | `DialogFrame`, `DialogBody`, `DialogActions`, `DialogItemFocus` and `ConfirmDialog`                                                                                                |
| Pages and dialogs  | `pages/*.slint`                                                                  | page and dialog composition                                                                                                                                                        |
| Application window | `app.slint`                                                                      | `AppWindow`: the shell, routes, banners, toast and dialog overlays                                                                                                                 |
| Behaviour          | `../src/model/`, `../src/app/`, `../src/bindings/`                               | what the window shows and what it can ask for (Rust)                                                                                                                               |

`../src/messages.rs` holds the typed keys and constructors for the phrases the model sends; `../src/presentation.rs`
applies the saved theme, accent, content scale and card order to the window.

## 2. Tokens

`Theme` is the one source of colour, size and type. Every dimensional token is a Slint length that already includes
`Theme.content-scale`, so a page must not multiply a token by the scale a second time.

| Role     | Tokens                                                                                                               | 100 % value                       |
| -------- | -------------------------------------------------------------------------------------------------------------------- | --------------------------------- |
| Spacing  | `space-1` … `space-8`                                                                                                | 4, 8, 12, 16, 20, 24, 28, 32 px   |
| Shape    | `radius-small`, `radius-chip`, `radius-control`, `radius-card`, `radius-panel`                                       | 8, 10, 12, 17, 24 px              |
| Controls | `control-height`, `control-height-compact`                                                                           | 37, 31 px                         |
| Icons    | `icon-small`, `icon-medium`, `icon-large`                                                                            | 16, 20, 26 px                     |
| Type     | `font-caption`, `font-small`, `font-body`, `font-section`, `font-title`, `font-device`, `font-metric`, `font-slogan` | 11, 12, 13, 15, 17, 24, 20, 30 px |

Colour tokens:

| Role             | Tokens                                                                                                                                                   |
| ---------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Neutral surfaces | `bg` (window), `chrome` (sidebar, status bar), `surface` (panels), `low` (input surface), `container` (dividers, inactive fills), `high` (hovered tiles) |
| Text             | `text`, `muted`                                                                                                                                          |
| Lines            | `line`                                                                                                                                                   |
| Accent           | `primary`, `on-primary`, `primary-container`, `on-primary-container` — chosen by `PaletteChoice`: `purple`, `sage`, `rose`                               |
| Fixed cards      | `sage` / `on-sage`, `pink` / `on-pink`                                                                                                                   |
| Results          | `green` (success), `error`                                                                                                                               |
| Interaction      | `hover`, `scrim` (dialog veil)                                                                                                                           |

Rules:

- Every coloured foreground uses the matching `on-*` token; the palette changes the accent family only, while the
  sage and pink cards keep their colours.
- Onest is the UI family (`fonts/onest.ttf`, OFL text beside it). Consolas is reserved for commands, file names and
  other literal identifiers and is reached only through `CodeText`.
- Some vendored controls still carry their original fixed geometry (for example the `Button` paddings, the 32×32
  `IconButton`, the 39×23 `Toggle`, the chip paddings). The tokens are the contract for new code and for a layout
  that is being changed; a token change is a global visual change, so search every consumer first.
- `desktop/src/presentation.rs` pins the 100 % value of every token and the single multiplication; a token change
  belongs with that test.

## 3. Components

### Composition and type

| Component      | Responsibility                                        | Properties                                                      |
| -------------- | ----------------------------------------------------- | --------------------------------------------------------------- |
| `Stack`, `Row` | vertical/horizontal rhythm                            | `gap` (`Theme.space-3` by default)                              |
| `Spacer`       | deliberate empty vertical space                       | `size`                                                          |
| `BodyText`     | wrapping body copy                                    | `secondary`                                                     |
| `CaptionText`  | wrapping supporting copy                              | `secondary` (true by default)                                   |
| `CodeText`     | elided literal text in Consolas                       | `secondary`                                                     |
| `Icon`         | a tinted line icon at the medium icon size            | `source`, `tint`                                                |
| `TextField`    | single-line input with the app surface and focus ring | `text`, `placeholder`, `label`, `enabled`, `edited`, `accepted` |

### Controls

| Component     | Responsibility                                                                           | Properties                                                                                                                       |
| ------------- | ---------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------- |
| `Button`      | one action, pointer and keyboard; `quiet` switches the foreground to `Theme.muted`       | `text`, `icon`, `has-icon`, `kind`: `normal`, `primary`, `soft`, `ghost`, `danger`; `enabled`, `quiet`, `text-weight`; `clicked` |
| `IconButton`  | icon-only action                                                                         | `icon`, `label`, `tint`; `clicked`                                                                                               |
| `CopyValue`   | named copy action for a confirmed reading                                                | `name`, `value`, `tint`                                                                                                          |
| `TextLink`    | inline navigation action                                                                 | `text`, `chevron`; `clicked`                                                                                                     |
| `Chip`        | compact selection or immediate action                                                    | `text`, `selected`, `icon`, `has-icon`, `enabled`, `on-card`; `clicked`                                                          |
| `Toggle`      | one boolean setting                                                                      | `checked`, `enabled`, `label`, `viewport-height`; `toggled(bool)`                                                                |
| `CheckRow`    | one checked row in a list                                                                | `text`, `checked`, `wrap-label`, `viewport-height`; `toggled(bool)`                                                              |
| `Segmented`   | a choice between options shown side by side; the focused option draws its own focus ring | `options`, `index`, `enabled`, `label`; `chosen(int)`                                                                            |
| `Select`      | a drop-down choice                                                                       | `model`, `current-index`, `enabled`, `label`; `selected(int)`                                                                    |
| `RangeSlider` | a value sent once, on release                                                            | `minimum`, `maximum`, `step`, `value`, `enabled`, `label`; `shown`; `committed(int)`                                             |

### Structure, feedback and status

| Component                                         | Responsibility                                                                                                                       | Properties                                                                                                     |
| ------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------- |
| `Panel`, `PanelHeading`                           | standard surface and section heading                                                                                                 | `inner-padding`; heading `text`/`icon`/`wrap-title` and output `title-inset`                                   |
| `Banner`                                          | page-level message with optional actions                                                                                             | `text`, `icon`, `error`; child actions                                                                         |
| `Note`                                            | explanatory note inside a panel                                                                                                      | `text`, `warm`                                                                                                 |
| `Tag`                                             | compact metadata                                                                                                                     | `text`, `tint`, `fill`                                                                                         |
| `Divider`                                         | a horizontal rule between rows                                                                                                       | —                                                                                                              |
| `StatusIcon`                                      | non-interactive operation state                                                                                                      | `status`: `neutral`, `pending`, `success`, `error`; `pending-text`                                             |
| `ProgressBar`                                     | clamped determinate progress                                                                                                         | `progress` 0…1, `thickness`                                                                                    |
| `MetricTile`                                      | one prominent value and a short label                                                                                                | `value`, `label`, `compact`                                                                                    |
| `ProfileCurve`                                    | a small equalizer curve drawn beside a profile name                                                                                  | `commands`                                                                                                     |
| `MenuItem`                                        | a row of a pop-up menu                                                                                                               | `text`, `icon`, `danger`; `clicked`                                                                            |
| `ScrollArea`                                      | the window's reachable overflow                                                                                                      | `visible-width`, `visible-height`, `content-width`, `content-height`, `content-y`, `bar-outset`, `bar-overlay` |
| `SettingRowView`                                  | one `SettingRow` in its control kind                                                                                                 | `setting`, `first`, `copyable`                                                                                 |
| `SettingsPanelView`                               | a panel of setting rows                                                                                                              | `data` (`SettingsPanel`)                                                                                       |
| `PageHeading`                                     | breadcrumb, title, slogan, description and the page's actions                                                                        | `page`; child action buttons                                                                                   |
| `BatteryTile`                                     | Overview and About render a localized caption, percentage and 3 px meter from the same confirmed reading                             | `battery`                                                                                                      |
| `FirmwarePanel`                                   | component versions in the order used by Overview, with individual and combined copy actions                                          | `AppState.firmware-parts`, `AppState.device-firmware`                                                          |
| `SectionHeader`                                   | optional identity and page-supplied controls or readings on a sage surface                                                           | `art`, `eyebrow`, `title`, `description`, child groups                                                         |
| `CaseReading` in `pages/sections.slint`           | labeled, confirmed value inside a `SectionHeader`, with decorative icon and `CopyValue`                                              | `reading: SettingRow`, `icon`                                                                                  |
| `DialogFrame`                                     | the modal card: veil, title, description, close, content                                                                             | `opened`, `title`, `description`, `scroll-description`, `dialog-width`; `close`                                |
| `ConfirmDialog`                                   | the destructive confirmation: 520 px card, title, description, Close, Cancel and the danger action                                   | `title`, `description`, `action-label`, `action-kind`, `action-icon`; `cancel`, `confirm`                      |
| `ModesPanel`, `ModeTiles`, `ModeScale`, `ModeRow` | sound mode as tiles or as the 1–11 scale, with the current mode's rows (a `select`, a `range` or a `toggle` from the shared catalog) | see `components/modes.slint`                                                                                   |
| `Sidebar`, `StatusBar`                            | the window's navigation column and connection status line                                                                            | `compact` on Sidebar controls the rail, page labels, group headings and device details                         |

The window globals are `Theme`, `Icons`, `Strings`, `LocalizedText`, `SettingText`, `PanelText`, `ModeText`,
`BlockText`, `DiagnosticsText`, `EqText`, `Messages`, `MessageParts`, `ConnectionActions`, `AppState` and `Actions`.
Rust uses `DeviceText` for the labels it builds (`action-name`, `case-language-name`, `source-label`).
A page asks for
behaviour through `Actions` and keeps dialog-local state in the `AppState` flags; it does not reach the device or the
files itself.

### Windows tray panel (#441)

`TrayPanel` in `desktop/ui/tray_panel.slint` is the compact Windows notification-area panel. It is a root component,
not an `AppWindow` page: it never references `AppState` or `Actions` (the shared components it uses import
`types.slint` transitively, which is expected); #445 places it in its own window. `build.rs` compiles it as its own
Slint unit (`tray_panel_ui`), which exports `TrayPanel`, the four view types, `Theme` and `PaletteChoice`, and bundles
the same 15 translation documents as the window. Its interface is the tray view contract agreed with the tray model:

| Interface                                                                               | Meaning                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| --------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `device-name: string`, `device-art: image`                                              | Safe, localized model name and the catalog illustration; the art is drawn only when it has a size.                                                                                                                                                                                                                                                                                                                                                    |
| `connection: TrayPanelConnection`                                                       | `no-device`, `connecting`, `ready`, `recovering`, `disconnected`, `failed`. Gives the status word and the dot; only `ready` lets the panel send a device action.                                                                                                                                                                                                                                                                                      |
| `batteries: [TrayPanelBattery]`, `show-battery: bool`                                   | `TrayPanelBattery { slot: int, percent: int, known: bool }`: slot 0 left, 1 right, 2 case, 3 whole device; `percent` is 0…100 only when `known`.                                                                                                                                                                                                                                                                                                      |
| `modes: [TrayPanelMode]`, `mode-index: int`, `pending-mode: string`, `show-modes: bool` | `TrayPanelMode { key, label, enabled }`. `mode-index` is the confirmed selection (`-1` unknown); `pending-mode` is the key waiting for confirmation.                                                                                                                                                                                                                                                                                                  |
| `presets: [TrayPanelPreset]`, `pending-preset: string`, `show-presets: bool`            | `TrayPanelPreset { key, name, state, enabled }`: state 0 not applied, 1 matches current settings, 2 applied last and still in effect.                                                                                                                                                                                                                                                                                                                 |
| `busy: bool`, `notice: int`                                                             | Busy disables the device actions; notice 0 none, 1 generic command failed (the command did not complete — it does not claim whether anything was applied), 2 partial preset, 3 sound-mode change rejected before transmitting a write frame (the device kept its previous value), 4 sound-mode change not confirmed (the current value is unknown; the wording does not claim a frame was sent). Values added later show the generic failure wording. |
| `preset-confirmed: string`, `preset-unconfirmed: string`                                | W7 additive detail of the saved-preset result that owns the shown notice: the confirmed fields joined in application order and the first unconfirmed field, each named by its localized setting label. Empty when a mode notice or no notice owns the slot.                                                                                                                                                                                           |
| `preset-stop: TrayPanelPresetStop`, `preset-unavailable-reason: string`                 | Why the owned preset result stopped: `none`, `not-confirmed`, `failed`, `unavailable`, `interrupted` or `interrupted-may-have-written`. `preset-unavailable-reason` carries the localized availability cause for `unavailable`.                                                                                                                                                                                                                       |
| `preset-skipped: int`                                                                   | How many enabled preset fields the application left out; a non-zero value keeps the existing “Settings not applied: {}.” note even after a success.                                                                                                                                                                                                                                                                                                   |
| `available-height: length`                                                              | `0px` keeps the natural height of the sections. A positive value caps the panel at that height and scrolls the whole content (header, devices, sections, notice, footer) inside an 8 px bar at the right edge.                                                                                                                                                                                                                                        |
| `can-connect: bool`, `can-retry: bool`                                                  | Whether the model offers Connect / Retry.                                                                                                                                                                                                                                                                                                                                                                                                             |
| `choose-mode(string)`, `apply-stored-quick-preset(string)`                              | The stable mode / preset key (never an index) of the chosen entry.                                                                                                                                                                                                                                                                                                                                                                                    |
| `connect()`, `retry()`, `open()`, `quit()`                                              | The connection, retry and footer actions; the session and transport stay in Rust.                                                                                                                                                                                                                                                                                                                                                                     |

The default size is `376px * Theme.content-scale` wide; with `available-height: 0px` the height is the natural height
of the sections present. A positive `available-height` — the height W7 takes from the W2 work-area placement — caps
the panel and scrolls the whole content inside a `ScrollArea`/`Flickable`. The panel root has `clip: true` with its
`Theme.radius-control` (12 px × scale, the same corner as the sound-mode tiles), so scrolled content and the bar stay
inside the rounded outline; the 8 px bar is an overlay (`bar-overlay`) at the right edge, inset by
`Theme.radius-control` so it stays in the straight part of that edge, and it reserves no gutter. The 16 px content
side paddings, card width and full-width footer divider are unchanged; the footer's two actions also use the 16 px
side padding, so Quit ends at least 16 logical px from the right edge and its focus ring never touches the rounded
corner. A transparent overlay `Rectangle` after the `ScrollArea` draws the 1 px `Theme.line` outline around the whole
rounded panel in both themes. Tab focus
scrolls the focused control — including the shared `Button`'s outward 3 px focus ring — into view, so the last
preset and the footer remain reachable. The W7 host does not change the panel's width: a confirmed placement whose
width W2 had to clamp is refused (the host hides the panel and opens the main window), because the panel has no
horizontal scroll and its right edge and footer would be cut off. Only confirmed height clamping maps to
`available-height`; the `Shown` return of a deferred show is only an estimate and never sets the cap, the first
confirmed `on_placement` sets or clears it, and a later reflow with `size_clamped = false` keeps the cap of the show
until the panel is hidden or shown again (preventing oscillation). A hidden wrapper on winit does not run its first
layout until the window becomes visible, so the height read at the first click can still be the stale minimum
(the W8 first-show finding). After the first confirmed placement the host rechecks the measured logical panel
height; when it differs from the placed size it sets the Slint window to the laid-out size, and W2's resize reflow
repositions the open panel and derives a work-area cap from the confirmed placement. It uses `Theme`
for colour, type, spacing, radius and the content scale. The host window keeps the application's
`default-font-family: "Onest"` and `default-font-size: Theme.font-body` for the shared `Button` and `Banner` text, as
`AppWindow` does.

- The device card is a region named by the model (or the connection word when the name is empty) and shows the
  illustration, name, status word with a coloured dot, a battery tile per available entry, and Connect/Retry when
  the model offers them. The tiles follow the main window's `BatteryTile`: `Theme.radius-control` corners,
  `Theme.surface.transparentize(32%)` background, a small caption in `Theme.on-primary-container`, a
  `Theme.font-metric` (20 px at 100 %, weight 600) value and a 3 px progress bar (2 px radius, track 86 % transparent,
  filled by `on-primary-container`). Below the identity row a plain `HorizontalLayout` at content scales up to
  100 % keeps one, two or three compact 92×68 logical px tiles in one row; above 100 % a `FlexboxLayout` wraps a
  longer translation to the next row without widening the 376 px panel. Each tile is pinned to
  `max(68 px × scale, content.preferred-height)` (not `min-height`), and the identity row keeps a
  `min-height: 80 px × scale` floor, because FlexboxLayout's own preferred height and the auto identity row otherwise
  leave the card with ~30–40 logical px of empty space after the tiles (or squeeze the identity row).
  Whole-device is captioned “Battery”, sides “Left”/“Right”, the case “Case”. A known 0 % draws an
  empty bar and reads “0 %”; `known: false` reads “Unknown” and has no fill. Every tile is role `text` with the full
  “<caption>: <value>” label (for example “Left: 97 %”, “Battery: 0 %”, “Right: Unknown”). A hidden or empty
  battery block leaves no row or gap. With no model name the card's title is the connection word.
- The optional **Airplane Mode** tray switch (Settings → Desktop and quick access, `trayItems.airplaneMode`,
  default on) controls both the Windows panel and the tray menu. Linux keeps the saved settings without
  publishing optional tray sections or composition switches. Turning it off
  removes the `AirplaneMode` mode key from the panel and menu, remaps the confirmed `mode-index` by key (to `-1` when
  the confirmed mode was the hidden one) and refuses a stale hidden-key request before admission. A pending hidden
  mode stays in `pending-mode` and keeps the view busy (every other action disabled) until its own accepted command
  reaches its typed completion; that completion clears the pending without a failure notice on success even while
  its tile is hidden, and the confirmed index is then `-1`. A snapshot alone does not clear the hidden pending
  selection. Other modes keep their keys, enabled flags and relative order, and the main Sound mode page is not
  changed.
- Modes and presets draw only the entries passed, at most three equal columns per row (a `FlexboxLayout` whose
  children have an explicit width and whose preset label has a definite width so its wrapped height is measured).
  Further entries wrap to another row; a long label wraps inside its cell instead of clipping or pushing the action.
  `show-modes` / `show-presets` false and an empty list both hide the whole section, its heading and its gap.
- A mode tile is checked only from `mode-index`; pending itself never sets `checked` (when `pending-mode` equals the
  confirmed `mode-index`, that confirmed tile stays checked and also announces waiting). `pending-mode` draws a 2 px
  border and a pending mark in the tile's own ink — `Theme.on-primary` on the filled selected tile, `Theme.text` on
  an ordinary tile — plus the accessible description “Waiting for confirmation”. A preset state 1 keeps an outlined accent tile
  (`primary-container` fill, 1 px primary outline) with a check and announces “Matches current settings”; state 2 is
  the filled primary selection and announces “Applied”. Both are checkable and checked because the confirmed
  settings match; state 0 is neither. A preset pill uses `Theme.radius-panel`. A pending key shows the pending mark
  and a 2 px ring in the tile's own ink (`on-primary` on an applied tile, `primary` on the other states) and its
  description becomes “Waiting for confirmation”. `enabled: false`, `busy` or a connection other than `ready` dims
  the control, leaves it out of the Tab chain and makes its accessible default action do nothing. Every action
  leaves through its callback.
- Connect is offered while `can-connect` is true for a link that is not establishing or ready; Retry while
  `can-retry` is true for those states. On a ready link a non-zero notice draws the error `Banner` with Retry when
  `can-retry` is true and not busy; the card does not duplicate that Retry. The footer (`Open OpenSCL4`, `Quit`)
  stays enabled while busy. It uses the ghost `Button`: `text-weight: 600` for the accent action and
  `quiet: true; text-weight: 400` (muted foreground) for the secondary Quit action, following the mockup's
  hierarchy. The footer uses the same 16 logical px side padding as the card content (with 12 px top/bottom), so
  Quit ends clear of the rounded edge and its focus ring stays inside the panel. There is no panel-local theme switch,
  no LDAC toggle, and no gaming, multipoint or ANC control.
- A sound-mode notice distinguishes what the session established: notice 3 (`ModeRejected`) says “The change was
  rejected. The device kept its previous value.” only for a refusal that ended before transmitting a write frame (an
  invalid or stale mode choice, a pre-submission refusal, `RejectedBeforeWrite`, `QueueTimeout`, or a synchronous
  `DispatchError`; a pre-read may already have sent read frames, but no write frame was sent); notice 4
  (`ModeUnconfirmed`) says “The device did not confirm the change. Its current value is unknown.” for the other
  failed typed completions of the request — an unconfirmed write, a read-back mismatch, a lost acknowledgement, a
  timeout, `Disconnected`, or a session end or read timeout before the write was attempted. It deliberately does not
  say the frame was sent: the typed result `Disconnected` and a session error may arrive before transmission as well
  as after it. Within the current connection generation, a snapshot leaves the pending selection alone,
  including a `Reconnecting` snapshot, a different confirmed mode or a list without the key. Only the request's
  own failed typed completion can produce `ModeUnconfirmed`. Notice 1 stays the
  generic command/preset failure (“The command did not complete. Try again.”) and notice 2 the partial preset.
  Neither notice changes the confirmed mode or sends a repeat; Retry is only the explicit action.
- The modular tray wait is held until that request's own typed result. Its identity is the admitted request/stamp
  and key plus the open-attempt epoch, connection generation, session command id and a local operation sequence;
  only a completion matching all of them settles it, and a late or stale completion of another target, attempt,
  generation, command, operation or value-identical request is ignored. A newer confirmed snapshot has priority over
  an outcome: a snapshot replaces the confirmed state, while a successful outcome applies its confirmed state only
  when its revision is newer than the shown snapshot, so an older outcome never overwrites a newer snapshot. The
  request's own success clears pending, notice and the retry key; its own failure clears pending, records the key for
  explicit Retry and shows the notice for its tone (`ModeUnconfirmed`, or `ModeRejected` for a refusal before a write
  frame). A pre-dispatch refusal (`fail_tray`, for example no session handle or a synchronous `DispatchError`) clears
  the matching pending and shows `ModeRejected` with the retry key. Switching device,
  starting another attempt or advancing to a new connection generation retires the old command, its notice,
  retry and remembered strengths. A late result from that connection has no effect on either surface.
  Once no pending selection exists, a newer confirmed snapshot whose confirmed mode changed clears an older
  failure notice and its retry key (the notice no longer describes the device state).
- The session stamps each confirmed change of mode or scale position with its revision. A later change retires
  a stale failure, even when two changes restore the original position between redraws. An unrelated setting
  leaves the retry available. A newer command's banner keeps its own target.
- The main window's Retry belongs to the banner token, not to whichever tray notice currently owns the tray
  notice slot. A newer successful preset of another area leaves the failed mode's banner active; pressing its
  Retry repeats the exact `ModeRequest` stored in the token through the same pending tray path, clears the old
  tray failure, and settles pending, the tray notice and the banner from that command's own typed result. A newer
  confirmed mode change invalidates the mode area's banner and tray Retry (and records the invalidation so a late
  result of an older submission cannot restore them); a mode already confirmed, hidden or no longer offered, or
  a stale connection generation, is dismissed without a frame. A second Retry while the first command is pending
  sends nothing, and a late result of an older submission cannot replace the newer Retry's confirmation.
  During a preset application, a mode Retry changes the banner's button to the disabled “Waiting for
  confirmation” state and marks the requested mode as pending in the panel. A second click sends nothing.
  The preset's typed result triggers another check of the confirmed mode, generation and availability.
  If the preset already confirmed the requested mode or changed the confirmed mode, the wait ends without a
  duplicate frame. An EQ-only success or a refusal that leaves the request valid sends one retry write.
  A new main-window mode command immediately displaces a waiting deferred Retry and its rendered pending state and
  failure banner, so the newer choice is not overwritten when the preset settles.
- W7's additive preset detail is drawn only while `notice != 0`: the existing “The device confirmed these settings
  before the application stopped: {}.” and “Settings not applied: {}.” notes plus one reason note chosen by
  `preset-stop`. With a named field: `unavailable` says `Could not change “{}”. {}.` with the localized availability
  cause; `not-confirmed` says only “The device did not confirm the change to “{}”.” (a refusal may come without any
  write); `interrupted` (the pre-write stop) says “The preset stopped before the change to “{}” was sent.”; only
  `interrupted-may-have-written` says “The change to “{}” may have been sent, but the device did not confirm it. Its
  current value is unknown.” None of these claims that the device kept its previous value.
  When `preset-unconfirmed` is empty the reason is still drawn as a field-less note: W6 reports an incomplete preset
  without a named field when every reported outcome was Applied but the link was lost before the command completed.
  The field-less `not-confirmed` uses “The device did not confirm the remaining settings.”; field-less
  `interrupted` uses “The preset stopped before the remaining change was sent.”; field-less
  `interrupted-may-have-written` says the connection was lost before the preset completed and changes may have been
  sent to the device without being confirmed; field-less `unavailable` uses its generic sentence too. `failed` keeps
  the generic command notice.
  The host passes empty detail fields and `preset-stop: none` when a sound-mode notice or no notice owns the slot,
  so a stored earlier preset result never reappears there; `preset-skipped` is independent of the notice owner.

`ui/tray_panel_window.slint` is the separate Window compilation unit that wraps `TrayPanel` (#445): it is necessary
because a Slint unit exporting a Window only generates code for its window components, so the standalone
`TrayPanel` stays in `tray_panel_ui`. The wrapper has the same properties and callbacks, a transparent frameless
`Window` with `default-font-family: "Onest"` and `default-font-size: Theme.font-body`, and `panel-width` /
`panel-height` outputs for W2's `toggle_at_cursor`. It re-exports `Theme`/`PaletteChoice` from the panel source so
the host sets the window unit's own globals. Its tests are the host mapping tests in `tray_panel_host.rs`; the
standalone panel tests stay in `desktop/tests/tray_panel.rs`.

## 4. States and assistive technology

A control declares the state it already draws. Slint publishes neither a checked state nor a disabled state unless
the corresponding accessibility property is bound, so the binding is part of the component contract; the table below
lists what each control currently declares.

| Control                                                      | Announcement                                                                                                                                                                                                                                                                                                            |
| ------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Button`, `IconButton`, `TextLink`, `MenuItem`               | role `button`, an accessible label, `Button`'s `accessible-enabled` from `enabled`, and the default action; `Button` gates its touch, keyboard and default action by `enabled`                                                                                                                                          |
| `Chip`, `ModeTile`, `Swatch`, `Select` row, preset field row | role `button`/`checkbox`, label, `accessible-checkable` before `accessible-checked`                                                                                                                                                                                                                                     |
| `TrayModeButton`, `TrayPresetButton`                         | role `button`, the mode label / preset name, `accessible-enabled` from the effective (connection, busy, entry) state, `accessible-checkable` before `accessible-checked`; a pending key also announces “Waiting for confirmation”; Enter/Space activates and the 2 px focus ring is drawn inside the control's own cell |
| Tray device card, panel, section                             | card and root are `region` (named by the model or “Quick controls”); a battery tile is role `text` with its full reading (“Left: 97 %”, “Battery: Unknown”); the connection word is text; “Sound mode” and “Quick presets” are `groupbox` landmarks                                                                     |
| `Segmented`                                                  | role `groupbox` with its label; every option is a `button` with `accessible-enabled` from the control's `enabled`, `accessible-checkable` before `accessible-checked`                                                                                                                                                   |
| `Toggle`                                                     | role `switch`, label, `accessible-enabled`, checkable and checked                                                                                                                                                                                                                                                       |
| `CheckRow`                                                   | role `checkbox`, label, checkable and checked                                                                                                                                                                                                                                                                           |
| `Select`                                                     | role `combobox`, label, enabled, value, expandable/expanded and the expand action; its rows announce the selected one                                                                                                                                                                                                   |
| `RangeSlider`                                                | role `slider`, label, `accessible-enabled` from `enabled`, value with minimum, maximum and step, and increment/decrement/set-value actions. A set-value request is snapped to the drag grid and bounded like a drag                                                                                                     |
| `TextField`                                                  | the text input announces the field's label (or its placeholder) and the placeholder text                                                                                                                                                                                                                                |
| `ProgressBar`                                                | role `progress-indicator` with the clamped fraction and its 0…1 range                                                                                                                                                                                                                                                   |
| `StatusIcon`                                                 | role `text` with the state's word: Succeeded, Failed, Pending, Not run                                                                                                                                                                                                                                                  |
| Battery tiles                                                | role `text` with label and value                                                                                                                                                                                                                                                                                        |
| Navigation item                                              | role `tab`, localized page name, selected state and compact tooltip. The device switch is a `button` named by the device or My devices. Tab reaches the switch before Overview. Both use Enter and Space                                                                                                                |
| Device hero, quick-toggle panel, device card                 | role `region` with its own label, so the hero, the toggles and each card are separate landmarks                                                                                                                                                                                                                         |

Visible states:

- **Buttons:** `normal` is an outlined neutral action, `primary` the main action, `soft` an emphasised secondary
  action, `ghost` low-emphasis and `danger` destructive. Hover is a separate fill; keyboard focus draws a 2 px
  accent ring outside the control. A disabled button keeps its wording at reduced opacity, is announced disabled,
  and fires from neither pointer nor keyboard.
- **Focus rings:** a keyboard ring belongs to the control that holds the focus, never to a group that contains it.
  It is sized from that control's own layout cell, so Tab from one choice to the next moves the ring instead of
  stretching it: the `Segmented` option's ring wraps the focused option and stays inside the row, and the next
  option's ring is a new ring around that option. A ring is not drawn from a page, panel or group width.
- **Chips:** `selected` describes the current value, `enabled` whether the user may act, `on-card` switches the
  foreground and border for a sage card. A quick-toggle cell that opens the chooser is not checkable; only a real
  toggle announces a checked state.
- **Toggles and rows:** a device failure is never hidden by optimistically changing `checked`. The backend writes,
  re-reads the device and publishes the confirmed state; the control redraws from that state.
- **Select:** the pop-up is keyboard-driven (arrows, Enter/Space, Escape) and scrolls to the highlighted row.
- **Slider:** the value is sent on release, not while dragging. Until the device answers, the slider shows the sent
  value; if no answer arrives in three seconds, or the device keeps its old value, it shows the confirmed value
  again.
- **Displays:** `StatusIcon`, `ProgressBar`, `MetricTile` and `ProfileCurve` are displays, not buttons. `pending` is
  reserved for a run in progress; the diagnostics probe rows use neutral for a probe that has not run, success for a
  done reply and error for every other typed end. Success and error only come from the result.
- **Keyboard participation:** `Button`, `Select`, `RangeSlider`, `ModeTile`, `TextField`, `DeviceSwitch`, `NavItem`,
  `Toggle`, `CheckRow`, `Segmented` and `Swatch` take focus and support Space/Enter.
  `IconButton`, `TextLink` and `MenuItem` are
  pointer and default-action controls. The tray panel's mode tiles and preset buttons take focus and Enter/Space
  like `ModeTile`; its connection and footer actions use `Button`. The dialog Close and device Forget buttons also take
  keyboard focus. A disabled entry leaves the Tab chain.
- `CopyValue` uses an `IconButton` with a reading-specific accessible name and a keyboard ring. Tab reaches it.
  Enter, Space and the default action copy only the value. Omit the button for a missing reading.
- A case reading exposes its name and value together as text. It has no action of its own.
  Tab visits the available copy buttons in battery, firmware and pressure order before the settings.
  A value change updates the reading in place, keeping the focused copy button or setting.
- About (#680) skips missing readings. Each battery announces its unit and percentage together.
  A single firmware version has one copy action. For several versions the heading also copies the entire
  sequence, including identical versions, in left, right, case, device order with missing units omitted.
- `SectionHeader` groups existing content. Decorative art has no action or separate announcement.
  The controls inside keep their own names, checked states and focus rings. Tab visits the side choice
  before the settings and the reset action. Resizing preserves the focused instance and the current choice.
  On Controls the header names the selected earbud and holds one `Segmented` with both choices. A
  device without a choice shows its name instead. Side changes only select a group of assignments.
- In Settings, **Edit** names the home screen and **Open** names diagnostics for assistive technology.
  Editing requires a connection. Both buttons keep a description and announce their enabled state.
  A selected `Swatch` shows a check in `on-primary` over the accent in both themes. Its checked state is
  independent of focus. Changing content scale keeps the selected `Segmented` option and its focus ring.
  The close-to-tray toggle retains the saved choice and stays disabled until the icon is hosted.

## 5. Responsive layout and content scale

The content scale choices are 100 %, 110 % and 125 % (`Settings` → Content scale); the saved value reaches
`Theme.content-scale`, and every dimensional token already includes it.

| Decision               | Rule                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| ---------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Window                 | preferred 1280×820, minimum 800×600 logical px                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| Sidebar                | icon rail (68 px) while the window is narrower than 948 px + 236 px × content scale. At that width the full column (236 px × scale) shows all labels, group headings and device details together                                                                                                                                                                                                                                                                                          |
| Page padding           | 20–28 px × scale as the viewport grows past 720 px × scale. In rail mode split any space beyond 948 px of workspace equally between the left and right margins                                                                                                                                                                                                                                                                                                                            |
| Wide pages             | Overview, Quick presets and Settings use their two-column arrangement when the inner page width (scroll viewport minus both horizontal margins) is more than 832 px × content scale; device section pages when it is more than 792 px × content scale                                                                                                                                                                                                                                     |
| Overview quick toggles | explicit grid: cells are a nominal 156–170 px × scale wide (`space-2` gap) and `control-height-compact` high; the column count and the cell width come from `GridRules.columns-for` and `GridRules.bounded-cell-width` over the panel's content width                                                                                                                                                                                                                                     |
| Overview shortcuts     | explicit grid: cards are a nominal 170 px × scale wide (`10 px × scale` gap) and 86 px × scale high; the title wraps to two lines and is clipped by the card, the summary elides                                                                                                                                                                                                                                                                                                          |
| Devices grid           | When two or more records are shown, use `GridRules.columns-for`, `bounded-cell-width` and `grid-height` with that exact count. Cells are 250–433 px wide with an 18 px gap and 360 px × scale high. Art gives way to wrapped names and explanations. For one record a full-width row moves the optional firmware below the status when the row is at most 708 px × scale wide.                                                                                                            |
| Add-device models      | explicit grid: cells are a nominal 150 px wide (`8 px` gap) and 128 px high, inside a `ScrollArea`; `GridRules.columns`, `GridRules.cell-width` and `GridRules.grid-height` size it from the scroll area's visible width, and the grid ends with its last row                                                                                                                                                                                                                             |
| Mode tiles             | four tiles fall into two columns when the panel is narrower than 560 px                                                                                                                                                                                                                                                                                                                                                                                                                   |
| Two-column pages       | main column plus an aside: 280–380 px or 34 % on Equalizer, 280–420 px or 36 % on the section pages, both from `GridRules.aside-width` and `GridRules.main-width`                                                                                                                                                                                                                                                                                                                         |
| Control row            | a settings row keeps its label and its field side by side; when it cannot give the label its own width and the field the width its value needs, it shrinks the gap from 18 px to 8 px and then moves the field under the label, where the field takes the row's width (`ControlRowRules`)                                                                                                                                                                                                 |
| Toast                  | as wide as its sentence needs and never wider than the window minus 24 px on each side; the sentence wraps at any character and the toast takes the height its lines need (`ToastRules`)                                                                                                                                                                                                                                                                                                  |
| Presets                | two cards per row in the wide arrangement, one otherwise                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| Dialogs                | the card is at most `dialog-width` (680 px default, 520–600 px where a dialog sets its own) and at most the window minus 48 px; its height is at most the window minus 60 px, and a dialog whose content can grow gives that content its own `ScrollArea`                                                                                                                                                                                                                                 |
| Tray panel             | default width `376 px × scale`; height from the content, or capped by `available-height` with the whole panel scrolling in an 8 px bar (Tab scrolls the focused control into view); a hidden or empty section, battery block or notice leaves no space; battery tiles are compact 92×68 px and wrap when a longer value needs the space; modes and presets use at most three equal columns and further entries wrap to rows; a long label wraps inside its cell; a host may set the width |
| Overflow               | the window's page content is inside the window's `ScrollArea`; content width binds to `visible-width`. A page, its panels and its aside take their height from their content, and the window's scroll alone owns the page's overflow. The bar owns a 12 px gutter, so it never covers a card                                                                                                                                                                                              |

Rules:

- **Equalizer (#674)** uses the wide arrangement when the inner page width is at least 900 px and exceeds
  832 px × content scale. `GridRules` leaves room for the band fields beside the two stacked profile panels.
  The editor stays mounted across this boundary to preserve uncommitted input. If the device has no profile
  tools or explanatory note, the editor uses the full width.
- In compact mode **My profiles** and **Import and export** above the chart open the same list and transfer
  controls inside a `DialogFrame`. `DialogBody` scrolls long lists between the fixed header and `DialogActions`.
  Rows use its `visible-height` for `DialogItemFocus` or `CheckRow` so resizing reveals the focused row.
  The dialog keeps its controls while open, even when the window widens. Escape closes one layer at a time.
  On dismissal focus returns to the opener or to its wide equivalent, **Save profile** or **Open file**.
  If the editor is unavailable or read-only, **Open file** receives focus for either tool in the wide layout.
- In the sidebar, the device switch and the bottom actions stay in place. Only Overview and the device’s sections
  scroll, independently of the page. Long tab labels wrap and grow their own rows. The scrollbar uses the right
  padding when the list overflows. Keep the whole
  focused row visible during keyboard navigation and reveal the selected section after a shortcut or resize.
- Wide and narrow arrangements render the same domain content in a different arrangement. A responsive branch
  changes arrangement, not what the device supports. The main and aside controls keep their instances across
  the arrangement change so a resize does not discard keyboard focus or local input state.
- Growing the window must never reduce usable page width (#621). The two sidebar widths replace gradual
  expansion (#672). Reserve 948 logical px for the page including its margins and gutter. At 100 % this leaves
  880 px inside the page. Extra side margins keep the page at that width until the labels fit, then the sidebar
  takes the reserved space. The vertical padding stays independent. The switch occurs at 1184, 1207.6 and 1243
  logical px at 100, 110 and 125 % content scale. Convert physical window sizes using the system DPI first.
- A two-column page's breakpoint grows with the content scale: the width the scaled main column and aside need is
  the 100 % width times `Theme.content-scale`, so a raised scale folds the page into one column before its controls
  leave the panel (the shell's `wide-page`/`wide-section` decisions in `app.slint`).
- In Settings, Appearance sits beside the two shortcuts and Desktop and quick access. The right column
  takes 41 % after the gap, bounded to 320–540 logical px × scale. In one column, Appearance comes first,
  then the shortcuts, then desktop controls. About spans the bottom in both arrangements. The window
  scrolls through Quit and both project links even at 600 px height.
  `SettingLine` moves the control under its label when it cannot keep 128 logical px × scale for text.
  The tray uses `PanelHeading.wrap-title` and `CheckRow.wrap-label` for long translations. Both default to
  false elsewhere. Two checks share a row when each can have 144 logical px × scale.
- A settings row is a flow (`components/settings.slint`): the divider is the row's first layout child and the row's
  height comes from the content, so a wrapped label or a long unavailability reason grows its row instead of
  running over the next divider.
- `SectionPage` keeps the optional `SectionHeader` below the heading and above both columns. Its
  `Theme.sage` surface uses `Theme.on-sage` text. A title enables the identity group. Missing art,
  eyebrow, description or additional controls leave no gap. After `space-5` padding on each side,
  the identity reserves up to 320 logical px × scale before another group can share the row.
  Groups wrap inside the header with a `space-4` gap. Each case reading reserves 196 logical px × scale
  and wraps as one unit. Missing readings leave no empty slot. Omit the header when all three are absent.
  On Controls the switch wraps inside the header. When the section is wide and has at least 900 logical px
  free after margins, gestures and common actions sit side by side. Otherwise Tab follows the same order
  down the page. A device without a gesture panel keeps its controls in the main column.
- On About, the known `BatteryTile` readings wrap together below the identity as space runs out.
  Status rows precede the firmware panel in reading order. Both columns use the page scroll area.
  A device without firmware omits the firmware panel and its support note. A device without status
  readings gives the firmware panel the available width.
- In a narrow section the system actions precede the settings and explanatory notes follow them.
  In a wide section the secondary group uses the right column. With only one group present it takes
  the full inner width. The layout changes direction in place and leaves scrolling to the window.
- On Connections the links use the right column only when a wide section has at least 900 logical px
  after page margins. Otherwise they precede the sources. The two links share a row when each has
  300 px × scale plus the gap between them. Each button names its destination. Unsupported systems
  leave no heading or gap. Tab visits the sources first in two columns and the system actions
  first in one column. The source fields stay mounted. `SystemActions` uses `Button.keyboard-focused`
  to restore the focused link when moving between these two positions.
- A page, its panels and its aside take their height from their content, and the window's `ScrollArea` owns the
  page's overflow (`app.slint`). A page does not put its content in a second `ScrollArea` whose height is the
  preferred height of that same content: the two heights depend on each other, the layout settles a line short, and
  the last line of the card is drawn outside the page and cannot be scrolled to (the Sound mode aside, #355). A long
  aside is checked at 100/110/125 %: its card's last line stays inside the card, and the window scrolls it into view
  at the minimum size.
- `DialogFrame` (`components/dialog.slint`) keeps the title, Close and `DialogActions` inside the card.
  Actions wrap to a second line when their labels need it. Place variable content in a single `DialogBody`
  between the header and actions. Its viewport can shrink to the remaining height, and its list takes its
  natural height at `visible-width`. Use `scroll-description` for confirmations containing user-supplied names.
  Short confirmations keep their natural height. Tab to an overflowing prompt and use Page Down or Page Up
  to read it. The model picker keeps search above its scrollable grid.
- Tab and Shift+Tab stay in the top dialog. Escape follows Close, including when a confirmation covers an
  editor. Keep the whole focus ring in the viewport and preserve input, selection and the current row on resize.
  Pass the viewport's `visible-height` to `DialogItemFocus` and `Toggle` as `viewport-height` for resize.
  Check the first and last rows with the wheel and keyboard, the bounds of each action at 800×600 and the
  background scroll position at both ends of a list (#619).
- Use layout alignment (`alignment`, `cross-axis-alignment`) instead of assigning a child's `x`/`y` in a managed
  layout; the layout overrides the coordinates and the compiler warns.
- Give grid children explicit cell dimensions and derive the column count from the available width. In the UI kit's
  own arithmetic (`GridRules.columns`) a column needs a cell of the minimum and one gap of its own, so the count is
  `floor((width + gap) / (minimum + gap))` and the cell width is `(width - (columns - 1) * gap) / columns`: a cell
  is never narrower than its minimum, `N` columns need `N * minimum + (N - 1) * gap`, and a grid narrower than the
  minimum keeps one column. The rule keeps a hundredth of a pixel of slack, so a width at which the columns fit
  exactly does not lose a column to floating-point rounding and a cell may be that much below its minimum.
  The overview shortcut grid still carries its own local count
  (`floor((width + gap) / minimum)`), which may leave a cell up to one gap below its minimum at a transition. A
  long label elides or wraps inside its cell; it does not widen the window or push an action out of its panel. In a
  row, the label shrinks and elides before the actions do.
- The column, grid, control-row and toast arithmetic is the UI kit's own (`ui/layout_rules.slint`): a page passes
  its own numbers and keeps no local calculation of its own, so a boundary test reads the rule the page uses.
- A control row gives up the room between its label and its field before it gives up the field's width, and moves
  the field under the label when even the tight gap no longer fits. The field is never narrower than the width its
  own value needs, so the value is readable in full without a change of selection, with the keyboard as well.
- A toast is limited to the window minus its margins and takes the height its sentence needs, so a long preset name
  wraps instead of running past the window's edge.
- Check the minimum window, the default window, both themes and 100/110/125 % content scale with the longest
  translation you can produce. A successful build is not a layout check.

In Sound and effects the first row pairs the mode controls and saved-level note with the mode guide.
The second pairs the reported effects and their spatial-audio warning with the codec and its Windows note.
`AppState.has-sound-modes` uses the menu's capability rule. A leading `PanelKind.codec` identifies the
LDAC controls, including read-only values. All other effects keep the order of the device catalog.
With one column, mode and effect controls precede the guide and the codec. A device with only one control group
keeps it at the top. On narrow screens the window owns scrolling. The same controls stay mounted across resizes.

In Comfort and power, `ComfortSection` lays out Wearing and conversation followed by Volume.
The Power and prompts group occupies the right column when both sides have content, the section
is wide and at least 900 logical px remain inside its margins. Otherwise power follows volume.
The storage note follows the last available group. The timer explanation belongs to the timer
row. The speaker's voice prompts and power-off action retain the catalog's own controls.

## 6. Localization

`Strings.title` names the combined sidebar destination. `Strings.target-title` preserves the separate
mode, effects, comfort and power names for preset groups. The Overview uses its existing block names. Mode labels and values
come from the confirmed model through `publish_modes`. The guide and the codec heading use translated
Slint text, and catalog rows keep their localized names and reasons.

The window has three translation sources. Which one a string uses decides where it lives and which languages it
needs.

1. **Static window text — `@tr`.** Every user-visible word a page or component writes itself is a `@tr` source in
   `ui/**/*.slint` (outside the two catalog files below). The gettext documents in
   `desktop/translations/<language>/LC_MESSAGES/openscl4-desktop.po` translate it. Static text must have a
   non-empty translation in every language directory (15 languages today, plus English as the source).
2. **Phrases the device model supplies — `UiMessage` in `messages.slint`.** A model field of type `UiMessage`
   carries a key and up to two arguments; `Messages.text` resolves the key through `@tr`, so a runtime phrase is
   translated exactly like static text. `desktop/src/messages.rs` owns the typed constant and constructor for each
   key; a key is an internal identifier (`connect.lost`, `error.setting-write`), never UI copy, and the model never
   carries an English sentence. A phrase that quotes a word takes that word as another key: `MessageParts.subject`
   names the setting or noun (`subject.ldac`, a shared setting id resolved through `LocalizedText`),
   `MessageParts.reason` names why a link is recovering or lost, and `MessageParts.value` words a missing value
   while passing a technical reading through unchanged. The empty key is the empty message and draws nothing.
3. **Names and values the device model supplies — `LocalizedText`.** The model publishes stable ids and displayed
   English values; `LocalizedText.setting-label` translates a setting name by its id (with the model label as
   fallback), `option` a displayed option value, and `mode-label` a sound-mode code. Protocol identifiers and
   product names are not translated. `SettingText` holds descriptions, units and short labels, and the shared
   library already translates a setting's read-only reason (`lib/i18n/`), which the window draws as that row's
   reason.

Rules:

- A model-sourced catalog string needs only the maintained Russian translation until the catalogs reach parity with
  the other languages; static text needs every language. A string that static text also uses keeps the stricter
  rule. The catalog files are listed in `CATALOG_FILES` in `desktop/tests/translations.rs`.
- The translation test also rejects an unused translation, a placeholder or line-break mismatch, a differing
  number of plural forms, a differently named operating system, a duplicate identifier, a model key without a
  catalog branch and a catalog source without a non-empty Russian translation. `cargo test -p openscl4-desktop`
  runs it.
- The app-language picker shows each language in its own language. The charging case's prompt language is a device
  value and is not the app language: the window translates its three option labels through
  `DeviceText.case-language-name` (a `@tr` source in `desktop/ui/types.slint`), not through `LocalizedText.option`.
- When a page changes its wording, change the source string and its translations together; when a text moves from
  one file to another, the language requirement moves with it.
- The tray panel's static text lives in `ui/tray_panel.slint`: W3's sources (“Quick controls”, “Reconnecting…”,
  “Unknown”, “Waiting for confirmation” and “The command did not complete. Try again.”), the two sound-mode notice
  sources (“The change was rejected. The device kept its previous value.” and “The device did not confirm the change.
  Its current value is unknown.”) and W7's preset-detail lines are translated in all 15 documents.
  Its model-supplied `device-name`, `mode.label` and `preset.name` arrive already localized from the shared rules;
  battery captions reuse `Strings`, and the state words reuse the existing “Applied” / “Matches current settings”
  sources.

## 7. Screens

`AppWindow` draws these pages. A device page appears when the connected model reports its settings.
The sidebar groups the sound pages under **SOUND** and the rest under **DEVICE**.

| Page                         | Composition                                                                                                                                                                                                                                                                                                                                        |
| ---------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| My devices                   | One Add device button, centered in the empty state or in the heading above the single row or grid. Each named region groups identity, connection status and actions. Open leads to Overview. Only removable records offer Forget. After removal focus returns to Add device.                                                                       |
| Overview                     | page heading with **Edit device screen**; device hero (identity, firmware, connected/one-earbud badges, batteries); the quick-toggles panel; the one-earbud banner; the saved block rows — sound mode (tiles or 1–11 scale and the mode rows), equalizer summary and curve, quick presets — and the shortcut card grid                             |
| Sound and effects            | the supported groups from the confirmed device: `ModesPanel` with tiles or the 1–11 scale, mode rows and guide, effects including the spatial-audio settings, and the LDAC codec. Only Windows shows the Windows playback note                                                                                                                     |
| Equalizer                    | factory presets and editor with Reset and keyboard help on the left. **My profiles** with Save, then **Import and export** on the right. In compact mode the two actions open dialogs above the editor and Save moves beside Reset. The spatial audio warning stays on the page                                                                    |
| Quick presets                | preset cards, the unavailable/partial notes, and the create/edit/load/delete dialogs                                                                                                                                                                                                                                                               |
| Controls                     | the selected earbud above its press and slide assignments, with mode cycling, device-wide reset and the platform media-key note in the secondary group                                                                                                                                                                                             |
| Comfort and power            | the device's comfort settings with a wearing heading only for wearing detection or Easy Chat, the volume controls with their warning, then the supported power settings and prompts                                                                                                                                                                |
| Sleep, Lights, Alarms, Other | the settings panels the shared catalog places on the page                                                                                                                                                                                                                                                                                          |
| Connections                  | one Sources panel, multipoint where supported, warning before Forget, and remembered sources with stable labels. Bluetooth and sound links open the host settings                                                                                                                                                                                  |
| Case                         | One header with known battery, firmware and air pressure from the shared catalog. A single Case screen panel contains supported features and the separate case language selector. The air pressure switch controls only the feature on the case screen.                                                                                            |
| About the device             | identity and current battery readings in the top strip. The status panel lists confirmed TWS, host, charging, wind and other supported readings. Firmware versions and support guidance sit to its right on wide pages and below it on narrow pages                                                                                                |
| Settings                     | Appearance (theme, content scale, palette swatches, device colour, sound-mode view, one-earbud badge, app language), Home screen → Edit, Diagnostics → Open, Desktop and quick access (tray icon, Windows menu items, close to tray, quit), then About (build version, GNU GPL 3, credit for the original authors and links to both project pages) |
| Diagnostics                  | heading with **Copy logs**, the Device → Capture → Review → Done step strip, the three read-only probes with live progress, the optional note, the archive summary and the Save ZIP / Open GitHub issue actions                                                                                                                                    |

On Diagnostics, Capture and Review use the same probe list. Each status mark starts at the heading icon.
The name starts at `PanelHeading.title-inset` and uses a common bounded column. The localized result takes
the remaining width and wraps, increasing the row height. Preserve catalog order and the accessible status
text alongside each `StatusIcon`. Resizing keeps the note and never starts another capture.

Dialogs: Add device (model, then the paired device), Forget confirmation, Edit device screen (the block rows with
move and visibility controls and the Minimal/Standard/Full sets), Quick toggles, Save profile, Delete profile,
Import profiles, Create preset, Preset editor, Load current settings into a preset, Delete preset. Toasts report
short results (copied, saved, imported, applied); the error banner above the page carries the failed-change message
with Retry and Close, and the recovering-link banner quotes the typed reason.

### Windows tray panel (#441)

`TrayPanel` (`ui/tray_panel.slint`) is the compact panel for the Windows notification area and is not an `AppWindow`
page. #445 places it in the separate frameless `TrayPanelWindow` (`ui/tray_panel_window.slint`); `ui/tray.slint`
remains the notification-area icon and system menu, whose left click toggles the panel on Windows and opens the main
window on Linux. The panel shows the app icon and name; the device card (art, model, connection word, available
battery tiles and Connect/Retry as offered); up to three sound-mode tiles and quick-preset pills per row, wrapped for
more entries or long labels; the command notice; and the “Open OpenSCL4” / “Quit” footer. It is compiled as its own
Slint unit, exports `Theme` and `PaletteChoice`, and uses the same 15 translation documents as the window. The
[UIA archive](../../docs/evidence/screenshots.md) contains the `441-*.png` series. Headless tests are in
`desktop/tests/tray_panel.rs` and
`desktop/tests/tray_panel_visual.rs`.

### Navigation

`openscl4.exe` starts `AppWindow` without arguments. For the Liberty 4 Pro, **SOUND** contains Sound and effects, Equalizer
and Quick presets. **DEVICE** contains Controls, Comfort and power, Connections, Case and About the device.
The Overview's **All presets** shortcut opens the same Quick presets page as the sidebar.
Settings shows the mode view only for devices with a combined mode and strength scale, and the badge
only for earbuds. The tray icon preference controls the visibility of the Windows checkboxes for Battery,
Sound mode, Airplane Mode and Quick presets. Windows has no LDAC checkbox. Linux has no tray item list.
Quit remains available even without a tray host.

The sidebar's **Diagnostics** entry and **Diagnostics → Open** in Settings open the same diagnostics page.

`sound_section` and `device_section` in `desktop/src/view.rs` list the destinations available on the current device.
The sidebar lists the distinct pages that own those destinations. `AppState.page` selects one menu item and
`AppState.page-target` identifies the requested block. A change of target reveals its heading in the window's
`ScrollArea`. Refreshing the same target or resizing the window preserves the scroll position. A disabled setting
with a reason keeps its destination. On a device switch an old section gives way to Overview.

The Sound and effects tab owns `sound-modes` and `effects` (#682). The first opens the mode controls and the
second reveals the effects using `SectionTarget` after layout. Both are reachable from Overview. A pair with one
available block opens that block. With neither present the item is hidden. Overview shortcuts, saved block order
and quick preset fields keep their original identifiers.

Comfort and power owns `comfort` and `power` (#683). The Comfort shortcut shows the top of the section.
The Power shortcut reveals `SectionTarget` when power follows the other panels in a single column.
A power-only device opens the same sidebar item with the power controls at the top. An unavailable
group leaves no empty panel or heading.

## 8. What this kit does not include

- Content scale 150 %: the window offers 100 %, 110 % and 125 % only.
- A third-party UI framework, a second component library or page-local copies of the shared controls.
- A live list of two simultaneous connections with its own Connect/Disconnect actions: the Connections page edits
  the device's multipoint setting and remembered sources. System links open the OS settings. They do
  not connect to a source. Each source carries its neutral label and stable handle together.
  Forget addresses the same peer after reordering. Handles are never reused on a device switch. An unpublished list exposes no stale rows.
  Disabled or unsupported operations cannot submit a command.
- The Android Compose client: it shares domain state and the shared client rules through `lib`, not this Slint
  source.
- A preview or screenshot harness like the donor's: the window's committed evidence is produced by the UI
  Automation scenario and the headless tests described in `desktop/ui/GUIDE.md`.

## Origin

Adapted from SoundcoreNext `v2.0.0` (`desktop/ui/UI_KIT.md`,
`c1bf3e6881d2806972bf1fbe7f52fd5589997462`), GPL-3.0-or-later, Copyright (C) 2026 Soundcore research contributors.
The contract was rewritten for this window; `desktop/ui/SOURCE.md` and `docs/history/upstream.md` record the donor
and what did not cross.
