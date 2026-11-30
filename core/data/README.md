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

## A3953 pilot state

[a3953-pilot-state.bin](a3953-pilot-state.bin) is the 158-byte `01 01` body from
the legacy A3953 driver's `parses_known_packet` capture
([driver](../../lib/src/devices/soundcore/a3953.rs), capture of firmware 03.23).
There is no separate JSON export; the capture is checked in as the legacy test's
byte array.

The capture already carried the device's own serial at body offsets 16–31. This
fixture substitutes the synthetic `3953TEST00000000` serial at the same offsets
and recalculates the checksum. The resulting 168-byte frame SHA-256 is
`93f3b67b545bc4c8a2a8e12c93380d3c526a266056af805d8e1f41310fa13d13`.

The state carries both earbud batteries and the case battery on the five-step
scale at body offsets 2, 3 and 136, firmware 03.23 at offsets 6–15, the normal
sound mode with its five controls at offsets 121–126, spatial audio at offsets
146–148 (disabled, fixed, music) and press sensitivity 0 at offset 155
([parser](../../lib/src/devices/soundcore/a3953/packets/state_update.rs)).
The identity response reuses the shared dual-firmware layout: 03.23 for both
earbuds and the masked serial. Its 36-byte frame SHA-256 is
`54f4ed24705136024737692a894ddc5d3e07747822ff885bcba24441f3b03c65`.

## A3953 spatial audio, press sensitivity and equalizer writes

The write formats are the legacy driver's own builders
([spatial and press modifiers](../../lib/src/devices/soundcore/a3953/modules), [equalizer builder](../../lib/src/devices/soundcore/a3953/packets/set_equalizer_configuration.rs)).
The session reference test sends these frames and compares them byte for byte
([test](../crates/session/tests/a3953_a3957.rs)).

| Operation        | Outbound body                                   | Frame SHA-256                                                      |
| ---------------- | ----------------------------------------------- | ------------------------------------------------------------------ |
| Ambient normal   | `02 30 00 00 01 01` on `06 81`                  | `9d00bfe83541450e4679f680ced1d770355b2d48de66cfd741f2b0412d475dc0` |
| Ambient ANC      | `00 30 00 00 01 01` on `06 81`                  | `dd8dd1f47843e2a4ed2b9977c0d0f73217bb88b2ec9e2806223840b635b17f33` |
| Spatial on       | `01 01 00` on `10 81`                           | `8b4a1389ad7d8908f3d75b7dd3c93c287e6b4cb883d4149ff3fe651313a03d87` |
| Spatial off      | `00 01 00` on `10 81`                           | `be785201701d6c0217184b00a4bbac0e00a47d8fe048b743285b8bd9b18a7254` |
| Spatial content  | `00 01 01` on `10 81`                           | `bd2fc9ed20999b380b7a0ab9e5c9156281b8372c838ee0d145e900c46ae185d1` |
| Press 3          | `03` on `04 85`                                 | `d004fdd2fa867321b6400a052ce0d0a75537effe97691c13aed6eb76e6d371db` |
| Custom equalizer | preset `FE FE`, captured hear-id, 8 bands twice | `eed04c12b628ec81f365e1d8eaeb839e0d1ffe9e4a1624c5ded28a5946255c98` |

The after-state replies apply only the documented effect: the sound-mode block,
the three spatial controls, the press-sensitivity byte, or the preset and
ten-band curve at body offsets 32–53. The custom curve is
`[60, -60, 60, -60, 60, -60, 60, -60, 0, 0]` with preset id `FEFE`, the sixteen
bands of the legacy `sets_custom_equalizer` test. The resulting state reply has
frame SHA-256
`ee1431c67c6a2503faf4ee3dfad7ef5a1a8b21b559b332512b346cee2ab0f2ba`.

The session request for spatial audio is `SpatialAudioWrite { enabled, mode }`,
the same shape for every model. The driver keeps the content mode from the fresh
state and selects the `10 81` command; the disabled pilot capture answers an
enable with the fixed/music controls it reports. Both directions are confirmed
by a fresh state reply: a reply that still reports the previous enabled flag is a
typed mismatch, not `Applied`.

