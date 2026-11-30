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

## A3936, A3952 and A3968 state references

[a3936-pilot-state.bin](a3936-pilot-state.bin), [a3952-pilot-state.bin](a3952-pilot-state.bin)
and [a3968-pilot-state.bin](a3968-pilot-state.bin) are 153-, 163- and 153-byte inbound `01 01`
frames rebuilt from the legacy test vectors at revision
`7e90bb787a6f7a4f925f1c10a98f48f4b5006413`. No physical capture of the new session exists for
these models: the bodies are the ones the legacy parsers assert on, not frames measured by this
pilot.

| Fixture                                        | Legacy source                                                                                      | State body | Unread tail                       | SHA-256                                                            |
| ---------------------------------------------- | -------------------------------------------------------------------------------------------------- | ---------- | --------------------------------- | ------------------------------------------------------------------ |
| [a3936-pilot-state.bin](a3936-pilot-state.bin) | [`a3936.rs`](../../lib/src/devices/soundcore/a3936.rs) `it_parses_settings_correctly`              | 143 bytes  | 12 reserved zero bytes            | `77c56dbf998c1c770273eb0514cadace4ba21fb7282904cea463308537f3a162` |
| [a3952-pilot-state.bin](a3952-pilot-state.bin) | [`a3952.rs`](../../lib/src/devices/soundcore/a3952.rs) `with_packet_from_github_issue_134`         | 153 bytes  | 13 bytes the parser does not read | `733df93735def45c77e9260322cb7349bbe3b049cf9ccc92b13b01a900c3903f` |
| [a3968-pilot-state.bin](a3968-pilot-state.bin) | [`a3968.rs`](../../lib/src/devices/soundcore/a3968.rs) `parses_state_update_packet_from_issue_170` | 143 bytes  | 13 reserved bytes                 | `a4eeb3043f7ffe523b3fbacb6626ecc597918a294b4d892903060bd0fb9449fb` |

Each fixture replaces the 16-character serial at body offsets 16–32 with the synthetic
`3936TEST00000000`, `3952TEST00000000` or `3968TEST00000000` value and recalculates the frame
checksum. The rest of the body is unchanged. The serial is the only device identifier the vectors
carry; the legacy tests call them state update packets for these models. The A3952 and A3968 test
comments cite issues whose current content is not the capture, so this document cites the test
vectors instead of the issue numbers.

The shared layout starts with a two-byte TWS status, a four-byte dual battery (left level, right
level, left charging flag, right charging flag), two five-byte firmware versions, the serial, a
two-channel equalizer configuration, a hear-id block and a six-byte sound-mode block. The fields
the modular core reads are at these body offsets:

| Field                          | A3936             | A3952             | A3968             |
| ------------------------------ | ----------------- | ----------------- | ----------------- |
| TWS status (host, connected)   | 0, 1              | 0, 1              | 0, 1              |
| Battery levels (left, right)   | 2, 3 (five steps) | 2, 3 (five steps) | 2, 3 (five steps) |
| Firmware versions              | 6–16              | 6–16              | 6–16              |
| Serial                         | 16–32             | 16–32             | 16–32             |
| Equalizer preset and channel 1 | 32–44             | 32–44             | 38–50             |
| Equalizer channel 2            | 44–54             | 44–54             | 50–60             |
| Age range                      | 54                | 54                | not parsed        |
| Hear-id block                  | 55–103            | 55–103            | 61–109            |
| Charging case                  | 124 (ten steps)   | 130 (five steps)  | 37 (five steps)   |
| Ambient sound mode cycle       | 116 (shared)      | 120 (shared)      | 116 (TWS variant) |
| Sound-mode block               | 117–123           | 121–127           | 117–123           |
| Auto power off pair            | 128–130           | 138–140           | 128–130           |
| Gaming-mode flag               | 130               | absent            | absent            |

