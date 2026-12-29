# #356: card-to-scrollbar gap on the merged wave-4 tree

Historical screenshot paths and filename patterns refer to the [UIA archive](screenshots.md).

#356 reports the page scrollbar sitting too close to the cards on the device section pages (Controls, Comfort,
Connections) while the sound pages (Sound mode, Equalizer) keep a visible gap, and names the section pages' nested
`ScrollArea` as the suspected cause. The merged wave-4 tree carries #355, which gives the section pages their content
height and lets the window's own `ScrollArea` own the overflow — the nested `ScrollArea` is gone
(`desktop/ui/pages/sections.slint`). This measurement checks the reported difference on that tree. It changes no
product or test file; #356's own fix, if one is still needed, stays with its branch.

## Method

The measurement drove the release window (the default start, the legacy controller) of the debug binary the gate and
the wave-4 UI Automation runs used (SHA-256
`5C24BBAAE40206DB4A76606BA128B65F3BACA796A81EA73458DD5C0829DAE07E`, 118,141,952 bytes) with the debug-only
`OPENSCQ30_DEMO=A3954` and `OPENSCQ30_PAGE=<page>` seams, on a fresh configuration per run: English, the light theme,
the application content scale 100/110/125 %, no tray and `closeToTray = false`. Two window sizes were measured: the
preferred 1280×820 and the minimum 800×700 logical client size.

For each run the window was resized to the size, the page's own heading was read from the accessibility tree and the
window title, and a `PrintWindow` capture was taken at the host's 125 % display scaling. From the capture, in physical
pixels:

- **Scrollbar thumb:** the idle thumb is the 4 px `Theme.line` line the window's `ScrollArea` draws in the 12 px
  gutter at the window's right edge. Its left column is the first dark line-coloured column in the rightmost 24 px of
  the client area.
- **Card right edge:** the rightmost panel/card pixel in the page area, matching `Theme.surface` (white) or the sage
  card (`#e7eedd`), read from the page's rows and taken as the maximum over them.
- **Gap:** thumb left − card right, in physical pixels; the logical value divides by the host's 125 % scaling (1.25).

A page whose content fits the window draws no thumb (`bar-visible` is false); those runs report the bar as hidden and
the card edge alone, because there is no bar to measure. No MAC address, device address, serial number or machine path
is part of the captures or this record.

## Results: preferred 1280×820 window

| Content scale | Page        | Bar                             | Thumb left (physical px) | Card right (physical px) | Gap (physical px) | Gap (logical px) |
| ------------- | ----------- | ------------------------------- | ------------------------ | ------------------------ | ----------------- | ---------------- |
| 100 %         | Controls    | shown                           | 1597                     | 1563                     | 34                | 27.2             |
| 100 %         | Comfort     | shown                           | 1597                     | 1563                     | 34                | 27.2             |
| 100 %         | Connections | hidden (page fits)             | —                        | 1563                     | —                 | —                |
| 100 %         | Sound mode  | hidden (page fits)             | —                        | 1563                     | —                 | —                |
| 100 %         | Equalizer   | shown                           | 1597                     | 1563                     | 34                | 27.2             |
| 110 %         | Controls    | shown                           | 1597                     | 1560                     | 37                | 29.6             |
| 110 %         | Comfort     | shown                           | 1597                     | 1560                     | 37                | 29.6             |
| 110 %         | Connections | hidden (page fits)             | —                        | 1560                     | —                 | —                |
| 110 %         | Sound mode  | hidden (page fits)             | —                        | 1560                     | —                 | —                |
| 110 %         | Equalizer   | shown                           | 1597                     | 1560                     | 37                | 29.6             |
| 125 %         | Controls    | shown                           | 1597                     | 1555                     | 42                | 33.6             |
| 125 %         | Comfort     | shown                           | 1597                     | 1555                     | 42                | 33.6             |
| 125 %         | Connections | hidden (page fits)             | —                        | 1555                     | —                 | —                |
| 125 %         | Sound mode  | shown                           | 1597                     | 1555                     | 42                | 33.6             |
| 125 %         | Equalizer   | shown                           | 1597                     | 1555                     | 42                | 33.6             |

