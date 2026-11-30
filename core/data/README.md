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

## A3004, A3005 and A3033 state references

[a3004-a3005-a3033-reference.json](a3004-a3005-a3033-reference.json) records the
state bodies and write frames for the Q20i (A3004), Q11i (A3005) and Life 2 Neo
(A3033) at the legacy revision above. The reference carries the full state body,
the outbound frames and the expected read-back frames for every operation. All
published frames replace the device serial with the synthetic model-prefixed
ASCII value `3004TEST00000000`, `3005TEST00000000` or `3033TEST00000000` at the
parser's serial offsets and recalculate the checksum. The A3004 capture carried a
MAC-derived serial; no real serial or MAC remains.

| Fixture                                        | Source                                                                          | SHA-256                                                            |
| ---------------------------------------------- | ------------------------------------------------------------------------------- | ------------------------------------------------------------------ |
| [a3004-pilot-state.bin](a3004-pilot-state.bin) | captured Q20i state in `tools/soundcore-device-faker/devices/a3004.toml`        | `1627262a78d6f2fe37b5769f5da5351efc9b932662b0e9965618c61b3d1f06a4` |
| [a3005-pilot-state.bin](a3005-pilot-state.bin) | captured example in `lib/src/devices/soundcore/a3005.rs::matches_soundcore_app` | `1645021f2bf9c8ce44d068f0ba491dcb15bb681abb3db8d9aca788ba22c820eb` |
| [a3033-pilot-state.bin](a3033-pilot-state.bin) | derived from the legacy serializer                                              | `636b097acc75a5626fa3612de4812ecbc6321d2ac22699cdfc44ecc72a1d5f66` |

The A3004 body is 61 bytes and the legacy parser consumes a 39-byte prefix: a
single battery at 0, firmware `00.26` at 2–6, the 16-byte serial at 7–22, the
ten-band equalizer preset at 23–24 with its bands at 25–34, and the four
sound-mode bytes at 35–38. The remaining 22 bytes are preserved verbatim and are
not interpreted; the legacy driver ignores them as well. The ambient mode at 35
is `NoiseCanceling`; the model exposes no noise-canceling or transparency
submode, so the captured control bytes 36–38 (`3F 02 FF`) are echoed unchanged
on a `06 81` ambient-mode write.

