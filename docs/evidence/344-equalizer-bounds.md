# #344 Desktop: the equalizer chart's right edge

Historical screenshot paths and filename patterns refer to the [UIA archive](screenshots.md).

The verified revision is `b0ffec927`, the code commit of `codex/344-equalizer-bounds` on top of
`345b4ddc23b1ca78d6a967109db88c55cc1268cc` (`master` after the wave-2 merges). The ticket's triage comment chose
variant (a): the drawn region is bounded by the first and the last band's centres, the fill and the curve keep those
edges, and the grid and the guides stop there too; the card itself may stay wider and the visual region is symmetric.
No device data, setting value, equalizer write or stored profile changes.

## Geometry

`desktop/src/equalizer.rs` owns the rule once:

- `chart_inset(count) = 0.5 / count` is the free width on each side of the drawn plot, as a fraction of the chart's
  width. The bands sit in the middle of equal columns, so this is exactly half a column: the plot starts on the first
  band's centre and ends on the last one's.
- 8 bands: the plot is `37.5 .. 562.5` of the 600-unit path box, margins `37.5` units (`1/16` of the width) on each
  side. 10 bands: `30.0 .. 570.0`, margins `30.0` (`1/20`). The band centres themselves do not move.
- The fill closes at the plot's own bottom corners and its top edge walks the same curve segments; the line, the
  fill and the guides use the same two numbers.
- `AppState.eq-chart-inset` publishes the fraction (`desktop/src/app/equalizer.rs` for the release backend,
  `desktop/src/pilot/app_eq.rs` for the modular pilot), and `EqualizerChart` insets the horizontal guides by it:
  `x = width * inset`, `width = width * (1 - 2 * inset)`. Until a backend publishes it the guides keep the old full
  width, so the default is harmless.
- The path box is stretched to the chart's width by the view (`fit: fill`, `viewbox-width: 600`), so the margins are
  fractions of the rendered width and hold at the 100, 110 and 125 % application content scales.

## Automated checks

- `equalizer::tests::the_drawn_region_starts_and_ends_on_the_outer_bands` asserts, for 8 and 10 bands, that both the
  curve path and the fill path start and end exactly on the plot edges (`37.5`/`562.5` and `30.0`/`570.0` in the
  600-unit box), that the margin is one half-column on each side, and that an empty chart draws nothing. The path box
  is the same at every content scale, so these fractions are the whole story.
- The published state is covered headlessly by the existing window tests: `desktop/src/app/mod.rs` (a one-band chart
  publishes `0.5`) and `desktop/src/pilot/app_wiring.rs` (the confirmed eight-band curve publishes `0.0625`).
- The full gate and its output are in `docs/evidence/344-gate-windows.txt`.

## 8 and 10 bands