The content profile is a separate model setting
([legacy handler](../../lib/src/devices/soundcore/a3953/modules/spatial_audio/setting_handler.rs))
and a separate command here. `SetSpatialAudioContent` keeps the enabled flag and
the stage mode of the fresh state and changes only the third documented byte; the
reference test also preloads a fresh reply whose controls differ from the
confirmed snapshot (`01 02 01` on `10 81`, frame SHA-256
`56d29a943c04035e0971f96fcceb928830bee9ff94fe7928663a7c2ab35e1c5f`) and checks
that the write echoes them. The write is confirmed only by a read-back that
reports all three controls of that plan; a reply that still reports the previous
profile is a typed mismatch, not `Applied`. An unknown content byte decodes the
whole spatial block as unavailable (`None`), so no `10 81` frame is sent for a
write that could not be confirmed. Press sensitivity is confirmed the same way; a
value outside the documented 0–4 scale is rejected before any frame is sent.

The state carries two equalizer channel slots at body offsets 34–53. The capture
reports the first channel (`120` raw for the eight exposed bands) and leaves the
second absent. The `03 87` body repeats the requested curve for both channels, so
a confirmed write requires **both** channels in the read-back: a reply that
changed only the first channel is a typed mismatch, not `Applied`. Equalizer
writes are also unavailable while the earbuds are not paired
(`tws_connected == Some(false)`, state body offset 1, legacy `*_tws`
registration). The check runs when the command is accepted and again on the
fresh state before the write; an unavailable state sends no `03 87` frame.

The ambient sound prompt flag and the remaining shared flag modules are not
exposed by the session yet, so their single-byte `10 83` write is not part of
this reference.

## A3957 pilot state

