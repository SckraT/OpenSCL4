# Soundcore framing corpus

[conformance.json](conformance.json) contains 503 complete outbound Soundcore frames for framing tests.

## Provenance

The input was `core/data/conformance.json` from SoundcoreNext `v2.0.0`, commit
`c1bf3e6881d2806972bf1fbe7f52fd5589997462`. The source file SHA-256 is
`269ded36ec86eecdc8f2768f97ce27e1c2efaa490ae030ca750bb37f30b38fbf`. It contains 500 settings-builder frames
labelled `settings-frames.csv` and three measured A3062 sound-mode frames labelled
`a3062-anc-modes.json`. [Source inventory](https://github.com/SckraT/OpenSCL4/issues/135#issuecomment-7132811721)

Copyright (C) 2026 Soundcore research contributors. Licensed under GPL-3.0-or-later
under the terms of [the repository license](../../LICENSE.txt).

## Privacy review

Each record was checked against its reviewed source label, command and payload width.
The 500 settings-builder payloads carry one to four bytes of settings data. A raw
six-byte Bluetooth address or 16-byte Soundcore serial cannot fit in those fields.
The `0B 84` command in the corpus carries a one-byte enable flag. The related
commands that take a Bluetooth address are absent. [MAC-bearing command layouts](../../lib/src/devices/soundcore/common/packet/outbound/dual_connections.rs) · [Serial number layout](../../lib/src/devices/soundcore/common/structures/serial_number.rs)

The three six-byte payloads are `06 81` sound-mode selections. All six bytes match
the measured A3062 command builder at the source revision. The mode byte matches
the label, and the remaining fields encode sound-mode controls. [A3062 layout](../../lib/src/devices/soundcore/a3062/structures.rs)

The export keeps the reviewed record labels, basenames and frame bytes. Its
top-level source and selection strings were replaced with a revision reference
and a description of the framing scope.

## Integrity check

All 503 frames are unique and retain their original order. They span 36 labels,
26 commands and eight command groups. Each little-endian declared length matches
the frame size and each additive checksum matches the preceding bytes. The
SHA-256 of the concatenated decoded frames in file order is
`475919f1ed95f162cd722244919311aa54c6ad787fef2e19601ca643e50b31d6`.

## CI verification

The protocol integration test decodes all 503 records and runs in the Windows
and Linux CI jobs. Run it locally with

```sh
cargo test --locked -p openscl4-protocol --test conformance
```

A failing record is identified by its index and reviewed label. The full corpus
run is part of first-wave acceptance. [First-wave acceptance criteria](https://github.com/SckraT/OpenSCL4/issues/136#issuecomment-7133141246)

## A3954 pilot state

[a3954-pilot-state.bin](a3954-pilot-state.bin) is the 175-byte inbound `01 01`
frame from `core/data/a3954-state.json` at the SoundcoreNext revision above.
The source JSON SHA-256 is `a58f290aedfc9e06de4bec1d63c5d3ac7bdaf4e84ed6724ea2b1bbe509379947`.
The 16-byte device serial and six-byte case serial were masked again at body
offsets 16 and 38. The frame checksum was recalculated. The resulting frame
SHA-256 is `6025c240c672fb296e50b5e84d8bc18f14aa1dcf6809f030bbd6bb447ebad037`.
The virtual transport supplies a synthetic identity response with the A3954
model prefix.

The physical A3954 reports a 31-byte `01 05` identity body. It contains two
five-byte earbud firmware versions, a 16-byte serial beginning with `3954`,
and a five-byte case firmware version. The model tests use a synthetic serial.

The Windows hardware pilot confirmed four-byte `06 81` writes. The body is mode,
position, airplane mode and wind-noise suppression. Normal uses position 6
(`02 06 00 01` with wind-noise suppression enabled), and the pilot's
noise-canceling setting uses position 11 (`00 0B 00 01`). The SoundcoreNext
fixture appended `FF`. With that fifth byte, the hardware run reported the
previous mode after the write. [Windows hardware run](https://github.com/SckraT/OpenSCL4/issues/154)
[SoundcoreNext measurements](https://github.com/SckraT/SoundcoreNext/blob/c1bf3e6881d2806972bf1fbe7f52fd5589997462/core/data/a3954-sound-modes.json)

## A3062 pilot state

[a3062-pilot-state.bin](a3062-pilot-state.bin) contains the 105-byte inbound
`01 01` frame from `core/data/a3062-state.json` at the SoundcoreNext revision
above. The source JSON SHA-256 is
`f4a9c23808cad91278a0a8bf85282159b7f93ad3d236c84736638ba068e33ed9`.

The original capture had already masked the serial at body offsets 7–22. This
fixture substitutes a synthetic serial with the model prefix at the same offsets
and recalculates the checksum. The resulting frame SHA-256 is
`1624f62a147f7bf480b560bb5866b084b4c37afca6bbddadaad3225b70ad5ecb`.
The fixture exercises the single battery at offset 0 (raw step 2, displayed as
30% using the existing A3062 scale), firmware 04.39 at offsets 2–6 and normal mode
at offset 69. The payload carries no multipoint peer addresses.
[Source capture](https://github.com/SckraT/SoundcoreNext/blob/c1bf3e6881d2806972bf1fbe7f52fd5589997462/core/data/a3062-state.json)

## A3062 sound-mode read-back

The [noise canceling](a3062-mode-noise-canceling.bin),
[transparency](a3062-mode-transparency.bin), and [normal](a3062-mode-normal.bin)
fixtures are independent 105-byte `01 01` responses captured over RFCOMM on
Space One Pro firmware 04.39 after the corresponding `06 81` writes. The source
JSON SHA-256 is
`f02ca21f9497ad324d5f633efa2671b37cff827ed82ed265ea6de541d78e89e8`.
[Source capture](https://github.com/SckraT/SoundcoreNext/blob/c1bf3e6881d2806972bf1fbe7f52fd5589997462/core/data/a3062-sound-modes.json)

The fixtures replace the already masked serial at body offsets 7–22 with the
synthetic A3062 serial and recalculate the checksum. Concatenated in the order
shown above, their SHA-256 is
`63bf74ff20775569dbd8bc827fdf477c3639a60f7c457adb338b4ccb8b53e205`.
When the virtual device accepts a matching `06 81` body, it copies the mode and
its controls from the corresponding capture into the current state. State reads
keep the device's current EQ curve and other settings.
[Sound-mode commands](conformance.json)

## A3062 equalizer write and read-back

These frames come from the Windows RFCOMM capture on A3062 firmware 04.39 in
`core/data/a3062-eq-custom.json` at the SoundcoreNext revision above. The source
JSON SHA-256 is `0b771d93b50d0a933f24c553bc7ed708128dd7c08ad1cc660d76d7d0386eacc3`.
[Source capture](https://github.com/SckraT/SoundcoreNext/blob/c1bf3e6881d2806972bf1fbe7f52fd5589997462/core/data/a3062-eq-custom.json)

| Fixture                                    | Source field                                | SHA-256                                                            |
| ------------------------------------------ | ------------------------------------------- | ------------------------------------------------------------------ |
| [a3062-eq-write.bin](a3062-eq-write.bin)   | `frame_hex`                                 | `838f3fea1ce46e7912266210f3a1df27aa6144e5e2d24ffe8ede895fdf0ff93d` |
| [a3062-eq-before.bin](a3062-eq-before.bin) | `before_frame_hex` and `restored_frame_hex` | `2b14e731828a86feb817389e911ca12298746257a3dce250877f44205abda775` |
| [a3062-eq-custom.bin](a3062-eq-custom.bin) | `custom_frame_hex`                          | `132a798f9ae46431fc0a2ff86748ddd5bdf8a63f2fe674f7712cd603f168f97c` |

The two `01 01` fixtures substitute a synthetic serial at body offsets 7–22
and recalculate the checksum. The before and restored frames have identical
bytes. The outbound `03 87` frame contains EQ and HearID settings.

The session replay compares the custom write to the captured outbound frame
and confirms both curves from the captured state replies.

## A3028 and A3029 state reference

[a3028-a3029-mode-reference.json](a3028-a3029-mode-reference.json) records one legacy
A3028 driver test whose state carries an A3029 serial prefix. Its `01 01` state
body is 60 bytes: a single battery at 0, the eight-band equalizer at 4–11, the
sound modes at 35–38, firmware `02.30` at 39–43 and a 16-byte serial at 44–59.
The reference replaces the full serial with the synthetic model-specific
`3028TEST00000000` or `3029TEST00000000` value and recomputes the checksum, so
the two published variants exercise the same layout.

The `06 81` cycle preserves the other sound-mode bytes: Normal uses
`02 00 01 00` and ANC Transport uses `00 00 01 00`. The optional 7-byte extra
fields block at body 60–66 (unknown1, touch control, dual connections, auto power
off, and the two prompt tones) is documented by
[the legacy parser](../../lib/src/devices/soundcore/a3028/packets/state_update_packet.rs)
but **no capture of it is recorded**. The 67-byte state used by the session tests
is reconstructed from that legacy layout, not measured over RFCOMM: the tests
append `0x00 0x00 0x00 0x01 0x01 0x01 0x01` to the same body and use it as a
`protocolFixture`. A body without the block reports auto power off as
unavailable. An unrecognized flag or a duration index above 3 is reported as
unavailable, not as a confirmed disabled value.

The eight-band write bodies are the fixed examples from the legacy
`set_equalizer` tests: the custom curve is
`08 EE 00 00 00 02 81 14 00 FE FE 3C B4 8F A0 8E B4 74 88 E6` and the
signature curve is
`08 EE 00 00 00 02 81 14 00 00 00 78 78 78 78 78 78 78 78 4D`.
**No physical A3028 or A3029 capture exists** for these sessions; the virtual
transport replays the reference bodies with their checksums recomputed.

## A3949 pilot state

[a3949-pilot-state.bin](a3949-pilot-state.bin) is a 98-byte `01 01` state response
captured from a P20i. The source JSON SHA-256 is
`e69afee67c36b283420fda162dc0d5b877bf6dd7d188c1ed0336c037e0914af8`.
[Source capture](https://github.com/SckraT/SoundcoreNext/blob/c1bf3e6881d2806972bf1fbe7f52fd5589997462/core/data/a3949-state.json)

The fixture replaces the masked serial at body offsets 16–31 with a synthetic
serial with the A3949 model prefix and recalculates the checksum. Its SHA-256 is
`26b4102a741f34f9bf2ffa85b312231aa45ac3b6c13dff9268303ff592cf64b3`.
The left and right levels are 5 and 4 on the five-step scale at body offsets 2
and 3. Both firmware versions are `14.43` at body offsets 6–10 and 11–15.

## A3949 gaming-mode read-back

[a3949-gaming-off.bin](a3949-gaming-off.bin) and
[a3949-gaming-on.bin](a3949-gaming-on.bin) are 98-byte inbound `01 01` responses
captured over Windows RFCOMM from the paired Soundcore P20i (A3949, firmware
`14.43` on both earbuds) on 2026-11-26. The off frame is the state before and after
the cycle; the on frame followed the measured write
`08 EE 00 00 00 01 87 0B 00 01 8A`, and the mode returned with
`08 EE 00 00 00 01 87 0B 00 00 89`.
[Measurement ticket](https://github.com/SckraT/OpenSCL4/issues/174)

The capture substituted the device serial at body offsets 16–31 with the synthetic
`3949TEST00000000` serial and recalculated the checksums. The frames differ only in
the gaming flag at body offset 71 (`00` off, `01` on) and the trailing checksum
(`D0` off, `D1` on). The SHA-256 of the concatenated off and on frames in that
order is
`fd7324ef5cf2df5203074b59384e9c5a24deae33bc967114082d934294331577`.

The measurement separated the `01 87` acknowledgements from the state responses it
counted. The device kept reporting the previous mode for four state reads before
the on write appeared, 1022 ms after the write, and for five reads before the off
write appeared, 1247 ms after the write. A session test that confirms A3949
gaming-mode writes by read-back must hold its window past both delays.

## D1301 sleep states

[d1301-post-sleep-keep.bin](d1301-post-sleep-keep.bin),
[d1301-post-sleep-pause.bin](d1301-post-sleep-pause.bin) and
[d1301-post-sleep-play-local.bin](d1301-post-sleep-play-local.bin) are 150-byte
`01 01` state bodies captured from a Sleep A30 on firmware `01.91`. They are the
three values the official app offers for switching audio after the device detects
sleep: keep audio (switch disabled), pause audio and play local audio. The source
is the legacy driver test
[`state_update.rs`](../../lib/src/devices/soundcore/d1301/packets/inbound/state_update.rs)
at revision `1791f1518581271f95247272c05903b50df616b0`; each fixture frames the
captured body with the measured command and checksum.

The capture contained the measured serial at body offsets 14–29. Every fixture
replaces it with the synthetic `1301TEST00000000` value and recalculates the
checksum. The six unidentified bytes at offsets 30–35 are zeroed as a precaution
because the block has the width of a Bluetooth address; the legacy parser ignores
them. The resulting frame SHA-256 values are
`5e939a0aa6a74bc6a94be04ec3a85d9bde94d8d56be31293786c4ef223426573` (keep),
`101ad13628d666c80449183a23e716e8c08c60aafb9c361d6f4fe777bdb69bc6` (pause) and
`4e7e88fb85604666c0fd83c1eba70d7ecf822658e988fdd214d1e903560ef3a1` (play local).

The legacy parser reads the left and right levels at body offsets 2 and 3 on the
ten-step scale with offset 1 (both are 9, displayed as 100%), both `01.91`
firmware versions at offsets 4–8 and 9–13, the listening mode at 65, the default
listening mode at 66, the noise canceling flag at 140, the post-sleep action at
144 and its enable flag at 148. The legacy test asserts the values at 144 and 148
for every capture. The three captures also differ at body offset 61 together with
the action; the legacy parser ignores that byte and its meaning is unidentified.
The parser consumes 149 of the 150 bytes, and the reference decoder keeps the
measured length as its confirmed layout. The virtual transport serves the pause
state and has no measured identity response, so the session discovers the model
from this state.

## D1301 sleep reference

[d1301-sleep-reference.json](d1301-sleep-reference.json) records the remaining
D1301 reference data from the same legacy revision. The JSON SHA-256 is
`536232911670031b5486753252f7ebe399a99611fa8ed76a6002a5a19fe13ea7`.
It documents the body offsets, the decoded examples and the captured outbound
alarm frames. The `timerExample` is the `15 03` reply from the legacy
`settings_match_soundcore_app` test: disabled, 30 minutes, unidentified byte `01`
and 60 seconds left. The alarm examples are the two records of the same test and
a changed list that applies the captured `14 81` update of slot 0 to the filled
list; the changed list is derived, while both `14 81` record writes and the
`14 82` delete are captured frames.

| Fixture                                                 | Command    | SHA-256                                                            |
| ------------------------------------------------------- | ---------- | ------------------------------------------------------------------ |
| [d1301-auto-stop-timer.bin](d1301-auto-stop-timer.bin)  | `15 03`    | `514c602360d79debaac860ebb0705169af01a123a21610746f0be59d1f4c759c` |
| [d1301-alarms-empty.bin](d1301-alarms-empty.bin)        | `14 01`    | `907e793686160bdc6b132905a88d8faf6c7575c62dd3b6a34cb7ba322f7014a7` |
| [d1301-alarms-filled.bin](d1301-alarms-filled.bin)      | `14 01`    | `37b4ec25b5858658c7b507cb490be22d60c823d1077c1a273e8a331f5c751b79` |
| [d1301-alarms-changed.bin](d1301-alarms-changed.bin)    | `14 01`    | `d23b25590742cac658b4417a5035dc6cb1bf031ae8f26520cb6b0436906a666e` |
| [d1301-auto-stop-timer-enabled.bin](d1301-auto-stop-timer-enabled.bin) | `15 03` | `bf437d7cec80ce2416ac7dfa50b93b15179cf1a12364f0ce71a5769db8bd9317` |
| [d1301-alarms-after-delete.bin](d1301-alarms-after-delete.bin) | `14 01` | `0b226732f22a439cb7adc8cdd9e226c1a2561613092e9f8bdbd3dcc85c9b318a` |

The alarm writers are the request body builders documented in the legacy
`packets/outbound.rs`. The auto-stop timer write repeats the enable flag, the
little-endian duration and the unidentified byte of the `15 03` reply; the
post-sleep action write keeps the timer fields as the three `FF` sentinels used by
the official app. `SleepControlWrite` keeps the two `15 85` bodies apart. The
model tests in
[`core/crates/models/tests/d1301_reference.rs`](../crates/models/tests/d1301_reference.rs)
decode every fixture and re-encode the captured alarm lists and records.

Two more inbound fixtures are derived from the published captures, not measured:
[d1301-auto-stop-timer-enabled.bin](d1301-auto-stop-timer-enabled.bin) patches the
enabled flag and the 45-minute duration into the timer report, and
[d1301-alarms-after-delete.bin](d1301-alarms-after-delete.bin) removes the last
record of the filled list to model the read-back after deleting slot 1. Their
SHA-256 values are in the table below. The session reads the timer with `15 03`
and the list with `14 01` as separate typed operations, writes the timer with the
timer body of `15 85` and rewrites alarms with `14 81`/`14 82`; every write is
confirmed by a fresh targeted read and returns the confirmed timer or list. See
[`d1301_sleep.rs`](../crates/session/tests/d1301_sleep.rs).