The write bodies come from the legacy builders rather than from a capture. A `06 81` write
carries the whole six-byte sound-mode block, and a single ambient-mode change keeps every other
byte as reported; the A3968 writer fixes the block's last byte at `FF`. An `01 86` write carries
the pair `[enabled, duration index]`; A3936 and A3952 use the half-hour table and A3968 uses the
ten, twenty, thirty and sixty minute table. An `01 87` write carries the one-byte gaming-mode
flag. The session waits for an empty acknowledgement of the same command before reading the state
back; the measured A3062 `06 81` reply has that shape, but no acknowledgement is recorded for
these three models.

The two TWS-dependent writes also come from the legacy builders. A `04 81` write carries
`[side, button id, action byte]`: the disconnected action in the high nibble and the connected
action in the low nibble, so the write keeps the action of the other TWS state. A `04 83` write
carries `[side, button id, enabled byte]`, the disconnected enabled flag in the high nibble and
the connected one in the low nibble. A `06 82` write carries one cycle byte whose low three bits
name the modes; A3968 keeps the disconnected cycle in the high nibble and changes the connected
cycle, or the reverse for a split pair. The expected bodies are pinned as constants in
`core/crates/session/tests/dual_battery_family.rs`: the A3936, A3952 and A3968 button actions,
the A3936 and A3952 shared cycle and the A3968 TWS cycle, and the A3936 and A3952 enabled-flag
frames. The "after" state replies are the recorded bodies with only the documented button, cycle
or TWS offsets changed.

A3936 and A3952 report a per-button enabled byte, so a change that also enables a disabled button
is the legacy two-frame operation: the `04 81` action frame followed by the `04 83` enabled-flag
frame. A disable is the single `04 83` frame that clears the connected or disconnected half and
keeps the action byte. The session sends the two frames in that order, waits for an empty
acknowledgement of each, and only then reads `01 01` back; the read-back must report the complete
expected button status, including the preserved other half. An acknowledgement alone never
confirms the operation. No acknowledgement is recorded for `04 83` on this family, so the tests
replay the same borrowed empty reply used for `04 81`; the outcome is always confirmed by the
fresh state.

The `03 87` equalizer write carries the preset id, the favourite music genre, the requested curve
for both channels, the gender and age-range bytes the legacy state keeps, the state's hear-id block
with hear-id disabled, and the DRC-adjusted curve the legacy encoder appends. The body is 92 bytes.
The session builds it from the fresh state, writes both channels with the requested curve, and
confirms the read-back only when both channel blocks report that curve; a state that reports no
hear-id support would select the untransferred `03 86` variant and is refused before a frame. The
golden bodies are the legacy `SetEqualizerAndCustomHearId` encoder's output for the recorded states
and a fixed curve; they are not a physical capture. They are pinned as literals in
`core/crates/models/tests/dual_battery_family.rs` and
`core/crates/session/tests/dual_battery_family.rs`.

No hardware `01 01` reply after `03 87` was captured for these models. The confirmation test's
after-state is the recorded state with both channel blocks replaced by the requested curve and
hear-id disabled, so it exercises the codec and the confirmation rule rather than the device. The
second equalizer channel and the curve the device actually applies after the write are therefore
not measured. Confirmation requires both channel blocks to report the requested curve; the body
also carries the DRC-adjusted curve, so a device that reports that curve in `01 01` would leave
the write unconfirmed. A hardware `01 01` capture after `03 87`, covering both channel blocks, is
needed. **No physical capture of this read-back exists.**

An unrecognized TWS status byte is reported as no TWS status: the state stays readable, while the
TWS-dependent button, cycle and equalizer writes are refused instead of choosing a half by
guesswork. The equalizer write is also refused while the earbuds report a disconnected pair,
matching the legacy setting handler. The bypass acknowledgement shape for `04 81`, `04 83`,
`06 82` and `03 87` is the same borrowed empty reply; the outcome is always confirmed by the fresh
`01 01` read-back.