The release window and the modular pilot both show the shared eight visible bands: `visible_equalizer_bands` maps the
stored eight- and ten-band curves of the measured family to the same eight-band table (the Liberty 4 Pro stores ten
bands and shows eight; the Motion+'s nine-band legacy scale has no visible curve in this window). The on-screen case
is therefore the eight-band chart, and the ten-band case is exercised at the chart function's own seam by the
path-bounds test above. The grid and guide rule is generic in the band count.

## UI Automation: English and Russian

`scripts/pilot-app-check.ps1 -EvidenceSet 344` ran the standard scenario in English and Russian on the debug
`openscl4.exe` built from `b0ffec927` (SHA-256 `5DB81577ED845B152AC1CA1CA59487BB927F2DE586B899B1BAEAF3CE524A6BF2`); it
drives the ordinary `openscl4 --desktop-pilot` window on a fresh configuration with the saved virtual Liberty 4 Pro
record and reads the Equalizer page through the accessibility tree:

| Language | Checks | Passed | Failed | Equalizer screenshots |
| -------- | ------ | ------ | ------ | --------------------- |
| English  | 482    | 482    | 0      | 2                     |
| Russian  | 482    | 482    | 0      | 2                     |

Logs: `docs/evidence/344-app-check-<language>-{checks,uia}.txt`; the two committed page captures per language are
`docs/images/344-equalizer-<language>.png` and `docs/images/344-equalizer-band-<language>.png`. The Equalizer-page
checks are the confirmed eight visible bands, the accessible sliders, the core range, the saved-profile panel and the
confirmed read-back after keyboard changes; the chart itself is an image element in that tree. Both runs had no
keyboard-focus failures. The Russian run was repeated once after a later scenario phase failed to find the device card
under a concurrent local build's load (4 checks in the content-scale phase, none on the Equalizer page); the repeated
run above is clean and is the committed one.

## Content scales and theme: before and after

The standard scenario runs the Equalizer page at the default content scale, so an ad-hoc probe (git-ignored, not part
of the repository) started the same pilot window on a seeded configuration with the application content scale
100/110/125 %, light theme, and 125 % in the dark theme, opened the virtual device and the Equalizer page through UI
Automation, saved the chart and measured the chart image's rectangle against the eight band sliders' centres (UI
Automation screen rectangles, converted to the capture's window-relative physical pixels and divided by the system's
125 % DPI to logical px):

| Scale | Theme | Chart width | Left margin | Right margin | Expected half-column | Screenshot                              |
| ----- | ----- | ----------- | ----------- | ------------ | -------------------- | --------------------------------------- |
| 100 % | light | 582.4 px    | 36.8 px     | 36.0 px      | 36.4 px              | `docs/images/344-chart-100-en.png`      |
| 110 % | light | 559.2 px    | 34.4 px     | 34.4 px      | 35.0 px              | `docs/images/344-chart-110-en.png`      |
| 125 % | light | 524.8 px    | 32.8 px     | 32.8 px      | 32.8 px              | `docs/images/344-chart-125-en.png`      |
| 125 % | dark  | 524.8 px    | 32.8 px     | 32.8 px      | 32.8 px              | `docs/images/344-chart-125-dark-en.png` |

The margins are equal within the UI Automation rectangle rounding (the 100 % readings differ by 0.8 px because the
band sliders' rectangles round to whole pixels), and the chart's own width comes from the page width at that content
scale, not from the path box. The same probe ran on the base revision's debug binary (base `345b4ddc2`, SHA-256
`75AF9F57C9CE08FB77C03014D0D27B21E5084EF76C9E60E9AD7BAB1E039DCEA2`) and produced
`docs/images/344-before-chart-125-en.png`.

A pixel diff of the before/after pair at 125 % / light (same seeded window, same confirmed curve; the probe captured
both at a window origin of 20,10 physical px, so the UI Automation rectangles convert to the capture's coordinates by
subtracting it) isolates the fix exactly:

- The chart's rectangle is `656` physical px wide in both images. Before, the horizontal guides ran over the whole
  rectangle, `x = 460 .. 1115`; after, they run `x = 501 .. 1075`, i.e. `575` px, `7/8` of the chart
  (`656 * 7/8 = 574`).
- The margins are `41` physical px on each side (`501 - 460` and `1116 - 1075`), exactly one half-column
  (`656 / 16 = 41`; `32.8` logical px at the system's 125 % DPI).
- The only changed pixels are `402`, in five one-pixel horizontal runs - one per guide line - at rows
  `344, 396, 454, 503, 553`; `205` changed pixels in the left margin and `197` in the right one. **No pixel inside the
  drawn plot region (`x = 501 .. 1075`) changed**, and nothing outside those five rows changed at all. The band
  centres, the curve, the fill, the sliders and the fields are identical in both captures.

The same diff on the standard scenario's captures at the default content scale (English, dark system theme; before
`docs/images/wave2-equalizer-en.png` from the merged base tree, after `docs/images/344-equalizer-en.png`) gives the
noticeably same result: `444` changed pixels in five rows, the guides moved from `x = 372 .. 1099` (`728` px,
the whole chart) to `x = 418 .. 1054` (`637` px, `7/8`), margins `46` and `45` physical px around the expected
`728 / 16 = 45.5`, and no changed pixel between `x = 418` and `x = 1054`.

## Real device

No physical device was used: the scenario runs the virtual Liberty 4 Pro responder. The change is layout-only - the
curve comes from the same confirmed snapshot and no setting is written - so equalizer read/write acceptance on
hardware is unchanged and stays with the platform owners.