The A3005 body is 55 bytes and the legacy parser consumes a 48-byte prefix: a
single battery at 0 on the ten-step scale with a one-step offset (raw `7` is
`80%`), firmware `01.21` at 2–6, the 16-byte serial at 7–22, the equalizer at
23–34, six unknown bytes, the dual-connections enabled flag at 41, four unknown
bytes and the auto power off flag and duration index at 46–47. The remaining
seven bytes are preserved verbatim and are not interpreted; the legacy driver
ignores them as well. The captured state has dual connections enabled and auto
power off enabled at duration index 1 (`60m` in the half-hour table). The
two-point enable/disable flag is written with `0B 84` and confirmed by the state
flag. The `0B 01` peer-list read and the `0B 83` forget action are ported from
the common legacy module; the
[A3005 dual-connections peer list](#a3005-dual-connections-peer-list) fixtures
document that no A3005 peer capture exists, that the published list keeps no
peer identifier and that the forget action is confirmed by a fresh list read.

No A3033 capture exists. Its 34-byte body is derived from the legacy serializer:
a single battery at 0 on the five-step scale, the eight-band equalizer preset at
2–3 with its bands at 4–11, firmware `01.21` at 12–16, the 16-byte serial at
17–32 and the wearing-detection flag at 33. The legacy serializer writes the
battery pair as charging-then-level while its parser reads level-then-charging;
the published body follows the parser, which is the path real device responses
take. The reference firmware `01.21` and the signature curve are synthetic.

The A3004 and A3005 equalizer writes use `02 83` and carry the ten-band curve
followed by a ten-band DRC block. The block is the legacy
`VolumeAdjustments::apply_drc` transform: for the legacy DRC test curve
`-60, 60, 23, 120, 22, -120, -4, 16, 0, -120` its first eight bytes are the
legacy test values `6D 86 70 88 7B 66 7E 79`, and the transform appends the
fixed defaults `78 00` for the last two bands. The write body is
`FE FE 3C B4 8F F0 8E 00 74 88 78 00 6D 86 70 88 7B 66 7E 79 78 00`.
The A3033 equalizer write uses the plain eight-band `02 81` builder; the
reference frame `08 EE 00 00 00 02 81 14 00 FE FE 3C B4 8F A0 8E B4 74 88 E6`
is the fixed example from the legacy `set_equalizer` tests.

The session tests replay these bodies on the virtual transport and compare both
the outbound write and the read-back response for the ambient mode, the
equalizer and the model-specific flags. **None of the three models has a
physical run recorded**; the reference bodies are replayed with their checksums
recomputed.

## A3005 dual-connections peer list

[a3005-peers-page-1.bin](a3005-peers-page-1.bin),
[a3005-peers-page-2.bin](a3005-peers-page-2.bin) and
[a3005-peers-after-forget.bin](a3005-peers-after-forget.bin) are the fixed
inbound `0B 01` pages that exercise the Q11i multipoint list. The format comes
from the legacy driver, not from the code under test:

- [request_dual_connections_devices](../../lib/src/devices/soundcore/common/packet/outbound/dual_connections.rs)
  sends `0B 01` with an empty body.
- [take_dual_connection_devices](../../lib/src/devices/soundcore/common/modules/dual_connections.rs)
  reads the pages right after a state whose dual-connections flag is enabled and
  stops at the page numbered by the total.
- [A3005StateUpdatePacket](../../lib/src/devices/soundcore/a3005/packets/inbound/state_update.rs)
  reports the dual-connections enabled flag that gates the read.
- [DualConnectionsDevicePacket](../../lib/src/devices/soundcore/common/packet/inbound/dual_connections_device.rs)
  defines the page container: the total page count, the one-based page index and
  then the device records.
- [DualConnectionsDevice](../../lib/src/devices/soundcore/common/structures/dual_connections.rs)
  defines a 40-byte record: a one-byte length (`0x28`), the connection flag, a
  six-byte Bluetooth address and a zero-padded 32-byte name.
- [dual_connections_forget](../../lib/src/devices/soundcore/common/packet/outbound/dual_connections.rs)
  builds the `0B 83` body from the six address bytes of the selected record; the
  legacy driver waits for a reply matching the command only.

The page container is measured on the A3953 capture in
[a3953.rs::parses_real_dual_connections_device_list_capture](../../lib/src/devices/soundcore/a3953.rs),
which carries two pages with the same total/index framing. **No A3005 peer-list
capture exists**, so all three published pages are a `protocolFixture` built from
that container rather than a measured Q11i response: page one reports two peers,
page two one peer, and the after-forget page is the remaining first and third
records repartitioned into one page. The peer addresses
(`02 11 22 33 44 55`, `02 11 22 33 44 66`, `02 11 22 33 44 77`) and names
(`Synthetic Peer One`, `Synthetic Peer Two`, `Synthetic Peer Three`) are
synthetic placeholders; no real peer identifier is published, and the frame
checksums are computed over these exact bytes. The reference JSON records the
hex, derivation and masking:
[a3004-a3005-a3033-reference.json](a3004-a3005-a3033-reference.json).

| Fixture                                                      | SHA-256                                                            |
| ------------------------------------------------------------ | ------------------------------------------------------------------ |
| [a3005-peers-page-1.bin](a3005-peers-page-1.bin)             | `3b453d4db65c46bc70daa03fa8df1018337856cdc7b082abfdecd076b0e73b5e` |
| [a3005-peers-page-2.bin](a3005-peers-page-2.bin)             | `311976a8e6acf4eb5e02a2e090cd13cb5a87b0536eb131add346654a5ba3a49c` |
| [a3005-peers-after-forget.bin](a3005-peers-after-forget.bin) | `83f1eaad0b43b37fb38273dd252c12a6d35e3187884e78df684c314d4343a4a9` |

The model parser publishes only each peer's connection flag; its position in the
list is the opaque identifier used by a per-peer command. Names are dropped while
parsing. The six address bytes stay inside the opaque list value because the
`0B 83` forget command needs them. The opaque command body exposes no bytes by
default: only the internal, doc-hidden frame hook unwraps the address, and it is
compiled only with the `peer-frame-internals` feature. That feature is off by
default and enabled only by `openscl4-session`, so a default consumer of
`openscl4-models` cannot obtain the address at all, and no `Debug` form returns
it. The diagnostic export keeps inbound pages as metadata only and masks the
address of an outbound
`0B 81`/`0B 82`/`0B 83` body. The outbound forget frame for the
second position is the fixed
`08 EE 00 00 00 0B 83 10 00 02 11 22 33 44 66 A6` from
`dual_connections_forget`. No captured `0B 83` response body exists; the fixture
reply is the same command with an empty body, and the session does not treat it
as confirmation. It re-reads `0B 01` and confirms the expected removal from the
after-forget page; a missing acknowledgement is handled by the same independent
list check. The legacy driver sends `0B 81` and `0B 82` without a response and
no measured acknowledgement contract exists for this family, so the session
rejects those two actions instead of reporting an unconfirmed result.

The models test
`core/crates/models/tests/a3004_a3005_a3033.rs::reads_the_a3005_dual_connections_peer_pages_without_publishing_identifiers`
parses all three pages, checks the opaque list operations and checks that no
address or name survives the published values. The feature-gated test
`the_peer_frame_internals_feature_unwraps_the_a3005_peer_address`, which runs
when the session enables the internal feature, checks the six bytes the hidden
frame hook returns. The session tests
`forgets_the_a3005_peer_at_a_confirmed_position_and_confirms_it_from_a_fresh_list`,
`forget_is_confirmed_when_the_device_acknowledgement_is_missing`,
`forget_reports_a_mismatch_when_a_different_peer_is_listed`,
`connect_and_disconnect_are_rejected_before_transmission_with_a_confirmed_list` and
`exports_the_a3005_forget_frame_with_a_masked_peer_address` cover the forget
confirmation, the acknowledgement and re-read failure paths, the typed rejection
of connect/disconnect and the diagnostic masking.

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