In every run the thumb is at the same window gutter column (1597) and the rightmost card ends at the same column for
the same content scale (1563 / 1560 / 1555), whether the page is a device section page or a sound page. Wherever the
bar is drawn, the card→bar gap is identical across the five pages: 34 physical px at 100 %, 37 at 110 % and 42 at
125 % (27.2 / 29.6 / 33.6 logical px). The widening is the page padding's own content-scale rule (28 px × the
content scale at this width); the thumb's offset inside the 12 px gutter does not scale, and the ±1 px left over is
the antialiased card edge in the pixel measurement, not a second bar.

## Results: minimum 800×700 window

| Content scale | Page        | Bar                 | Thumb left (physical px) | Card right (physical px) | Gap (physical px) | Gap (logical px) |
| ------------- | ----------- | ------------------- | ------------------------ | ------------------------ | ----------------- | ---------------- |
| 100 %         | Controls    | shown               | 997                      | 973                      | 24                | 19.2             |
| 100 %         | Comfort     | shown               | 997                      | 973                      | 24                | 19.2             |
| 100 %         | Connections | hidden (page fits) | —                        | 973                      | —                 | —                |
| 100 %         | Sound mode  | shown               | 997                      | 973                      | 24                | 19.2             |
| 100 %         | Equalizer   | shown               | 997                      | 973                      | 24                | 19.2             |
| 110 %         | Controls    | shown               | 997                      | 971                      | 26                | 20.8             |
| 110 %         | Comfort     | shown               | 997                      | 971                      | 26                | 20.8             |
| 110 %         | Connections | shown               | 997                      | 971                      | 26                | 20.8             |
| 110 %         | Sound mode  | shown               | 997                      | 971                      | 26                | 20.8             |
| 110 %         | Equalizer   | shown               | 997                      | 971                      | 26                | 20.8             |
| 125 %         | Controls    | shown               | 997                      | 967                      | 30                | 24.0             |
| 125 %         | Comfort     | shown               | 997                      | 967                      | 30                | 24.0             |
| 125 %         | Connections | shown               | 997                      | 967                      | 30                | 24.0             |
| 125 %         | Sound mode  | shown               | 997                      | 967                      | 30                | 24.0             |
| 125 %         | Equalizer   | shown               | 997                      | 967                      | 30                | 24.0             |

The same rule holds at the minimum window: one bar in the window gutter (column 997), the same card right edge for
every page at a given content scale (973 / 971 / 967), and the same gap wherever it can be measured (24 / 26 / 30
physical px; 19.2 / 20.8 / 24.0 logical px). The page padding there is 20 px × the content scale (the narrow-window
rule), which is why the gap is smaller than in the preferred window.

## Comparison with the pre-#355 tree

The committed screenshots of the branch that predates #355 show the reported difference in the same preferred window
and content scale:

- `docs/images/358-controls-en.png` (device section page, before #355): the page draws its own bar immediately beside
  the card — the thumb occupies columns 1555–1559 and the card's right edge is 1554, a 1 px physical gap.
- `docs/images/358-equalizer-en.png` (sound page, same set): the window bar is at 1597–1601 and the card ends at 1564,
  a 33 px physical gap.

On the merged tree the device pages no longer draw a bar beside the card: their card's right edge is the same as the
sound pages' (1563 at 100 %) and the only bar is the window's at 1597, so the gap is the same 34 physical px. The
device pages gained the 12 px the nested `ScrollArea` used to reserve, and its bar is gone with it.

## Conclusion

- The #356 report is **not reproducible on the merged wave-4 tree**: after #355 removed the section pages' nested
  `ScrollArea`, Controls, Comfort, Connections, Sound mode and Equalizer draw one window scrollbar at the same gutter
  column and keep the same card→bar gap at 100/110/125 %, in both the preferred and the minimum window.
- The cause named in #356 — the section pages' nested scroll area and its different padding — is the code #355
  changed; this measurement adds no change of its own and does not close or reopen the ticket.
- The captures are `docs/images/wave4-356-<page>-<window>-<scale>-en.png` (30 files: five pages × two window sizes ×
  three content scales); the page and the window size are named by the file and visible in the capture's title bar.

