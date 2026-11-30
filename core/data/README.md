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

## A3947 and A3955 state reference

[a3947-pilot-state.bin](a3947-pilot-state.bin) and
[a3955-pilot-state.bin](a3955-pilot-state.bin) are `01 01` state frames derived
from the legacy driver tests at base `1791f151`, not new hardware captures. The
A3947 body comes from
[the Liberty 4 NC test](https://github.com/SckraT/OpenSCL4/blob/1791f1518581271f95247272c05903b50df616b0/lib/src/devices/soundcore/a3947.rs)
(`with_known_good_packet`) and reports firmware `05.88` on both earbuds. The A3955
body comes from
[the P40i test](https://github.com/SckraT/OpenSCL4/blob/1791f1518581271f95247272c05903b50df616b0/lib/src/devices/soundcore/a3955.rs)
(`with_packet_from_firmware_1_6_1`, the packet from upstream issue 159) and
reports firmware `01.61` on both earbuds.

Both legacy test vectors carry a trailing tail the legacy parser tolerates and
does not map to any field: one byte for A3947 and twelve bytes for A3955. The
published fixtures are the **complete measured responses**, so the confirmed
layout is exactly 159 bytes for A3947 and 155 bytes for A3955 and the retained
tail keeps the layout measured on the device. A response that only carries the
parsed prefix is therefore rejected, and an unverified extra tail stays
read-only instead of being admitted as the measured layout. The original test
vectors keep a real device serial at body offsets 16–31. The fixtures substitute
the synthetic model-specific `3947TEST00000000` and `3955TEST00000000` values at
the same offsets and recalculate the trailing checksum. The resulting frame
SHA-256 values are
`78ac405cbc82c3a29e8771a4543631db6d0a446480fe1fc7658f8ea178c0258f`
(169 bytes) and
`0d56b7d575cf9c9e8b3ec9af02fdddd7554aea828b2477ff1f438876a5cbc44e`
(165 bytes).

The A3947 body layout is the TWS status at 0–1, the two batteries at 2–3, both
firmware versions at 6–15, the serial at 16–31, the equalizer preset at 37–38
and its two channels at 39–58, the hear-id block at 60–107, the eight button
statuses at 109–124, the seven extended sound-mode fields at 126–132, the case
battery at 139, the gaming flag at 143, auto power off at 154–155 and the
remaining flags through 157. The A3955 body layout is the TWS status at 0–1, the
two batteries at 2–3, both firmware versions at 6–15, the serial at 16–31, the
case battery at 37, the equalizer preset at 38–39 and its two channels at 40–59,
the hear-id status and block at 60–108, the eight button action bytes at 110–117,
the seven extended sound-mode fields at 119–125, the ear-canal ANC flag at 132,
auto power off at 139–140 and the remaining flags through 142. Neither device
has a recorded `01 05` identity response, so the session selects both drivers
from the measured state length and serial, like the A3028 family. A body with
the TWS status byte at offset 1 set to zero is a test-only variant of the same
layout: the legacy TWS equalizer module is unavailable while the earbuds are
not both connected, and the session rejects equalizer writes before
transmission.

The seven-byte `06 81` writes change only the field requested by the operation and
echo the other six measured controls. The A3947 Normal body
`02 50 01 00 01 01 03` is the legacy `set_sound_mode_normal` golden value for the
state above. The A3947 gaming write is the one-byte `10 85` body from
[its flag module](https://github.com/SckraT/OpenSCL4/blob/1791f1518581271f95247272c05903b50df616b0/lib/src/devices/soundcore/a3947/modules/flag.rs),
and the P40i immersive-experience write is the one-byte `12 81` body from
[its outbound builder](https://github.com/SckraT/OpenSCL4/blob/1791f1518581271f95247272c05903b50df616b0/lib/src/devices/soundcore/a3955/packets/outbound.rs).
The state does not report the current immersive experience, so no read-back
fixture exists for it.

The extended sound-mode fields are now decoded from the measured layouts. A byte
outside the documented set decodes as `None` (for example an out-of-range manual
or adaptive level), never as the legacy parser's clamped default; an unknown
ambient-mode byte still makes the whole state unusable. The legacy drivers write
a sub-mode one `06 81` step at a time when its migration requirement is already
met, and that single step is what the session ports: transparency mode requires
ambient transparency, noise-canceling mode requires ambient noise canceling,
manual level requires noise-canceling Manual, transportation mode requires
noise-canceling Transportation, the P40i multi-scene mode requires noise-canceling
MultiScene, wind-noise suppression requires noise canceling or transparency, and
environment detection requires noise-canceling Adaptive. The outgoing body is the
full re-encoded block from the legacy `SoundModes::bytes()` formula, written as a
literal in
[the model tests](../../core/crates/models/tests/a3947_a3955.rs) and
[the session tests](../../core/crates/session/tests/a3947_a3955.rs); the write is
confirmed by a fresh state reply whose documented offset carries the requested
value. The parent sub-mode some of these fields need (noise canceling
Transportation for the transportation scenario, Adaptive for environment
detection, ambient Transparency for the transparency sub-mode) is set by patching
the documented sub-mode byte of the same captured frame; those variants are
derived from the captured layout, not separate captures. A read-back that keeps
the old field value is reported as the typed `ExtendedSoundModeMismatch`, never as
applied. The separate P40i `03 90` ear-canal write is ported the same way and
confirmed by the flag at body offset 132.

A field whose parent requirement is not met needs an ordered sequence of `06 81`
steps computed by the legacy migration planner (for example transparency while
the ambient mode is noise canceling first needs an ambient step, then the
transparency step). No legacy golden frame or hardware capture records those
intermediate step bodies or their state replies, so the session returns the
typed `ModelError::AncSubmodeMigration` before sending a frame instead of
imitating the sequence; those variants stay `parityPending` in
[the parity matrix](../../docs/model-parity-1.2.json).

The button configuration of both models has the shared `04 81`/`04 83`/`04 82`
commands and eight buttons with four press kinds. The `04 81` body is derived
from the legacy per-button builder (side, button id from the model's
`BUTTON_CONFIGURATION_SETTINGS`, action byte with the other TWS half preserved)
and is written as a literal in the session tests. The written TWS half follows
the status of the fresh state, so the session tests cover both the connected and
the disconnected half; an unrecognized status byte refuses the write before any
frame. The read-back uses the measured
button block, patched at the documented offsets by the write effect: 109–124 for
A3947 (enabled byte and action byte per button) and 110–117 for A3955 (action byte
per button). A3947 also reports an enabled flag, so a differing enabled half adds
the `04 83` frame after `04 81` as one operation; `None` disables the button with
the legacy `0F` action id. The reset `04 82` has no measured post-reset block, so
its result is `Accepted` only after the empty acknowledgement of the same command
followed by a fresh state read; without the acknowledgement it reports
`Unconfirmed`. No captured acknowledgement or post-reset block exists for either
model, so the acknowledgement form is the shared #137 empty-response contract and
the post-write button block is assembled from the documented write effect rather
than a separate capture.

Both measured states report only the first equalizer channel: the second channel
block at body offsets 49–58 (A3947) and 50–59 (A3955) begins with the absent
marker. The `03 87` write still carries the requested curve twice, and the
session confirms it only when the fresh reply reports the requested curve on
both channels. The both-channel reply in
[the session tests](../../core/crates/session/tests/a3947_a3955.rs) is assembled
by applying the documented write effect to the captured state, not a separate
capture; a reply that updates only the first channel leaves the write
unconfirmed.

## A3947 and A3955 equalizer write reference

[a3947-eq-write.bin](a3947-eq-write.bin) and
[a3955-eq-write.bin](a3955-eq-write.bin) are the 93-byte `03 87` bodies from the
legacy equalizer golden tests
([A3947](https://github.com/SckraT/OpenSCL4/blob/1791f1518581271f95247272c05903b50df616b0/lib/src/devices/soundcore/a3947.rs)
`it_turns_off_hear_id` and
[A3955](https://github.com/SckraT/OpenSCL4/blob/1791f1518581271f95247272c05903b50df616b0/lib/src/devices/soundcore/a3955.rs)
`set_equalizer_with_hear_id_uninitialized_byte_set`). They contain the preset id,
the favorite music genre, both requested channel curves, the hear-id block with
hear-id disabled, the DRC-transformed active curve and a trailing zero. No serial
number or Bluetooth address appears in these bodies, so no masking was needed.
Their SHA-256 values are
`a3acf3adca336dd7b3c5d3e09085183043d870732f94d74637980f89ed87538b` and
`163abaa26844958eb299d980f4eb87ba95ef44fb5a00cde216b7ac9c8a16823f`.

The A3947 golden write uses preset `FEFE`, the curve
`00 01 02 03 04 05 06 07 00 00` in tenths of a decibel and the hear-id fields of
the A3947 state above. The A3955 golden write uses the same preset and the curve
`60 -60 60 -60 60 -60 60 -60 00 00` in tenths of a decibel, and echoes the
absent hear-id profile of its state. The write repeats the DRC curve, which the
models crate ports from the legacy `VolumeAdjustments::apply_drc`. The read-back
state used by the session tests is derived from the same body by applying the
documented effect: the preset id and both channel curves take the written
values, and every other field stays unchanged, with the checksum recomputed by
the frame encoder. Those derived bodies are not separate fixtures.
