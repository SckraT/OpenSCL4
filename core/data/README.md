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

## A3931 and A3935 state reference

[a3931-a3935-state-reference.json](a3931-a3935-state-reference.json) records the
inherited device-faker responses for commands `01 01` and `01 05` at the
repository revision `1791f151`. The faker config is
[`tools/soundcore-device-faker/devices/a3931.toml`](../../tools/soundcore-device-faker/devices/a3931.toml)
and both models share the driver. The file SHA-256 is
`6e24ed7ea049972c2c10c6be81b1a5119e77b5c1d94819b25c379e21cee60223`.

Its `01 01` state body is 44 bytes: TWS status at 0, two five-step battery
levels at 2, the eight-band equalizer preset at 6 and both channels at 8–23, the
twelve button-configuration bytes at 24–35, the sound modes at 36–39, side tone
at 40, touch tone at 41 and auto power off at 42–43. The faker config carries the
synthetic MAC `00:00:00:00:39:31`; the state body itself has no device or peer
identifier. The frame checksum is recomputed.

The `01 05` identity body is ten firmware bytes (`00.00` twice) followed by the
sixteen-byte serial. The faker's all-zero serial is replaced with the synthetic
model-prefixed `3931TEST00000000` or `3935TEST00000000` value, and each frame
checksum is recomputed. The state is identical for both public codes because the
A3931 driver reads the code from the separate identity response.

The eight-band equalizer write is `02 83`: it carries the preset, both channels
and the DRC-applied curve of each channel. The custom frame uses preset `FEFE`
and `[-60, 60, 23, 40, 22, 60, -4, 16]` in both channels; the DRC echo
`6D 85 74 7E 74 82 72 7C` was generated by the legacy `set_equalizer_with_drc`
builder. The `06 81` cycle keeps the other three sound-mode bytes and the
four-byte `06 81` body is identical to the A3028 family's. The `01 86`
auto power off write keeps the previous duration index when it disables the
feature. **No physical A3931 or A3935 capture exists** for these sessions; the
virtual transport replays the reference bodies with their checksums recomputed.

The state body starts with the legacy TWS status: the host-device byte at 0 and
the connected flag at 1. The reference body reports the earbuds connected
(`00 01`). The legacy `equalizer_with_drc_tws` registration makes the equalizer
unavailable while the pair is disconnected, so the new session keeps the flag in
the confirmed snapshot and rejects an equalizer write with one earbud, both when
the command is accepted and again on the fresh state before the frame. The
disconnected test variant is produced by editing this documented byte; a
physical capture of the disconnected state would replace that derivation.

Both `02 83` channels are decoded, and a write is confirmed only when each
channel reports the requested curve. The public `equalizer` field stays the
first confirmed channel, matching the legacy `volume_adjustments_channel_1`
projection. A read-back that changed only the first channel is a typed mismatch
and never `Applied`.

The separate `01 05` response selects the public code from its serial and is
also the only source of the two firmware versions: the `01 01` state carries
neither a serial nor firmware bytes. The session reports the firmware versions
from the identity response and keeps the serial redacted.

Gesture configuration (`04 81`), reset (`04 82`) and touch tone (`01 83`) are
ported. The button body is the legacy `[side, button_id, action]`: the enablers
are double press (button id 0), long press (1) and single press (2), and the
double/long action byte packs the connected id in the low nibble and the
disconnected id in the high nibble. A write changes the half the fresh state's
TWS flag selects and keeps the other half as reported; the read-back compares
that half only. The reference state reports every button disabled, so the
positive tests derive an enabled variant by editing the documented enabled byte.
A button the confirmed state reports disabled is refused before the frame with a
typed `ButtonUnavailable`: enabling it takes the separate `04 83` frame, a
multi-write sequence the single-write session contract does not express, so the
matrix keeps that blocker. Touch tone is the one-byte `01 83` body; an
unrecognized flag byte decodes as unavailable and refuses the write before the
frame. The reset has no readable setting: only an actual `04 82`
acknowledgement accepts it, and a missed acknowledgement is a typed
`Unconfirmed` even when a state read follows.