[a3957-pilot-state.bin](a3957-pilot-state.bin) is the 154-byte `01 01` body from
the legacy A3957 driver's `with_liberty5_packet_from_issue_226` capture
([driver](../../lib/src/devices/soundcore/a3957.rs), Liberty 5 firmware 03.90
from issue #226).

The capture carried the device serial at body offsets 16–31. This fixture
substitutes the synthetic `3957TEST00000000` serial and recalculates the
checksum. The resulting 164-byte frame SHA-256 is
`fe4d3bfe31b9189f4341fbd6adf654201ec099a36cb22d33e30b39aba3386230`.

The state exercises the model's charging formats: both earbuds and the case use
the ten-level scale with a one-level offset, so raw 8 displays as 9/10 and raw 2
as 3/10 ([battery configuration](../../lib/src/devices/soundcore/a3957.rs)).
It also carries firmware 03.90 at offsets 6–15, the noise-canceling sound modes
at offsets 119–125 (manual strength 5, transportation plane), gaming mode off at
offset 146, the equalizer preset at offsets 38–39 and its channels at 40–59, and
the spatial-audio-like immersive byte at 136
([parser](../../lib/src/devices/soundcore/a3957/packets/inbound/state_update.rs)).
The identity response follows the shared dual-firmware layout; its 36-byte frame
SHA-256 is
`64c88a0e230256973f12a348e4061a798af3807bdb4cb8706f653faf3766d19e`.

## A3957 gaming mode, ambient mode and equalizer writes

The gaming flag is the shared one-byte flag on `10 85`
([module](../../lib/src/devices/soundcore/a3957/modules/flag.rs)), the sound
mode step is the legacy seven-byte `06 81` body
([structures](../../lib/src/devices/soundcore/a3957/structures/sound_modes.rs)),
and the equalizer builder is the A3957-specific `03 87` body
([outbound](../../lib/src/devices/soundcore/a3957/packets/outbound.rs)).

| Operation            | Outbound body                                   | Frame SHA-256                                                      |
| -------------------- | ----------------------------------------------- | ------------------------------------------------------------------ |
| Gaming on            | `01` on `10 85`                                 | `2b2973815f577b2405710499937dfaa2b519cf65b14e4323c58a621f5e0ec007` |
| Ambient transparency | `01 50 00 00 00 00 00` on `06 81`               | `380f30f474f16eb82364aa719a13d39c95ce19ec6b3ec0be9f273d0cf6494826` |
| Ambient noise cancel | `00 50 00 00 00 00 00` on `06 81`               | `78aa18fc417802642f0714a864c61ad635562a24935521144be76b1af3c95b39` |
| Custom equalizer     | preset `FE FE`, captured hear-id, 8 bands twice | `c436dc495c1bb32ca2f8a8aa79dc9e8cb5e6b5090188e9647c79c166b1a0a741` |

The gaming after-state sets offset 146 to one; its frame SHA-256 is
`47fff677fbaac9be4fb83c20af547a829e9cabb1bf068d5147416faf91bc4e63`. The
ambient after-state sets offset 119 to one (transparency); its frame SHA-256 is
`a994ed0bee76dc5cc4441a516dc2586dc84cbc6e205c17b4e4da89b6ec85bbfa`. The
equalizer after-state sets offsets 38–59 and has frame SHA-256
`f98848da355607750ca198c9f1692ffaf52d39a95204023f782eb42a3b48724b`.

The seven-byte ambient body is the legacy `SoundModes::bytes()` serialization:
the acoustic controls (manual/adaptive strength, transparency, noise-canceling
mode, wind, sensitivity, transportation) keep their confirmed values with the
legacy clamps, and only the ambient byte changes. The legacy migration planner
treats an ambient change as a root transition, so it plans exactly one step
([planner](../../lib/src/devices/soundcore/common/modules/sound_modes_v2/migration_planner.rs)).
The session confirms the step by a fresh state reply that reports the requested
ambient mode.

Every other A3957 sound sub-setting needs an ordered migration sequence, so the
single-frame session write cannot express it and the session exposes no command
for it. The legacy driver registers the migration modifier for this model
([module](../../lib/src/devices/soundcore/a3957/modules/sound_modes.rs)); each
planner step is one full seven-byte `06 81` body sent after the previous step's
reply. From the measured state (noise canceling, manual mode, strength 5) the
derived plans below would be (body bytes are offsets 119–125):

| Sub-setting                | Required plan                                                                                                                                                                     |
| -------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Noise-canceling mode       | One step changing byte 3 while ambient is noise canceling; from transparency or normal, first switch ambient (byte 0), then the NC-mode byte.                                      |
| Manual strength (1–5)      | One step changing byte 1's high nibble while ambient is noise canceling and the NC mode is manual (the measured state); two steps when the NC mode is adaptive or transportation; three from transparency or normal. |
| Adaptive sensitivity       | Two steps from the measured state (byte 3 to adaptive, then byte 5); three from transparency or normal (byte 0, byte 3, byte 5).                                                  |
| Transparency mode          | One step changing byte 2 while ambient is transparency; two steps from the measured state or from normal (ambient byte 0 first, then byte 2).                                     |
| Transportation mode        | Two steps from the measured state (byte 3 to transportation, then byte 6); three from transparency or normal (byte 0, byte 3, byte 6).                                             |
| Wind-noise suppression     | One step changing byte 4's low bit while ambient is noise canceling or transparency (the measured state); two steps from normal (ambient to noise canceling first).               |

The blocker: those plans are what the legacy planner would emit, not recorded
frames. The legacy tests for this model cover only the state read and the
gaming-mode write; the planner is property-tested on a different seven-slot
test-local structure, and no capture or fixture contains the ordered seven-byte
`06 81` bodies of a sub-setting transition or the replies that follow each step.
The shared `06 81` acknowledgement (`09 FF 00 00 01 06 81 0A 00 9A`) is only a
controller-test fixture, not a measured per-step reply. A session operation would
also need a multi-step write contract — one accepted command, several ordered
frames, an acknowledgement between them, and a final read-back — which the
single-frame `Applied` path does not express. These sub-settings therefore stay
`parityPending` (`a3957_sound_modes` in the matrix) with the plans above as the
blocker; the session emits no sequence for them.

The equalizer state also carries two channels, at body offsets 40–59, and the
capture reports only the first one. As for A3953, a confirmed `03 87` write
requires both channels in the read-back, and equalizer writes are unavailable
while the earbuds are not paired (state body offset 1); the check runs at
command acceptance and again on the fresh state before the write, and no
`03 87` frame is sent in that case.
