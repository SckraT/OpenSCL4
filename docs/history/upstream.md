# Origin and historical material

OpenSCL4 is an independent fork of [OpenSCQ30](https://github.com/Oppzippy/OpenSCQ30), originally developed by Kyle Scheuing and contributors. SckraT maintains this fork at [SckraT/OpenSCL4](https://github.com/SckraT/OpenSCL4). Existing copyright notices and the [GPL-3.0-or-later license](../../LICENSE.txt) are retained; bundled dependencies and fonts keep their own licenses.

## What remains under upstream names

- Rust crates and Kotlin source packages retain `openscq30` / `com.oppzippy.openscq30` names. The command line target is `openscl4-cli` and the public command is `openscl4`; those names do not determine the installed application's identity.
- The retired [OpenSCQ30 libcosmic client](https://github.com/SckraT/OpenSCL4/tree/7ea6b14b8ab2366fd413746ecffa7f3cb214261d/gui) used `com.oppzippy.OpenSCQ30` AppStream and desktop resources. Its build recipes and AppStream check were removed with the client. Slint retains the importer for v1 equalizer profiles.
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
attribution is kept in this section and in the donor comments in `desktop/ui/theme.slint` and
`desktop/ui/components/basics.slint`.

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

The donor's diagnostics page is the reference for the step flow, not a copied file: the OpenSCL4 page (#320) is its
own markup, copy and backend over the attributed primitives and the message catalog's probe-status seam. The shared
input field is #316, `messages.slint` is #317, and the localization global (`components/localized.slint`) is #318.

### Shared input and control accessibility states (#316)

The accessibility wave of the transfer adapts the donor's single-line input field and closes the state gaps the
controls drawn by the window already had. The donor is GPL-3.0-or-later, as recorded above; the adaptation keeps
the attribution in this section.

- `desktop/ui/components/basics.slint`: the donor's `TextField` becomes the window's shared single-line field
  with the app's own surface, focus ring and type roles. It announces a label through `accessible-label` (the
  page's own label, or its hint when the field draws no separate label) and exposes the hint through
  `accessible-placeholder-text`, so assistive technology names the field instead of reporting an unnamed edit.
  The standard `LineEdit` in the Add device dialog and in the equalizer and preset dialogs is replaced by it;
  the field's own behaviour, focus and editing callbacks stay the window's;
- `desktop/ui/components/range_slider.slint`: the slider's accessibility actions keep the same bound and step as
  dragging. `accessible-action-increment`/`decrement` already stepped by one step; the transfer adds
  `accessible-action-set-value`, which snaps a requested value to the drag grid and bounds it by the same
  minimum and maximum, so a value set from the accessibility tree changes the setting exactly as a drag would;
- the selected state the window draws is now declared next to it: the segmented choices
  (`desktop/ui/components/settings.slint` and the app settings page's swatches), the drop-down list rows
  (`desktop/ui/components/select.slint`) and the preset editor's checkbox rows declare `accessible-checkable`
  before `accessible-checked`, because the platform announces a checked state only for a checkable element.

The flow change of the same wave is the window's own: `SettingRowView` lays the divider out as its first element
and takes its height from the content instead of a fixed minimum and an absolutely positioned divider, so a
wrapped label or a long unavailability reason grows the row and the row's control stays inside it.

### Disabled state of the shared controls (#345)

The #316 wave declared the selected state of the controls the window draws; their disabled state follows the
donor's later commit `25717bbbd9d7d12e759ef21cbd0dd97fe7ddd7a4` ("Accept the Windows client on the demo device and
fix what it found", 2026-11-23), under the same GPL-3.0-or-later terms and copyright as the donor revision above.
Slint publishes a disabled state only when the element binds `accessible-enabled`, so a disabled action was
announced as available and an assistive-technology client still offered it:

- `desktop/ui/components/basics.slint`: `Button` binds `accessible-enabled: enabled;` next to its role, label and
  default action. The default action stays gated by `enabled`, so an activation requested for a disabled button
  reaches nothing;
- `desktop/ui/components/settings.slint`: every `Segmented` option binds `accessible-enabled: root.enabled;` next to
  its checkable/checked state, so a disabled choice is announced disabled as a whole;
- `desktop/ui/components/range_slider.slint`: `RangeSlider` binds `accessible-enabled: enabled;`. The slider is the
  control of a settings row whose setting the device or the connection can make read-only, so its disabled form is
  the common one there.

`Chip`, `Toggle` and `Select` already declared `accessible-enabled` with their state in #316; `ModeTile`, `Swatch`
and the pointer-only controls (`IconButton`, `TextLink`, `MenuItem`, `CheckRow`) draw no disabled state and have no
`enabled` property, so they are unchanged. No visual, callback or device behaviour changed. The headless
accessibility tests in `desktop/src/accessibility.rs` read the enabled and disabled element tree of the real
components, and the UI Automation scenario (`scripts/pilot-app-check.ps1`) reads the announced state in English and
Russian instead of a screenshot.

### Message catalog and typed message keys (#317)

The #317 wave adapts the donor's runtime message catalog (`desktop/ui/messages.slint`), its typed key module
(`desktop/src/messages.rs`) and the `UiMessage { key, arg0, arg1 }` type at the top of `desktop/ui/types.slint` from
the same revision (`c1bf3e6881d2806972bf1fbe7f52fd5589997462`, `v2.0.0`). The donor is GPL-3.0-or-later (root
`LICENSE`, `NOTICE`: Copyright (C) 2026 Soundcore research contributors), and `desktop/ui/messages.slint` and
`desktop/src/messages.rs` keep the attribution in their headers and this section; `desktop/ui/types.slint` carries
only the adapted `UiMessage` type, recorded here.

- the catalog shape is the donor's: `Messages.text` resolves a key through `@tr`, and
  `MessageParts.subject`/`reason`/`value` resolve the words a sentence quotes from argument keys. The branch set is
  this window's: only the phrases its model supplies — the three connection failures, the recovering link and the
  two write-error banners — open a branch, with the setting subjects, recovery reasons and missing-value word their
  arguments resolve. The donor's other branches (quick-toggle and spatial-audio reasons, the saved-profile write,
  the connection failures this window has no state for, the Add dialog, demo mode and the diagnostics page) are not
  copied;
- the English sources come from the window's existing text: the connection-failure and write-error sentences are
  the static text the window already draws (`ui/pages/devices.slint`, `ui/app.slint`), and two of the connection
  sources also match the donor's catalog wording, whose write-error sentence quoted a reason the window's banner
  does not name. The recovering-link sentence is new wording for #319 to render, and the donor has no branch for
  it. `desktop/src/messages.rs` follows the donor's typed-key and constructor pattern (`with_args`, `empty`, one
  constant and one constructor per phrase) over that reduced key set, and the failure-kind and session-reason
  mapping that publishes the keys is this project's own (`desktop/src/pilot/app_wiring.rs`);
- the donor's later state migration is not part of this wave: `AppState` gains `connection-message`,
  `failure-message`, `add-error-message` and `error-message` next to the string fields the window renders today, so
  the visible English and Russian text does not change until #319 switches the readers. The translation rule for
  the catalog's new strings (#314) and the Russian entries are this project's own.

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

### Messages from both backends (#319)

The #319 wave finishes the donor's state migration that #317 staged next to the window's existing string fields. The
donor's `messages.rs`/`messages.slint` shape and its "a field of state carries a message, not a sentence" rule are
adapted further; the donor's controller is still not copied, and the legacy `desktop/src/app` backend is this
project's own.

- both backends publish `UiMessage` fields: the modular pilot (`desktop/src/pilot/app_wiring.rs`,
  `banner.rs`, `app_library.rs`, `app_catalog.rs`) and the legacy controller path (`desktop/src/app/mod.rs`) set
  `connection-message` (recovering and lost links), `failure-message` (failed connection attempts),
  `add-error-message` (the Add dialog) and `error-message` (the failed-change banner). The former string fields
  (`connection-reason`, `failure-text`, `add-error`, `error-label`, `error-unconfirmed`) and the `FailureText` global
  that chose the words for a failure have no reader and are gone; tests in `desktop/src/messages.rs` and
  `desktop/tests/translations.rs` keep them out;
- `MessageParts.subject` resolves the setting a failed change was about through `LocalizedText` by its shared setting
  id, so a setting's name has one translated source; nouns that are not a shared setting keep their own keys
  (`subject.sound-mode`, `subject.equalizer-profile`, `subject.equalizer-bands`, `subject.ldac`,
  `subject.quick-preset`). A saved preset's user-given name no longer crosses the model boundary: the banner names
  the quick preset's noun instead;
- the generic failure the library used to describe in its own English text now has catalog sentences chosen by the
  device kind the entry names (`connect.failed-speaker`/`connect.failed-headphones`), and the Add dialog's generic
  cause has its own sentence (`add.failed`). A recovering or lost link quotes the typed cause as a translated reason
  key (the typed causes are finer grained than the window's words, so related causes share a clause), so no library
  error text reaches the window;
- the probe-status keys (`diagnostics.probe.done/no-answer/empty-reply/unexpected/bad-checksum/waiting`) are the
  catalog seam #319 added for #333's typed probe result and #320's page; #320 consumes them, so a probe's state is a
  model-sourced catalog phrase rather than page copy. The About page's local diagnostics panel is gone: the page and
  its sidebar entry exist only in the modular window, and the legacy release path keeps the diagnostics panel of its
  Settings page;
- the translation rule is unchanged in shape: the catalog's new sources need the maintained Russian translation
  only, the retired fallback entries are removed from every language document, the model keys keep a catalog branch
  and a non-empty Russian translation, and an empty translation is now rejected like a missing one. The visible
  English and Russian text is the same as before for the states it covers, except that the release window no longer
  shows the library's untranslated error text in a generic failure: it shows the translated advice instead.

### Diagnostics page (#320)

The #320 wave moves diagnostics from the About page's settings panel to a page of the shared window. The donor's page
is the reference for the step flow (device, capture, review, done), the probe rows with their typed statuses and the
archive review; no donor file is copied. The page is this project's own markup (`desktop/ui/pages/diagnostics.slint`),
copy and backend (`desktop/src/pilot/app_diagnostics.rs`), built on the primitives and type roles adapted in the
earlier waves (`StatusIcon`, `ProgressBar`, `TextField`, `Stack`/`Row`, `BodyText`/`CaptionText`/`CodeText`) and on the
message catalog's probe-status branches. Its device flow is the OpenSCL4 core's own: the three read-only probes
(`01 01`, `01 03`, `01 04`), the generation guard, the redaction and the report/issue URL are the core API from #333
(ADR-0005), and the session capture is the same sanitized `WireTap` the About panel used. The page and its sidebar
entry are gated by `AppState.modular`, so the legacy release path keeps its own Settings panel; the compact Settings
row and the page's own Copy logs action are likewise this project's copy.

### Overview hero, quick toggles, grids and the home-screen editor (#321, #322)

The overview's hero, quick-toggle panel, responsive grids and layout editor are this project's own work over the
shared primitives and the message catalog; no donor file is copied. The donor's overview page is the reference for
the block-and-shortcut vocabulary only, and the stored `overviewLayout`/`quickToggles` format stays OpenSCL4's own.

- the device hero keeps the identification, the confirmed firmware, the connected and one-earbud badges and the
  batteries; the quick toggles move to a compact panel under it, and the hero and the panel are their own
  accessibility-tree landmarks. A quick toggle that opens the chooser is not checkable, and the disabled toggles'
  reasons are one note in the panel instead of a hidden line per cell;
- the quick-toggle and shortcut grids take their column count from the measured page width and the application
  content scale: a cell may not become narrower than 156 or 170 px at the current scale, so a raised scale drops a
  column instead of squeezing the labels. A shortcut card clips its title to two lines and elides its summary so a
  long translation cannot grow the card over the next grid row;
- the home-screen editor lists the blocks the backend fills and maps a moved listed row to its block's saved
  position; the blocks the backend leaves out keep the places the saved order gave them. The saved document is not
  rewritten by a start, and the format is unchanged.

### My devices card grid (#342)

The My devices card grid adapts the donor's `desktop/ui/pages/devices.slint` from the same revision
(`c1bf3e6881d2806972bf1fbe7f52fd5589997462`, `v2.0.0`; donor GPL-3.0-or-later, Copyright (C) 2026 Soundcore research
contributors, as recorded above). The donor's own acceptance fix (`25717bb`) is the reference for the cell height: two
lines of device name and the card's connected action must stay inside the card at every content scale.

- the grid cell height follows the application content scale as it does in the donor (`360 px * Theme.content-scale`):
  360 px at 100 %, 396 px at 110 % and 450 px at 125 %. The port had kept a fixed 340 px cell, so at a raised scale the
  card's scaled captions and action no longer fitted inside the card's background (#342). The card's image and padding
  stay at their fixed sizes; the theme's dimensional captions and action are what grow, and the grid takes the same
  cell height for every row, so the next row never starts inside the previous card;
- each card publishes an `accessible-role: region` landmark named after the device. The landmark is this window's own
  addition, not the donor's: it groups the card's identity, state and action for assistive technology, and the UI
  Automation check measures the card's own rectangle instead of inferring it from the action's position.

### Contract documents and the agent skill (#323)

The UI-kit contract documents are this project's own and adapt the donor's corresponding documents from the same
revision (`c1bf3e6881d2806972bf1fbe7f52fd5589997462`, `v2.0.0`; donor GPL-3.0-or-later, Copyright (C) 2026
Soundcore research contributors, as recorded above):

- `desktop/ui/UI_KIT.md` is the normative contract: the theme tokens, the shared components and the state each
  declares to assistive technology, the responsive rules and content scale, the three localization sources, and the
  screens the release window really has after #319 (messages), #320 (diagnostics) and #322 (overview grids and the
  layout editor), including the overview hero, quick toggles and shared primitives from the earlier waves. It does
  not describe donor-only pages, tools or a 150 % scale, because this window has none of them;
- `desktop/ui/GUIDE.md` is the implementation procedure and the local and UI Automation verification path;
- `desktop/ui/SOURCE.md` records the actual direction of the transfer (SoundcoreNext → OpenSCL4), the donor commit
  and licence, the adapted areas by wave and what did not cross. It replaces the donor's own source record, which
  had described the earlier, opposite direction (OpenSCL4's window vendored into SoundcoreNext);
- `.agents/skills/use-openscl4-ui-kit/SKILL.md` is the agent workflow: layer and reuse rules, the "render state,
  keep behaviour in Rust" rule, the localization sources, the accessibility and adaptivity rules, and the
  verification order (tests, translation test, headless accessibility tree, UI Automation in English and Russian,
  evidence and the Windows gate). It was renamed for this repository from the donor's `use-soundcore-ui-kit`.

The adapted documents keep the donor attribution in the file text and in this section; no donor-only component,
screen or tool is presented as part of this window.

### Breadcrumb centring (#343)

The page heading's breadcrumb follows the donor's later commit `08a3d1b0a263ee9a80845ad4a238f4e7cd3554ab`
("Lay out the breadcrumb and setting rows in flow", 2026-11-23), under the same GPL-3.0-or-later terms and
copyright as the donor revision above: the device name, the arrow and the section name are centred by the
breadcrumb `HorizontalLayout` with `cross-axis-alignment: center`, and the arrow no longer carries a manual `y`.
OpenSCL4's `PageHeading` keeps its own title, slogan, description and action column; the same donor commit's
setting-row flow and Diagnostics changes are not part of this adaptation (the setting-row flow came with #316 and
the diagnostics page is #320's own page). The headless geometric test in `desktop/src/accessibility.rs` and the UI
Automation phase in `scripts/pilot-app-check.ps1` pin the three centres on one line.

### Tray panel footer button options (#441)

The shared `Button` in `desktop/ui/components/basics.slint` gained two additive properties, `quiet` (the foreground
becomes `Theme.muted` for a secondary action) and `text-weight` (default 500), so the compact tray panel's footer
can follow its mockup hierarchy (accent Open at 600, muted Quit at 400) without a page-local button. This is
OpenSCL4's own extension, not donor code; every earlier `Button` call keeps the same behaviour.

## Current identity and support

The current clients install as OpenSCL4. The Android release ID is `io.github.sckrat.openscl4`; Windows installer/app identity and Linux desktop ID are separate from upstream. Desktop data lives under `openscl4/` in the platform configuration directory; Android uses its own application sandbox. There is no automatic data import from OpenSCQ30. See [ADR 0003](../adr/0003-separate-application-identity.md).

Report fork problems to [OpenSCL4 Issues](https://github.com/SckraT/OpenSCL4/issues), and submit translations as pull requests to this repository. Upstream stores, translation hosting, signing keys and the upstream maintainer's email are not this fork's distribution or support services. The inherited GitHub funding configuration has been removed rather than representing the upstream author's sponsorship as funding for OpenSCL4.

## Documentation snapshots

The [accepted plan](../cross-platform-release-plan.md) and [implementation log](../implementation-status-2026-10-19.md) retain earlier observations and measurements as dated history. Read their status notes and latest sections; older paragraphs about source state, signing preparation or unbuilt packages are not claims about the current checkout. The current operational instructions are [the release guide](../build-release.md) and its platform guides.