The outbound `04 81`, `04 82` and `01 83` frames and the empty
acknowledgements in [the reference file](a3931-a3935-state-reference.json) are
derived from the legacy builders and `Outbound::ack()`; the state bodies are the
fixed reference frames. The A3931 state carries a side-tone byte, but the legacy
driver registers no side-tone setting and defines no write body for it, so it
remains an unexposed state field.

## A3933 and A3939 state reference

[a3933-a3939-state-reference.json](a3933-a3939-state-reference.json) records the
inherited device-faker responses for command `01 01` at the repository revision
`1791f151`. The configs are
[`a3933.toml`](../../tools/soundcore-device-faker/devices/a3933.toml) and
[`a3939.toml`](../../tools/soundcore-device-faker/devices/a3939.toml); they share
the driver and their state bodies are byte-identical. The file SHA-256 is
`a539cf5ede757cac2ddf43985fa6293606c5eaab2c2ddd38e6786b943f469417`.

The 132-byte body carries TWS status at 0, two five-step battery levels at 2,
both firmware versions at 6–15, the serial at 16–31, the equalizer preset at 32
and both ten-band channels at 34–53, the age range at 54, the 48-byte hear-id
block at 55–102, the twelve button-configuration bytes at 103–114, the ambient
sound-mode cycle at 115, the sound modes at 116–119 and the optional extra fields
at 120–131: touch tone 122, wearing detection 123, gaming mode 124, case battery
level 125, device color 127 and wind-noise detection 128.

The faker configs carry the synthetic MACs `00:00:00:00:39:33` and
`00:00:00:00:39:39` and an all-zero serial. Each published variant replaces the
full serial at body offsets 16–31 with the synthetic model-prefixed
`3933TEST00000000` or `3939TEST00000000` value and recomputes the checksum. The
`01 01` body without the optional extra block is documented by the legacy parser
as 122 bytes; that layout reports no gaming mode and no case level. The reference
carries the 132-byte form.

The ten-band equalizer write is `02 81` with the preset and both channels. The
custom frame uses preset `FEFE` and `[-60, 60, 23, 40, 22, 60, -4, 16, 0, -120]`;
the TrebleReducer frame uses preset `0015` and its legacy ten-band values. The
gaming-mode write is the one-byte `01 87` body from the legacy flag module.
**No physical A3933 or A3939 capture exists** for these sessions; the virtual
transport replays the reference bodies with their checksums recomputed.

The state body starts with the legacy TWS status: the host-device byte at 0 and
the connected flag at 1. The reference bodies report the earbuds connected
(`00 01`). The legacy `equalizer_tws` registration makes the equalizer
unavailable while the pair is disconnected, so the new session keeps the flag in
the confirmed snapshot and rejects an equalizer write with one earbud, both when
the command is accepted and again on the fresh state before the frame. The
disconnected test variant is produced by editing this documented byte; a
physical capture of the disconnected state would replace that derivation.

Both `02 81` channels are decoded, and a write is confirmed only when each
channel reports the requested curve. The public `equalizer` field stays the
first confirmed channel, matching the legacy `volume_adjustments_channel_1`
projection. A read-back that changed only the first channel is a typed mismatch
and never `Applied`.

The new session does not expose hear id. Gesture configuration, reset, touch
tone, wearing detection and the ambient sound mode cycle are ported through the
same legacy formats as the A3931 pair: the `04 81` button body
`[side, button_id, action]` over the common button table at body offsets 103–114,
the acknowledgement-only `04 82` reset, the one-byte `01 83` and `01 81` flags,
and the one-byte `06 82` cycle whose low three bits are noise canceling,
transparency and normal at body offset 115. Double and long actions pack the
connected id in the low nibble and the disconnected id in the high nibble; a
write changes the half the fresh state's TWS flag selects and a read-back
compares that half only. Touch tone and wearing detection live in the optional
extra fields at 122 and 123: the 122-byte layout reports them as unavailable and
refuses the writes before the frame, while the cycle remains readable and
writable at 115 in both layouts. An unrecognized flag or cycle byte decodes as
unavailable and refuses the write before the frame. A button the confirmed state
reports disabled is refused with a typed `ButtonUnavailable` because enabling it
needs the separate `04 83` frame, which the single-write session contract does
not express; the matrix records that blocker. The outbound frames and empty
acknowledgements in [the reference file](a3933-a3939-state-reference.json) are
derived from the legacy builders and `Outbound::ack()`.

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
