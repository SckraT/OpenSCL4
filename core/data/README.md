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

## A3954 legacy reference state

[a3954-legacy-state.bin](a3954-legacy-state.bin) is a 175-byte inbound `01 01`
frame whose 165-byte body is the known-packet example of the legacy A3954
driver test (`lib/src/devices/soundcore/a3954.rs::parses_known_packet`). The
legacy test carries a measured device serial and case serial. This fixture
replaces the 16-byte device serial at body offset 16 with ASCII zeroes and the
six-byte case serial at body offset 38 with zeroes, then recomputes the
checksum. The resulting frame SHA-256 is
`815ccc2c05cf8a803672db1d0257c0ce90d3a2db56a3f6e9c6b76b175bcfaf57`.

The body reports normal mode at position 6, firmware `03.29` on both earbuds,
case firmware `02.58`, the `FE FE` custom preset with a flat ten-band curve,
auto power off enabled at the first duration index, and the hear-id block the
A3954 equalizer write echoes. The legacy test does not cite a separate capture
revision: the checked-in example is the source, and it names neither peers nor
any other Bluetooth identifier that would need masking. The core decodes it as
a second measured layout next to the pilot capture:

| Field | Body offsets |
| --- | --- |
| Case firmware | 32–36 |
| Equalizer preset and two channel curves | 44–65 |
| Hear-id block echoed by the equalizer write | 67–114 |
| Case features | 132–135 |
| Auto power off | 143–144 |
| Spatial audio | 148–150 |
| Sound leak compensation | 153 |
| Case language | 157 |

The transferred A3954 writes take their wire bodies from the legacy driver and
its tests, and the session replays an independent reply for each operation:

| Operation | Command | Wire body reference | Read-back |
| --- | --- | --- | --- |
| Equalizer | `03 87` | 114-byte body asserted by the legacy `set_eq_packet` test: preset `FE FE`, the requested curve on both channels, the state's hear-id block with hear id disabled, and the active curve interleaved with zeroes | Both measured channels at 44–65; a reply carrying only the first channel is not confirmed |
| Case features | `07 87` | `00 00 00 01` from the legacy `case_spatial_audio_is_separate_from_the_earbuds_spatial_audio` test | Case features at 132–135 |
| Spatial audio enable | `10 81` | `01 01 00` from the same legacy test | Spatial audio at 148–150 |
| Spatial audio disable | `03 87` | The legacy `equalizer/state_modifier.rs::handle_spatial_audio` resends the current equalizer configuration instead of `10 81` with the enable flag unset. The resend keeps the state's preset and genre, both measured channel curves (an absent channel stays `FF`), and the hear-id block including its enable flag, and interleaves the curve the enabled hear id makes effective | Spatial audio disabled at 148; the hear-id flag at 67 and both curves at 44–65 stay unchanged |
| Spatial audio disable with a mode change | `10 81`, then `03 87` | The same legacy handler first sends the enable command with the requested mode (`is_enabled` set, the current music mode kept) and then the equalizer resend above; the session applies both as confirmed writes | Spatial audio disabled in the requested mode at 148–150 |
| Sound leak compensation | `10 9A` | `01` from the legacy `set_sound_leak_compensation` test | Flag at 153 |
| Spatial audio tracking | `10 81` | The second byte of the measured controls above; the legacy `handle_spatial_audio` keeps the enable flag and playback mode when only the tracking byte changes | Tracking byte at 149 |
| Spatial audio tracking while disabled | `10 81`, then `03 87` | The same legacy handler first enables spatial audio with the requested tracking and then disables it by resending the equalizer configuration (the disable frame carries no tracking byte) | Tracking byte at 149, spatial audio disabled at 148 |
| Button action | `04 81` | `[side, button_id, action]` from the legacy `SetButtonConfiguration` builder. The action byte packs both TWS halves (`ActionStatus::byte`: `(disconnected << 4) | connected`); the write replaces the half the fresh TWS status selects and keeps the neighbouring half. Button ids are the A3954 registration order: single `02`, double `00`, triple `05`, long `01`, slide up `06`, slide down `07` | Button bytes at 116–123 and 161–164; a read-back compares the half the write changed. An action id outside the button's legacy table leaves only that button unavailable: its write is refused with `InvalidButtonWrite`, while the other buttons stay readable and writable |
| Reset buttons | `04 82` | Empty body from the legacy `ResetButtonConfigurationsToDefault` builder. There is no readable post-reset value, so only the device acknowledgement confirms the action; the following state read refreshes the snapshot without confirming it | None; an acknowledgement or a typed `Unconfirmed` result |
| Case language | `07 8A` | One language byte from the legacy outbound builder | Language at 157 |
| Auto power off | `01 86` | Enable flag and duration index from the common outbound builder; the duration table is 10, 20, 30 and 60 minutes | Value at 143–144 |
| Dual connections | `0B 84` | `[enabled]` from the legacy `set_dual_connections_enabled` builder | Flag at 142; a confirmed disable drops the published peer list and a confirmed enable re-reads it |

