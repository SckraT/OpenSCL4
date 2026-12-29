---
name: use-openscl4-ui-kit
description: "Use when creating or changing the OpenSCL4 desktop Slint window in desktop/ui: a page, a dialog, a shared component, a theme token, a responsive layout, an accessibility state, a model-sent message or a translatable string. Also use for a UI layout or visual regression, for the window's UI Automation evidence, and before claiming a desktop UI change is done."
---

# OpenSCL4 UI kit workflow

`desktop/ui/UI_KIT.md` is the design-system contract (tokens, components, states, adaptivity, localization sources,
screens). `desktop/ui/GUIDE.md` is the implementation procedure. `desktop/ui/SOURCE.md` records the SoundcoreNext
donor, its licence and what did not cross. Read the contract and the source record before editing the window, then
read the whole component you are changing.

## 1. Find the layer and reuse before adding

- Colour, size and type come from `Theme` (`desktop/ui/theme.slint`). Dimensional tokens already include
  `Theme.content-scale`; never multiply one by the scale again.
- Reuse `desktop/ui/components/basics.slint`, `settings.slint`, `select.slint`, `range_slider.slint`,
  `modes.slint` and `ScrollArea` before adding a component. Extend a shared component only when the pattern is
  genuinely reusable; keep page-specific domain components beside their page.
- Add no third-party UI framework and no page-local copy of a button, field, panel, metric, status or dialog.
- In a managed layout, use `alignment`/`cross-axis-alignment`, not a manual child `x`/`y`. A settings row is a flow:
  the divider is the first layout child and the height comes from the content.
- A grid child gets an explicit cell size; a long label wraps or elides inside it and never widens the window.

## 2. Render state, keep behaviour in Rust

- The view renders `AppState` and asks through `Actions`; it never reaches the device, storage or the shared client
  rules. Availability, grouping, battery, sound-mode scales, equalizer validation, presets and quick-toggle rules
  live in `lib/src/client/` (ADR-0001) and in the desktop backend.
- Render confirmed values from the device. For readable writes, show `Applied` only after a fresh matching response.
  For an ACK-only action, `Accepted` confirms receipt and the actual value stays unknown. For `Unconfirmed`, preserve
  the last confirmed state and describe the uncertainty. Distinguish refusal before transmission from loss of confirmation.
- Keep each pending action and retry tied to its request and connection. A window banner can outlive a tray notice.
  Follow [actions across surfaces](../../../docs/agents/testing-standards.md#actions-across-surfaces) when either changes.
- Keep callbacks compatible with `desktop/ui/types.slint`; add backend handling and tests when behaviour changes.

## 3. Translate through the right source

- Static window text is a `@tr` source and needs a non-empty translation in every language document
  `desktop/translations/<language>/LC_MESSAGES/openscq30-desktop.po`.
- A sentence the model composes is a `UiMessage` key resolved by `Messages.text` (`desktop/ui/messages.slint`), with
  the key and constructor in `desktop/src/messages.rs`; Rust never carries the English sentence. A translatable word
  quoted inside the sentence is a second key (`subject.*`, a shared setting id, `reason.*`).
- A name or value the device supplies goes through `LocalizedText` by its stable id or displayed value; a protocol
  identifier or product name is not translated.
- Add the `.po` entry in the same change, keep the source's placeholders, line breaks, plural forms and operating
  system names, and remove a translation the window no longer uses.

## 4. Build accessible, adaptive UI

- Declare the state the control already draws: `accessible-enabled` for a disabled-capable control,
  `accessible-checkable` before `accessible-checked`, `accessible-value`/minimum/maximum/step for a slider, and an
  accessible label for every icon-only control and input. A display is not a button.
- Preserve pointer and keyboard activation, focus indication, disabled behaviour and scroll reach. Compose with
  `ScrollArea` and bind the content width to `visible-width`.
- Check the window at its minimum size (800×600), its default size (1280×820), both themes and the 100/110/125 %
  content scales, with long translated text (Russian is maintained here). A raised content scale drops grid columns
  instead of squeezing labels.
- Do not assume one window width or one language, and do not copy the previous
  comparison stand `desktop/ui/pilot.slint` into the window.

## 5. Verify and record

Before any UI Automation run, build from the reviewed source revision. Record the source SHA and the executable's
SHA-256 before launching it. Use that same file for both languages. If the binary changes, repeat the affected runs
and label evidence with the hash of the binary actually tested.

1. For shared actions, exercise both handlers and the [tray checks](../openscl4-checks/SKILL.md#windows-tray) where applicable.
   Add or update the model/backend tests for a behavioural change, and a headless component test in
   `desktop/src/accessibility.rs` for a new accessibility binding or layout invariant.
2. Run, from the repository root:
   `cargo fmt --all --check`, `cargo test --locked -p openscq30-desktop`,
   `cargo clippy --locked -p openscq30-desktop --all-targets -- -D warnings`.
   Add `-p openscq30-lib` to the last two when a shared client rule changed.
3. Run the translation test (`cargo test --locked -p openscq30-desktop --test translations`); it lists every
   missing, empty, unused or mismatched source.
4. Drive the changed screens through UI Automation in English and Russian.
   `pwsh scripts/pilot-app-check.ps1 -Language en -EvidenceSet <issue> -ExePath <debug>/openscl4.exe` for the closed
   pilot, or the same command with `-ReleaseWindow` for the release window's default start, and the same
   with `-Language ru`. Read the checked/selected state in the accessibility tree, not only the screenshots.
5. For a changed screen, regenerate evidence on the integrated tree before claiming acceptance. Keep screenshots
   with the run in `.local/uia/<run>` or a dedicated `-OutDir`. Save scrubbed UIA and Windows gate logs in `docs/evidence/`
   and follow the [archive and retention procedure](../../../docs/evidence/screenshots.md#new-runs).
6. Update `UI_KIT.md` when a contract changes, `GUIDE.md` when the procedure changes and `SOURCE.md` when an
   adapted file changes materially. Run `python -m unittest discover -s scripts/tests -v` (`python3` on Linux) when documentation,
   scripts or the skills changed.
7. Report automated checks separately from real-device acceptance. A virtual device, a UI Automation run, a
   screenshot or a software renderer never proves that hardware applied a write or recovered a link.

Done when every check above passes on the changed tree and the evidence set names that revision.

## Origin

Adapted from SoundcoreNext `v2.0.0` (`.agents/skills/use-soundcore-ui-kit/SKILL.md`,
`c1bf3e6881d2806972bf1fbe7f52fd5589997462`), GPL-3.0-or-later, Copyright (C) 2026 Soundcore research contributors.
The workflow was rewritten for this window; the donor's tools and screens it refers to are not part of OpenSCL4.
See `desktop/ui/SOURCE.md` and `docs/history/upstream.md` for the full record.