The A3954 duration table has four entries, the same count as the A3028 family,
so the shared auto power off command body is used unchanged. The legacy driver
marks the equalizer unavailable until both earbuds are connected; the core
decodes no curve while the TWS flag at body offset 1 is unset and rejects the
write before transmission. Case settings do not depend on the TWS flag and stay
writable with one earbud connected. Because the equalizer write duplicates the
requested curve on both channels, a fresh reply must report both channels; the
legacy state example reports only the first, so its read-back fixture carries
the second channel explicitly. The spatial-audio disable has its own encoder:
it does not use that writer, because the legacy resend must keep the hear-id
flag and both measured curves unchanged.
[Legacy driver](../lib/src/devices/soundcore/a3954.rs) ·
[Session parity tests](../core/crates/session/tests/a3954_parity.rs)

## A3954 dual-connections peer list

[a3954-peers-page-1.bin](a3954-peers-page-1.bin),
[a3954-peers-page-2.bin](a3954-peers-page-2.bin) and
[a3954-peers-after-forget.bin](a3954-peers-after-forget.bin) are the fixed inbound
`0B 01` pages that exercise the A3954 multipoint list. The format comes from the
legacy driver, not from the code under test:

- [request_dual_connections_devices](../lib/src/devices/soundcore/common/packet/outbound/dual_connections.rs)
  sends `0B 01` with an empty body.
- [take_dual_connection_devices](../lib/src/devices/soundcore/common/modules/dual_connections.rs)
  reads the pages right after a state whose dual-connections flag is enabled and
  stops at the page numbered by the total.
- [A3954 driver](../lib/src/devices/soundcore/a3954.rs) gates the read on the
  state's dual-connections flag.
- [DualConnectionsDevicePacket](../lib/src/devices/soundcore/common/packet/inbound/dual_connections_device.rs)
  defines the page container: the total page count, the one-based page index and
  then the device records.
- [DualConnectionsDevice](../lib/src/devices/soundcore/common/structures/dual_connections.rs)
  defines a 40-byte record: a one-byte length (`0x28`), the connection flag, a
  six-byte Bluetooth address and a zero-padded 32-byte name.

The record layout and the four connection flags (`true, true, false, false`) are
the ones in the A3954 capture layout of the legacy parser test
[parses_a_name_truncated_mid_utf8_character](../lib/src/devices/soundcore/common/packet/inbound/dual_connections_device.rs).
**No separate A3954 peer-list capture exists**, so the published pages are a
`protocolFixture`: the same records are repartitioned into the two-page
container, two records per page, to exercise page collection, and the
after-forget page keeps the remaining three records in one page. The peer
addresses (`02 11 22 33 44 55` through `02 11 22 33 44 88`) and names
(`Synthetic Peer One` through `Synthetic Peer Four`) are synthetic placeholders;
no real peer identifier is published, and the frame checksums are computed over
these exact bytes. The reference JSON records the hex, derivation and masking:
[a3954-peers-reference.json](a3954-peers-reference.json).

| Fixture                                                   | SHA-256                                                            |
| --------------------------------------------------------- | ------------------------------------------------------------------ |
| [a3954-peers-page-1.bin](a3954-peers-page-1.bin)          | `eefb0ccdcb8dd1b970a928d99bd3e0ba64f78f178162267f585378af4764e421` |
| [a3954-peers-page-2.bin](a3954-peers-page-2.bin)          | `af9092408ce8104b4d60964829515d59ebad1815ba6dc45583fb0c9e6e8f5cee` |
| [a3954-peers-after-forget.bin](a3954-peers-after-forget.bin) | `55b770c839c66dcc999faa8fd5c04c94a30ad70620124714cd78794df853ca79` |

The model parser publishes only each peer's connection flag; its position in the
list is the opaque identifier used by a peer command. Names are dropped while
parsing. The six address bytes stay inside the opaque page value because the
`0B 83` forget command needs them; no accessor or `Debug` form returns them, and
the diagnostic export keeps inbound pages as metadata only and masks the address
of an outbound `0B 81`/`0B 82`/`0B 83` body. The outbound forget frame for the
second position is the fixed `08 ee 00 00 00 0b 83 10 00 02 11 22 33 44 66 a6`
from `dual_connections_forget`. No captured `0B 83` response body exists; the
fixture reply is the same command with an empty body, and the session does not
treat it as confirmation. It re-reads `0B 01` and confirms the expected removal
from the after-forget page. The legacy driver sends `0B 81` and `0B 82` without
a response and no measured acknowledgement contract exists for this family, so
the session rejects those two actions instead of reporting an unconfirmed
result.

The `0B 01` read is a multi-page response, so the session uses the legacy
`send_with_multi_response` deadlines instead of the single-reply deadline: five
seconds overall (`MULTI_RESPONSE_TIMEOUT`) and a two-second packet window
(`MULTI_RESPONSE_PACKET_TIMEOUT`). Every accepted page extends the shared reply
deadline by one packet window, and the extension never passes the overall
deadline.

The models tests in
`core/crates/models/src/dual_connections.rs::tests` parse both pages and check
that no address or name survives the published peers. The session tests
`core/crates/session/tests/a3954_parity.rs::reads_the_multipoint_peer_list_when_the_state_enables_it`,
`collects_the_peer_list_when_the_second_page_arrives_two_seconds_late`,
`forgets_a_peer_and_confirms_it_from_a_fresh_list` and
`rejects_connect_and_disconnect_before_any_frame` cover the conditional read,
page reassembly under the legacy deadlines, the forget confirmation and the
typed refusals.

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
