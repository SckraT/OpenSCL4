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

Links to the retired driver point to its [last revision before removal](https://github.com/SckraT/OpenSCL4/commit/ce7b9725052a5eb54859ada28749911bbc4c8944)
unless a section specifies an earlier source. Fixture paths and checksums refer to the current corpus.

## Privacy review

Each record was checked against its reviewed source label, command and payload width.
The 500 settings-builder payloads carry one to four bytes of settings data. A raw
six-byte Bluetooth address or 16-byte Soundcore serial cannot fit in those fields.
The `0B 84` command in the corpus carries a one-byte enable flag. The related
commands that take a Bluetooth address are absent. [MAC-bearing command layouts](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/common/packet/outbound/dual_connections.rs) · [Serial number layout](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/common/structures/serial_number.rs)

The three six-byte payloads are `06 81` sound-mode selections. All six bytes match
the measured A3062 command builder at the source revision. The mode byte matches
the label, and the remaining fields encode sound-mode controls. [A3062 layout](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/a3062/structures.rs)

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

## A3954 reference state

[a3954-state.bin](a3954-state.bin) is the 175-byte inbound `01 01`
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

The Windows hardware test confirmed four-byte `06 81` writes. The body is mode,
position, airplane mode and wind-noise suppression. Normal uses position 6
(`02 06 00 01` with wind-noise suppression enabled), and the tested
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
a second measured layout next to the original capture:

| Field                                       | Body offsets |
| ------------------------------------------- | ------------ |
| Case firmware                               | 32–36        |
| Equalizer preset and two channel curves     | 44–65        |
| Hear-id block echoed by the equalizer write | 67–114       |
| Ambient sound mode cycle                    | 124          |
| Case features                               | 132–135      |
| Low battery prompt                          | 140          |
| LDAC                                        | 141          |
| Dual connections                            | 142          |
| Auto power off                              | 143–144      |
| High-volume limiter, level and refresh rate | 145–147      |
| Spatial audio                               | 148–150      |
| Sound leak compensation                     | 153          |
| Case language                               | 157          |
| Wearing detection                           | 159          |

The session tests compare each A3954 wire body with its reference and check
a separate reply. The case-feature write uses the Soundcore command order:

| Operation                                | Command               | Wire body reference                                                                                                                                                                                                                                                                                                                                                                  | Read-back                                                                                                                                                                                                                            |
| ---------------------------------------- | --------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Equalizer                                | `03 87`               | 114-byte body asserted by the legacy `set_eq_packet` test: preset `FE FE`, the requested curve on both channels, the state's hear-id block with hear id disabled, and the active curve interleaved with zeroes                                                                                                                                                                       | Measured first channel at 46–55; the second block at 56–65 may stay `FF` (absent marker), and a present second channel must carry the requested curve                                                                                |
| Case features                            | `07 87`               | `00 00 01 00` enables case spatial audio. [Case-feature write order](#a3954-case-feature-write-order)                                                                                                                                                                                                                                                                                | Case features at 132–135                                                                                                                                                                                                             |
| Spatial audio enable                     | `10 81`               | `01 01 00` from the same legacy test                                                                                                                                                                                                                                                                                                                                                 | Spatial audio at 148–150                                                                                                                                                                                                             |
| Spatial audio disable                    | `03 87`               | The legacy `equalizer/state_modifier.rs::handle_spatial_audio` resends the current equalizer configuration instead of `10 81` with the enable flag unset. The resend keeps the state's preset and genre, both measured channel curves (an absent channel stays `FF`), and the hear-id block including its enable flag, and interleaves the curve the enabled hear id makes effective | Spatial audio disabled at 148; the hear-id flag at 67 and both curves at 44–65 stay unchanged                                                                                                                                        |
| Spatial audio disable with a mode change | `10 81`, then `03 87` | The same legacy handler first sends the enable command with the requested mode (`is_enabled` set, the current music mode kept) and then the equalizer resend above. The session confirms the enable step with a fresh state read and builds the resend from that response; a stale or contradictory confirmation is a typed mismatch                                                 | Spatial audio disabled in the requested mode at 148–150                                                                                                                                                                              |
| Spatial audio content profile            | `10 81` + `03 87`     | The legacy `SpatialAudioMode` setting keeps the enabled flag and stage variant of the fresh state. While spatial audio is on, the profile is written by one `10 81` frame; while it is off, the legacy handler applies the profile and then disables spatial audio by the equalizer resend above, built from the state that confirms the enable step                                 | Profile at 148–150; while off, the disable frame keeps the hear-id flag and both curves                                                                                                                                              |
| Sound leak compensation                  | `10 9A`               | `01` from the legacy `set_sound_leak_compensation` test                                                                                                                                                                                                                                                                                                                              | Flag at 153                                                                                                                                                                                                                          |
| Spatial audio tracking                   | `10 81`               | The second byte of the measured controls above; the legacy `handle_spatial_audio` keeps the enable flag and playback mode when only the tracking byte changes                                                                                                                                                                                                                        | Tracking byte at 149                                                                                                                                                                                                                 |
| Spatial audio tracking while disabled    | `10 81`, then `03 87` | The same legacy handler first enables spatial audio with the requested tracking and then disables it by resending the equalizer configuration (the disable frame carries no tracking byte); the session confirms the enable step with a fresh state read and builds the resend from it                                                                                               | Tracking byte at 149, spatial audio disabled at 148                                                                                                                                                                                  |
| Button action                            | `04 81`               | `[side, button_id, action]` from the legacy `SetButtonConfiguration` builder. The action byte packs both TWS halves (`ActionStatus::byte`: `(disconnected << 4)                                                                                                                                                                                                                      | connected`); the write replaces the half the fresh TWS status selects and keeps the neighbouring half. Button ids are the A3954 registration order: single `02`, double `00`, triple `05`, long `01`, slide up `06`, slide down `07` | Button bytes at 116–123 and 161–164; a read-back compares the half the write changed. An action id outside the button's legacy table leaves only that button unavailable: its write is refused with `InvalidButtonWrite`, while the other buttons stay readable and writable |
| Reset buttons                            | `04 82`               | Empty body from the legacy `ResetButtonConfigurationsToDefault` builder. There is no readable post-reset value, so only the device acknowledgement confirms the action; the following state read refreshes the snapshot without confirming it                                                                                                                                        | None; an acknowledgement or a typed `Unconfirmed` result                                                                                                                                                                             |
| Case language                            | `07 8A`               | One language byte from the legacy outbound builder                                                                                                                                                                                                                                                                                                                                   | Language at 157                                                                                                                                                                                                                      |
| Auto power off                           | `01 86`               | Enable flag and duration index from the common outbound builder; the duration table is 10, 20, 30 and 60 minutes                                                                                                                                                                                                                                                                     | Value at 143–144                                                                                                                                                                                                                     |
| Dual connections                         | `0B 84`               | `[enabled]` from the legacy `set_dual_connections_enabled` builder                                                                                                                                                                                                                                                                                                                   | Flag at 142; a confirmed disable drops the published peer list and a confirmed enable re-reads it                                                                                                                                    |
| Ambient sound mode cycle                 | `06 82`               | One byte from the legacy `SetAmbientSoundModeCycle` builder: ANC, transparency and normal occupy bits 0, 1 and 2                                                                                                                                                                                                                                                                     | The three low bits at 124; the reserved upper bits are outside this transferred setting and are not restored by the session                                                                                                          |
| High-volume limiter                      | `20 82`               | `[enabled, db_limit]` from the legacy `set_limit_high_volume` builder                                                                                                                                                                                                                                                                                                                | Enabled, dB limit and unchanged refresh rate at 145–147                                                                                                                                                                              |
| High-volume refresh rate                 | `20 81`               | One-byte rate from the legacy `set_limit_high_volume_refresh_rate` builder                                                                                                                                                                                                                                                                                                           | Refresh rate and unchanged enabled/dB fields at 145–147; an unknown rate is rejected before transmission                                                                                                                             |
| Low battery prompt                       | `10 82`               | `[enabled]` from the shared legacy `LowBatteryPrompt` flag builder                                                                                                                                                                                                                                                                                                                   | Flag at 140 from a fresh `01 01`; no acknowledgement is required                                                                                                                                                                     |
| Wearing detection                        | `01 81`               | `[enabled]` from the shared legacy `WearingDetection` flag builder                                                                                                                                                                                                                                                                                                                   | Flag at 159 from a fresh `01 01`; an acknowledgement alone is not confirmation                                                                                                                                                       |
| LDAC                                     | `01 FF`               | `[enabled]` from the shared legacy `Ldac` flag builder; the write has no acknowledgement                                                                                                                                                                                                                                                                                             | Targeted `01 7F` reply, then a fresh `01 01` whose flag at 141 agrees; unavailable while TWS reports one earbud                                                                                                                      |

The A3954 duration table has four entries, the same count as the A3028 family,
so the shared auto power off command body is used unchanged. The legacy driver
marks the equalizer unavailable until both earbuds are connected; the core
decodes no curve while the TWS flag at body offset 1 is unset and rejects the
write before transmission. Case settings do not depend on the TWS flag and stay
writable with one earbud connected. Both checked-in A3954 states (the measured
04.29 capture and the legacy reference) report the first channel while the
second block is `FF` (absent marker). No post-write capture exists: the session's
after-write reply is a reconstruction of the measured pre-write 04.29 state with
the documented preset and first-curve offsets patched and the second block left
`FF`, not a measured read-back. That reconstruction confirms the write from the
first channel alone. A second channel that is really present must carry the
requested curve: a present contradictory channel is a typed mismatch, never
`Applied`. The
legacy state example reports only the first channel, so a fixture that sets
both channels exercises the `requested/requested` case. The spatial-audio
disable has its own encoder: it does not use that writer, because the legacy
resend must keep the hear-id flag and both measured curves unchanged.
[Legacy driver](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/a3954.rs) ·
[Session parity tests](../crates/session/tests/a3954_parity.rs)

### A3954 case-feature write order

Soundcore's `CmmBtCmdService.M5(ChargingBoxDisplayInfo)` writes `07 87` in
remote camera, find device, case spatial audio and barometer order.
`A3954AnalysisService` reads the corresponding state block at 132–135 with
the barometer first, followed by remote camera, find device and case spatial audio.

On Windows, A3954 firmware 04.29 and case firmware 01.58 confirmed the mismatch.
With the old body, attempting to restore the barometer enabled the remote camera.
With the corrected body, the test restored the barometer and disabled the
remote camera. A new session confirmed the original flags. The repeated settings
cycle confirmed both disabling and restoring the barometer from fresh reads.

## A3954 dual-connections peer list

[a3954-peers-page-1.bin](a3954-peers-page-1.bin),
[a3954-peers-page-2.bin](a3954-peers-page-2.bin) and
[a3954-peers-after-forget.bin](a3954-peers-after-forget.bin) are the fixed inbound
`0B 01` pages that exercise the A3954 multipoint list. The format comes from the
legacy driver, not from the code under test:

- [request_dual_connections_devices](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/common/packet/outbound/dual_connections.rs)
  sends `0B 01` with an empty body.
- [take_dual_connection_devices](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/common/modules/dual_connections.rs)
  reads the pages right after a state whose dual-connections flag is enabled and
  stops at the page numbered by the total.
- [A3954 driver](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/a3954.rs) gates the read on the
  state's dual-connections flag.
- [DualConnectionsDevicePacket](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/common/packet/inbound/dual_connections_device.rs)
  defines the page container: the total page count, the one-based page index and
  then the device records.
- [DualConnectionsDevice](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/common/structures/dual_connections.rs)
  defines a 40-byte record: a one-byte length (`0x28`), the connection flag, a
  six-byte Bluetooth address and a zero-padded 32-byte name.

The record layout and the four connection flags (`true, true, false, false`) are
the ones in the A3954 capture layout of the legacy parser test
[parses_a_name_truncated_mid_utf8_character](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/common/packet/inbound/dual_connections_device.rs).
**No separate A3954 peer-list capture exists**, so the published pages are a
`protocolFixture`: the same records are repartitioned into the two-page
container, two records per page, to exercise page collection, and the
after-forget page keeps the remaining three records in one page. The peer
addresses (`02 11 22 33 44 55` through `02 11 22 33 44 88`) and names
(`Synthetic Peer One` through `Synthetic Peer Four`) are synthetic placeholders;
no real peer identifier is published, and the frame checksums are computed over
these exact bytes. The reference JSON records the hex, derivation and masking:
[a3954-peers-reference.json](a3954-peers-reference.json).

| Fixture                                                      | SHA-256                                                            |
| ------------------------------------------------------------ | ------------------------------------------------------------------ |
| [a3954-peers-page-1.bin](a3954-peers-page-1.bin)             | `eefb0ccdcb8dd1b970a928d99bd3e0ba64f78f178162267f585378af4764e421` |
| [a3954-peers-page-2.bin](a3954-peers-page-2.bin)             | `af9092408ce8104b4d60964829515d59ebad1815ba6dc45583fb0c9e6e8f5cee` |
| [a3954-peers-after-forget.bin](a3954-peers-after-forget.bin) | `55b770c839c66dcc999faa8fd5c04c94a30ad70620124714cd78794df853ca79` |

The model parser publishes each peer's connection flag together with an opaque
`PeerId`; the id, not the position, addresses a peer command and stays valid for
the same device when the list shifts. Names are dropped while
parsing. The six address bytes stay inside the opaque page value because the
`0B 83` forget command needs them; no accessor or `Debug` form returns them, and
the diagnostic export keeps inbound pages as metadata only and masks the address
of an outbound `0B 81`/`0B 82`/`0B 83` body. The outbound forget frame for the
second position is the fixed `08 ee 00 00 00 0b 83 10 00 02 11 22 33 44 66 a6`
from `dual_connections_forget`. No captured `0B 83` response body exists; the
fixture reply is the same command with an empty body, and the session does not
treat it as confirmation. It re-reads `0B 01` and confirms the expected removal
from the after-forget page.

The legacy driver sends `0B 81` and `0B 82` without waiting for a response, and
no measured acknowledgement contract exists for this family. Connect and
disconnect therefore use a fresh complete `0B 01` list before the write: the
session resolves the same `PeerId`, decides whether the operation is already a
no-op and checks the two-connected limit from that list rather than a cached
snapshot. After the write, another complete list must report the requested flag
for that identity. The pre-read, write and read-back share one four-second
budget; pages left by a timed-out ambiguous read cannot complete a retry. No
physical peer-list packet is included in these fixtures. The Windows test
confirmed the connect and disconnect cycle on A3954 firmware 04.29.
[Hardware acceptance](../../docs/model-parity-1.2-acceptance.md#аппаратный-прогон-a3954)

The ordinary `0B 01` synchronization read is a multi-page response, so the
session uses the legacy `send_with_multi_response` deadlines instead of the
single-reply deadline: five seconds overall (`MULTI_RESPONSE_TIMEOUT`) and a
two-second packet window (`MULTI_RESPONSE_PACKET_TIMEOUT`). Every accepted page
extends the shared reply deadline by one packet window, and the extension never
passes the overall deadline.

The models tests in
`core/crates/models/src/dual_connections.rs::tests` parse both pages and check
that no address or name survives the published peers. The session tests
`core/crates/session/tests/a3954_parity.rs::reads_the_multipoint_peer_list_when_the_state_enables_it`,
`collects_the_peer_list_when_the_second_page_arrives_two_seconds_late` and
`forgets_a_peer_and_confirms_it_from_a_fresh_list` cover the conditional read,
page reassembly under the legacy deadlines and the forget confirmation.
`confirms_a3954_connect_from_an_independent_fresh_peer_list`,
`confirms_a3954_disconnect_from_an_independent_fresh_peer_list` and
`rejects_a3954_connect_when_the_fresh_list_has_two_connected_peers` cover the
fresh pre-read, exact addressed write, independent read-back and fresh-list
limit. Their helper re-encodes the captured records with new connection flags
while preserving their identities, names, lengths and two-page split.

## A3062 reference state

[a3062-state.bin](a3062-state.bin) contains the 105-byte inbound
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

## A3062 multipoint peers

[a3062-dual-connections.bin](a3062-dual-connections.bin) is the 92-byte inbound
`0B 01` response captured from the same Space One Pro (A3062, firmware 04.39)
over Windows RFCOMM on 2026-11-21. The source is
`core/data/a3062-dual-connections.json` at the SoundcoreNext revision above; the
source JSON SHA-256 is
`349b349c92ab536af28895d21d154cf6183365454970afcca4ad30b15615a3f9`.
[Source capture](https://github.com/SckraT/SoundcoreNext/blob/c1bf3e6881d2806972bf1fbe7f52fd5589997462/core/data/a3062-dual-connections.json)

The capture already replaced the two device names with same-length placeholders
(`Desktop`, `Phone model`) and each six-byte Bluetooth address with neutral
bytes (`02:00:00:00:00:01` and `02:00:00:00:00:02`) before recalculating the
checksum. This fixture keeps that masking unchanged, so it carries no real
device name or address. The frame SHA-256 is
`2a581ec52347d727af0d0cafacdfda57dea72c56013350414d14a485a7194112`;
the body SHA-256 is
`c279a38fb7b7119288603146687ea4f1d70991f38e40a86415cfad0c65441fc2`.

The 82-byte body starts with `01 01` (one page, page one) and then one entry per
remembered peer: a length byte (`0x28`, including itself), the connected flag,
the six address bytes and a 32-byte zero-padded name. The session reads this list
after the `01 01` state when the reported multipoint flag is enabled. The names
are dropped while decoding. The six address bytes stay inside the opaque page and
list values because the `0B 83` forget command needs them; the published entry
carries the connection flag and an opaque `PeerId`, an address is only read as an
outbound command body, and neither an address nor a name reaches the session
snapshot or its `Debug` form. A
multi-page response is published only after every advertised page arrived with a
consistent page count and within one deadline. That path follows the legacy page
layout and is not measured: this capture advertises a single page, and the
multi-page tests split it synthetically. Diagnostics keep only the metadata
of `0B 01` responses, never the address-bearing payload, and mask the six-byte
address of an outbound `0B 81`, `0B 82` or `0B 83` body. The virtual transport
replays this fixture for the first A3062 connection.

[a3062-dual-connections-after-forget.bin](a3062-dual-connections-after-forget.bin)
is the fixed inbound `0B 01` page the session replays after a confirmed forget:
the masked capture's first 40-byte record inside the `01 01` page container with
a recalculated checksum. Its SHA-256 is
`1f099891e1aaba3305c82db91573f063bf29354fc9f4c70a7c73141298d7faf4`. The
outbound `0B 83` frame for the second position is the fixed
`08 ee 00 00 00 0b 83 10 00 02 00 00 00 00 02 98` from
[`dual_connections_forget`](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/common/packet/outbound/dual_connections.rs):
the body is the synthetic address recorded for that position, and the diagnostic
export masks it. No captured `0B 83` response body exists: the fixture
acknowledgement has an empty body and is never treated as confirmation by
itself, so the session confirms a forget only by re-reading `0B 01` and
comparing the remaining recorded peers. The after-forget page is derived from
the captured first record rather than measured after a physical forget. The
legacy driver sends `0B 81`/`0B 82` without waiting for a response. The session
confirms connect and disconnect by the addressed `PeerId` in a fresh complete
`0B 01` list, within one four-second budget that also bounds the pre-read and
transport sends. Every poll waits for a complete response before the next
request. An incomplete response that times out leaves peer reads unavailable
until the link is reopened because the pages carry no request ID. The
test replies after a write are derived from the documented connection flag.
The hardware cycle on Windows with A3062 firmware 04.39 confirmed the same
source connected after a repeated list read and then disconnected on restore.
[Sanitized exchange and earlier timeout](../../docs/model-parity-1.2-acceptance.md#аппаратный-прогон-a3062-multipoint-цикла)

A confirmed `0B 84` toggle drops the list of the ended multipoint session, and
enabling refreshes it when list reads are available.

## A3062 parity settings

The legacy driver reports the confirmed flags and button configuration of the
A3062 in the same 95-byte `01 01` state at body offsets 67–86. The setters are
the legacy builders; each write is confirmed by a fresh `01 01` response, and
the `01 FF` LDAC write is confirmed by the dedicated `01 7F` request, whose
following `01 01` snapshot must report the same flag. The
read-back fixtures in the session tests derive the expected body from
[a3062-state.bin](a3062-state.bin) by changing the documented offset,
independently of the new codec. No new physical run was made for these writes.

| Setting                         | Body offset | Write command    | Wire body                       |
| ------------------------------- | ----------- | ---------------- | ------------------------------- |
| Double-press button action      | 67          | `04 81`          | `00 00 07` or `00 00 0F`        |
| Ambient sound mode cycle        | 68          | `06 82`          | cycle flags byte                |
| Low battery prompt              | 76          | `10 82`          | enabled flag                    |
| Dolby Audio                     | 77          | `02 86`          | enabled flag                    |
| LDAC                            | 78          | `01 FF`          | enabled flag                    |
| Dual connections (multipoint)   | 79          | `0B 84`          | enabled flag                    |
| Auto power off                  | 80–81       | `01 86`          | flag, duration index            |
| High-volume limiter             | 82–84       | `20 82`, `20 81` | flag and dB limit; refresh rate |
| Side tone                       | 85          | `01 84`          | enabled flag                    |
| Ambient sound mode voice prompt | 86          | `01 AE`          | enabled flag                    |

The auto power off duration index selects 30, 60, 90 or 120 minutes, as in the
legacy half-hour table. The side tone, Dolby Audio and voice prompt writes are
flags the legacy driver sends without a response and then verifies through the
state. The button configuration carries only the BassUp action (`07`) or the
disabled marker (`0F`). Any other byte is an unrecognized value and is not
reported as a confirmed configuration.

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
[the legacy parser](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/a3028/packets/state_update_packet.rs)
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

## A3330, A3388, A3876 and D1101 paired state references

These four models share the `dualWithPeers` startup: a `01 01` state response,
two five-byte firmware versions and a 16-byte serial at body offsets 4–13 and
14–29, conditional `0B 01` peer reads, and model-specific batteries, equalizer,
flags and write commands. The fixtures are the state examples of the legacy
driver tests at the matrix revision `7e90bb78`:

- A3330: `settings_match_soundcore_app` in
  [a3330.rs](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/a3330.rs) (70-byte body, firmware
  `04.27`).
- A3388: `settings_match_soundcore_app` and
  `out_of_case_packet_has_no_case_battery` in
  [a3388.rs](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/a3388.rs) (66-byte body, firmware
  `01.49`; the second example reports the case byte as `0xFF` when both earbuds
  are out of the case).
- A3876: `parses_known_packet` in
  [a3876.rs](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/a3876.rs) (94-byte body, firmware
  `03.15`).
- D1101: `settings_match_soundcore_app` in
  [d1101.rs](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/d1101.rs) (69-byte body, firmware
  `01.28`).

The A3388 legacy tests describe their examples as reads from a real AeroClip;
the A3330, A3876 and D1101 examples are recorded reference states without a
stated capture. **No new physical run was made for this transfer.** The
per-model virtual transports replay these bodies and apply the writes of the
legacy builders, so the before/after replies are protocol fixtures, not
captures.

Each fixture replaces the full 16-byte serial at body offsets 14–29 with the
synthetic model-specific value `3330TEST00000000`, `3388TEST00000000`,
`3876TEST00000000` or `1101TEST00000000` and recalculates the trailing checksum.
The bytes after the parsed layout are retained as captured. No parsed field of
the layouts carries a Bluetooth address; the only identifier is the serial.

| Fixture                                          | Body | Parsed prefix | Full frame | SHA-256                                                            |
| ------------------------------------------------ | ---- | ------------- | ---------- | ------------------------------------------------------------------ |
| [a3330-paired-state.bin](a3330-paired-state.bin) | 70   | 67            | 80         | `efa36692dcaeda006c2a08b27c6f2586face65f68b27d2efe5482b4c4bcf8134` |
| [a3388-paired-state.bin](a3388-paired-state.bin) | 66   | 62            | 76         | `3509cfd6717b96f0e40d209004d77db7bae59cd5e6d9114fc2411fc2e95df92a` |
| [a3876-paired-state.bin](a3876-paired-state.bin) | 94   | 82            | 104        | `f42ab56f2b44af3273743bcd1f515da852d65fd1e76cb522c20da5c598eaab0a` |
| [d1101-paired-state.bin](d1101-paired-state.bin) | 69   | 58            | 79         | `bfd402562130a1efa0bd7ea7b1694929d64b8a930fd510dd25393ee2d697b54a` |

The body SHA-256 values, in the same order, are:
[a3330-paired-state.bin](a3330-paired-state.bin) body SHA-256 `ca2c90b79aef84536e87e50c2f623391fb7e59380a27479f552006bcc30286f5`;
[a3388-paired-state.bin](a3388-paired-state.bin) body SHA-256 `4b00317e76da8b4359b2b5a3e074d23a4095d965a4bad6244eb66b02707ec291`;
[a3876-paired-state.bin](a3876-paired-state.bin) body SHA-256 `299e315a18223696bbef3a2778ac71190980cf3e175a9714a7963fbab747d868`;
[d1101-paired-state.bin](d1101-paired-state.bin) body SHA-256 `648077dd9e48406bf6261cdde22b112d62635e0be620c634bfc42c5f0e5df202`.
The derived multipoint pages are not captures either. Their full-frame SHA-256
values are, in page-1, page-2 and after-forget order:
[a3330-a3388-a3876-d1101-peers-page-1.bin](a3330-a3388-a3876-d1101-peers-page-1.bin)
`cf6d6453bf41afa28a1795c501571f9ee8dcbafb75e2f66e131554cf8b9c22e7`;
[-page-2.bin](a3330-a3388-a3876-d1101-peers-page-2.bin)
`d3753bab3dca42b5763f4f4a730fe0fefdb42dfb29be1e2a6bb7f8fe2e3e2014`;
[-after-forget.bin](a3330-a3388-a3876-d1101-peers-after-forget.bin)
`cf8fdff699e4c6c0ee8747f072cc85a658a5b2f8f311390bacb80bea20d684aa`.
The traced layout starts with the TWS status at 0–1, the left and right battery
levels at 2 and 3, the two firmware strings at 4–13 and the serial at 14–29:

| Model | Case battery  | Buttons disabled | Equalizer                              | Flags                                                                                    |
| ----- | ------------- | ---------------- | -------------------------------------- | ---------------------------------------------------------------------------------------- |
| A3330 | 35 (scale 5)  | 48               | preset 50–51, one channel 52–61        | touch 45, low battery 46, dual connections 47                                            |
| A3388 | 35 (scale 10) | 48               | preset 50–51, one curve 52–61          | touch 45, low battery 46, dual connections 47                                            |
| A3876 | absent        | absent           | preset 36–37, channels 38–47 and 48–57 | lights 67–73, voice 75, auto power off 76–77, gaming 79, balance 80, dual connections 81 |
| D1101 | absent        | 54               | preset 30–31, one curve 32–41          | low battery 52, dual connections 53, auto power off 55–56, LDAC 57                       |

The A3388 and D1101 state parsers read one measured curve and repeat it for both
equalizer channels, as their legacy state models do (`CommonEqualizerConfiguration`
built from the one parsed channel). The A3876 state reports both channels
separately, and the equalizer write itself sends the requested curve followed by
its DRC transform in all four layouts. A write is confirmed by read-back only for
the channels the state measures separately: the A3876 write is confirmed only when
both measured channels carry the requested curve, while the A3388 and D1101 writes
are confirmed by their one measured curve. The repeated second channel of those two
layouts is the legacy state-model rule, not a second measurement, so it is not
independent read-back evidence for a write. The A3330 state reports one channel.

The buttons blocks at body 37–42 (A3330), 37–40 with the long-press slots at
41–42 (A3388), 59–66 (A3876) and 43–50 (D1101) are decoded as packed TWS action
bytes. Each half carries the action id for the connected or disconnected pair,
and `0xF` is the known disabled marker. A half outside the model's legacy table
decodes as unknown (`None`) and refuses a write before any frame is sent. The
TWS connection byte is strict as well (only 0 and 1): an unknown byte leaves the
connection status unknown, so the gesture write cannot select a half and is
refused before the frame. The
action tables are the legacy `COMMON_ACTIONS_WITHOUT_SOUND_MODES` (A3330 and
A3388), `COMMON_ACTIONS_MINIMAL` for A3876 single presses with `BUTTON_ACTIONS`
for its other gestures, and the D1101 `MULTI_PRESS_ACTIONS` for double and triple
presses with `LONG_PRESS_ACTIONS` for long presses. The per-gesture write is
`04 81` with the legacy side and button id and the requested action packed into
the TWS half the fresh state reports, keeping the other half; its read-back
compares only that half. The reset `04 82` is registered by the A3330, A3388 and
A3876 legacy drivers and is accepted only by the matching device ACK, never by a
state read. The A3330 also registers a second action table for the buttons
pressed during a call (state body 63-66, `DURING_CALL_BUTTON_ACTIONS`): the
double and long press of each side, action ids `0` (`DeclineCall`) and `1`
(`AnswerCall`), written with the legacy `04 87` command and the same
`[side, button_id, packed action byte]` body. The neighbouring TWS half is kept,
the changed half is confirmed by a fresh state response, and the disabled `0xF`
marker is the known value for a disable request. An action or gesture outside
the table is refused before any frame. The D1101 legacy driver does not register
the reset module, so its `04 82` action is not claimed.

The conditional multipoint read uses the same common page container as the
donor models: the state's own dual-connections byte is at body 47 (A3330 and
A3388), 81 (A3876) or 53 (D1101), and when it is `1` the session reads `0B 01`
pages right after the measured state. **No physical peer-list capture exists for
these four models.** The fixed pages
[a3330-a3388-a3876-d1101-peers-page-1.bin](a3330-a3388-a3876-d1101-peers-page-1.bin)
and [-page-2.bin](a3330-a3388-a3876-d1101-peers-page-2.bin) are a derived
protocol fixture: the 42-byte two-page container and the 40-byte
`DualConnectionsDevice` record layout (`0x28` length, connection flag, six
address bytes, zero-padded 32-byte name) come from the shared legacy
`request_dual_connections_devices` parser measured for A3954, and the two
sources are the same synthetic placeholders the A3954 container uses
(`02 11 22 33 44 55` and `02 11 22 33 44 66`, names `Synthetic Peer One` and
`Synthetic Peer Two`). The first source is connected and the second remembered
only, so the published list is `[true, false]`. The
[after-forget page](a3330-a3388-a3876-d1101-peers-after-forget.bin) keeps the
remaining first record in a one-page container. The fixtures were checked in by
copying the equivalent D1202-family derived pages; their SHA-256 values are
listed below. The four virtual transports replay the derived two-source list
from `03 01` records the same way and do not publish addresses or names.

The models also differ in their auto power off duration tables: A3876 uses 10,
20, 30 and 60 minutes, while D1101 uses 30, 60, 90 and 120 minutes; both write the
same `[enabled, duration index]` body. An index outside the model's four-entry
table is not a confirmed value, so disabling the timer refuses to send it back.

The write bodies come from the legacy builders and were checked against their
fixed examples. The equalizer writes repeat the preset and curve; A3330 and
A3876 repeat the first eight bands through the legacy DRC transform, while
A3388 and D1101 send the same curve for both channels. For the reference curve
`[-60, 60, 23, 120, 22, -120, -4, 16, 0, -120]` the DRC block is
`6D 86 70 88 7B 66 7E 79 78 00`, matching the legacy
`set_equalizer_with_drc` and A3876 `set_custom_eq` examples. The commands are
`02 83` for A3330, A3388 and A3876, and `02 81` for D1101. The remaining flag
writes are `01 87` for gaming, `01 86` for auto power off, `01 FF` for LDAC,
the inverted `10 94` for the button controls, `04 81` for one button gesture,
`04 87` for one call-button gesture and `04 82` for the reset. The measured
touch-tone flag is written with `01 83` (A3330 and A3388), the low-battery
prompt with `10 82` (A3330, A3388 and D1101), and the V20i voice prompt with
`01 90`; all three are one-byte flag writes whose result a fresh state response
reports at the model's own offset. Multipoint is toggled with `0B 84` and the
peer actions are `0B 83` (forget, acknowledged), `0B 82` (connect) and `0B 81`
(disconnect); the last two are sent without a response, so a fresh complete
`0B 01` list confirms the addressed peer's connection flag. The A3876
colorful-light fields are written with the
legacy builders: `0E 87` enabled, `0E 82` brightness, `0E 84` auto-off minutes,
`0E 85` color and `0E 86` mode, plus `10 8C` for the balance byte (`balance +
100`). A brightness outside 1–10, an auto-off duration outside 1–120 or a
balance outside -6–6 is refused instead of being clamped, and a state byte
outside the measured values decodes as unknown (`None`) so it cannot confirm a
write. The virtual transports also answer a `01 05` identity read with the two
firmware strings and the synthetic serial, so both the identity and the
state-only discovery paths are exercised. They apply the equalizer, flag,
button action, reset, light and balance writes to the fixed reference bodies; a
reset restores each entry's first legacy table action on both TWS halves, which
is the legacy `default_status_collection` rule, not a device capture.

The equalizer is also gated on the TWS state. The legacy A3876 registration is
the `*_tws` equalizer variant, so its curve is not writable while the earbuds
report that they are not connected to each other. The A3330, A3388 and D1101
registrations use the plain equalizer module, but the shared client availability
rules hide the equalizer as a whole with one earbud, so the session applies the
same gate to all four models: a typed refusal at submission, a second check on
the fresh state before the write, and no `02 83`/`02 81` frame. The same rules
make LDAC read-only with one earbud, so the D1101 `01 FF` write is refused the
same way. A state flag byte that the measured layout does not define (for gaming
mode, LDAC or the inverted button flag) is reported as unknown rather than as a
confirmed off value, and a read-back carrying it does not confirm the switch.

The before/after frames of the session write tests are built by patching the
documented offsets of these fixed reference states, not by the driver codec or by
a mutable virtual responder. The A3330, A3388 and D1101 after-states patch only
the one measured curve; the repeated second channel is derived by the legacy
state-model rule, not patched as a second measurement. The A3876 after-state sets
both separately measured equalizer channels to the requested curve, matching the
legacy state modifier, which assigns the requested equalizer configuration to its
state after a write; whether the device reports the DRC block on the second channel
is not covered by a capture. The button, light and balance after-states patch the
single documented action or field byte; the reset is confirmed only by the
scripted ACK and its after-state is the unchanged read-back. The mutable virtual
transports are used only for the end-to-end `SessionHandle` scenario of the
button action and reset, the light fields and the balance, where the applied
state is checked by the same read-back. **No new physical capture was made for
these read-backs.**

## A3116 state and voice prompt reference

[a3116-state-reference.json](a3116-state-reference.json) records the A3116 state
and command reference. The state body comes from the legacy driver test
`manually_crafted_packet_matches_soundcore_app` in
[`lib/src/devices/soundcore/a3116.rs`](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/a3116.rs)
at the matrix revision `7e90bb78`. The reference replaces the legacy fixture's
synthetic `ABCDEFABCDEFABCD` serial at body offsets 10–25 with the model-prefixed
`3116TEST00000000` value. No real serial number or MAC address is present.

The A3116 frames carry **no trailing checksum**. The little-endian length field
counts the nine header bytes and the body; a 36-byte body in an `01 01` response
therefore has length 45. There is no checksum to mask or recompute. The new
session starts with the checksummed framing used by the other models and retries
the same connection without a checksum when no measured state arrives, which is
also how the virtual transport proves the framing. [A3116 driver](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/a3116.rs)

The state body is charging at 0, battery level at 1, volume at 2, an unknown byte
at 3, the auto power off duration byte at 4, firmware `38.39` at 5–9, the serial
at 10–25, the equalizer preset id at 26 and nine whole-dB band bytes at 27–35.
The legacy volume scale ends at 16, and the auto power off byte is one-based over
the 5, 10, 30 and 60 minute table.

[The state fixture](a3116-state.bin) is a 45-byte inbound `01 01` frame
with the synthetic serial and firmware 38.39; its SHA-256 is
`270d6caba495808d2ffea3cb89e9f4711493c209277a09acbc5182c047c8db7d`.
[The old-firmware fixture](a3116-old-firmware-state.bin) changes only the five
firmware bytes to `00.99`; its SHA-256 is
`c76dd7152a1bf53d5c7522b43a3b3248918f519e57a0491b4019cc2a0779ee63`.
Firmware below 38.39 does not answer the targeted `01 10` voice prompt read, so
the new session reports the flag as unavailable and rejects its write before
transmission. Firmware 38.39 and newer is read once during synchronization and
read back after the `01 90` write.
[The voice-prompt on reply](a3116-voice-prompt-on.bin) is a 10-byte inbound `01 10` frame with a one-byte flag; its SHA-256 is
`5cda820c414c0d179977a3117eb42bfa8d1467fd7dc5dc9bf471b03ca51b1256`.
[The voice-prompt off reply](a3116-voice-prompt-off.bin) is the same frame with the flag cleared; its SHA-256 is
`ac8777331aaea8d907783db8e84fd0ae323eab5ebec19c1957c28ec0fadb8876`.

The golden write frames in the reference come from the legacy builders:
`01 81` carries the volume byte, `02 81` the one-byte preset id, `02 83` the nine
band bytes, `01 83` the one-based duration, `01 90` the voice prompt flag and
`01 85` the empty power off action. The record tests confirm each write against a
fixed "after" state built by editing the documented offsets of the captured
state body, and each request against its golden frame and fixed acknowledgement,
so the mutable responder never supplies the evidence. The power off action is
confirmed by the empty `01 85` acknowledgement; the session then reports the
typed expected link termination when the link drops, without starting recovery,
and a lost acknowledgement is not reported as success.
**No capture of the empty `01 85` acknowledgement exists**, so its shape is
assumed from the checksum-less empty-ACK convention shared by the other write
commands, and the acceptance is verified on the virtual transport and the fixed
responder (`FixedA3116`) in the session tests, not against a hardware capture.
**No physical A3116 capture exists** for these sessions; the fixtures are derived
from the legacy driver test and its builders.

## Separate-identity TWS reference

The A3909, A3926, A3930 and A3951 drivers are the `separateIdentity` family: they
read the state with `01 01` and read the two firmware versions and the serial with
a separate `01 05` response. The state body carries no serial, so the new session
selects the model from the identity response only and keeps the firmware versions
from that same response.

The **A3909** identity and state frames come from the legacy driver test
`with_packet_from_issue_264` in
[`lib/src/devices/soundcore/a3909.rs`](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/a3909.rs),
added with the driver in commit `f47d0a77` and referring to the upstream issue 264
capture. The test registers the driver with a different `DeviceModel` label, but
the captured `01 05` serial carries the 3909 model prefix, so the frames are used
as A3909. The test's `01 05` body is `01.2801.28` followed by a real serial
number; [a3909-identity.bin](a3909-identity.bin) replaces the serial with the
synthetic `3909TEST00000000` value and recomputes the checksum.
[a3909-state.bin](a3909-state.bin) keeps the captured 36-byte body and recomputes
the checksum. The legacy parser consumes 35 bytes and leaves the last byte unread;
the fixture keeps it and the session accepts both lengths. The body contains no
serial, MAC or peer data that would need masking. Its layout is TwsStatus (2),
DualBattery (4), the equalizer preset id (2), Gender (1), AgeRange (1), the HearId
block (21) and four one-byte button entries (4). It carries **no equalizer band
block**: the preset id is the only equalizer field. A fresh state therefore
confirms a factory preset by id; a custom `FE FE` curve is transferred by the same
`02 81` body and confirmed only by the device acknowledgement (below).

**No physical A3926, A3930 or A3951 capture exists.** Their identity and state
frames are derived from the documented layout of the legacy parsers and
serializers at the same revision. The state body is TwsStatus (2), DualBattery
(4), `CommonEqualizerConfiguration<2, 8>` (18), Gender (1), AgeRange (1), then the
model block: the basic hear-id block (21) for the A3926 or the custom hear-id
block (39) for the A3930 and A3951, `ButtonStatusCollection<6>` (12), and for the
A3930 and A3951 SoundModes (4) and the side tone (1), plus wearing detection (1)
and touch tone (1) for the A3951. The A3951 fixed block therefore ends at body
offset 83: the side tone is 81, wearing detection 82 and touch tone 83; the
optional hear-id preset index and the new battery levels follow at 84–87. The
derived bodies were checked by parsing them with the
legacy parsers and every value except the layout is a synthetic example. The firmware strings
are synthetic (`01.60`, `01.70`, `01.80`), and the serials are
`3926TEST00000000`, `3930TEST00000000` and `3951TEST00000000`. Checksums are the
documented additive checksums.

| Fixture                                  | Length | SHA-256                                                            |
| ---------------------------------------- | ------ | ------------------------------------------------------------------ |
| [a3909-identity.bin](a3909-identity.bin) | 36     | `97d4e26800e17451da1ad6ce8f41df6b747ca483f0da96fa75862cde852f177a` |
| [a3909-state.bin](a3909-state.bin)       | 46     | `66997d55b6d3d5f6259ec888cd979b93b1121148fcc2eb174f5c40e271f7086a` |
| [a3926-identity.bin](a3926-identity.bin) | 36     | `d8b1f149f556ca29d92a70050a93d24070a3cdf32500a9957e434d05dbe1328e` |
| [a3926-state.bin](a3926-state.bin)       | 69     | `87b353c356a96054b6b2a8d4e23bb9073a341f702c7406dcbdcf0137c1b16088` |
| [a3930-identity.bin](a3930-identity.bin) | 36     | `35dee0de0cc3d6e0d734bd43906064d0799b4039d1952f3f3883bb4dbba2cfd4` |
| [a3930-state.bin](a3930-state.bin)       | 92     | `4c942577b64192db70c2e8ae518fa332e9bddc3a904586225329ead6ab1a43ab` |
| [a3930-ldac.bin](a3930-ldac.bin)         | 11     | `9ba4f5f99489540db90fd1ef482bdf1e34e2956a0ef89596cb0b6c2c0f071d15` |
| [a3951-identity.bin](a3951-identity.bin) | 36     | `36e4a32bebc2377d71303dababf2a2e76f854283d7d0759016dd7f3cd89b683e` |
| [a3951-state.bin](a3951-state.bin)       | 94     | `8c5f1a0874cbc571263e85c3793c3f82c7d6e731bb7a5c27d692d3a7eedb61dd` |
| [a3951-ldac.bin](a3951-ldac.bin)         | 11     | `d660ad97957993b54ac99d654d17977abfcdc27d3f170c5ed57dd24a35d68d0d` |

The `Length` column is the size of the complete committed frame or file, not
the decoded state body length used by Android fixtures. For example,
[a3909-state.bin](a3909-state.bin) is a 46-byte frame with a 36-byte body and
[a3951-state.bin](a3951-state.bin) is a 94-byte frame with an 84-byte body;
a checksummed `01 01` body is ten bytes shorter than its frame. The
checksum-less A3116 frames are the exception: their nine-byte overhead gives a
45-byte frame with a 36-byte body.

The LDAC fixtures are the `01 7F` replies the A3930 and A3951 drivers request
after the state: the A3930 fixture reports the flag off and the A3951 fixture
reports it on. The A3909 and A3926 drivers do not read LDAC.

The state begins with the family's TWS status: the host-device byte and the
connected flag at body offsets 0 and 1. The A3909 capture reports the flag off
(`01 00`), and the derived A3926, A3930 and A3951 bodies report it on (`00 01`,
`01 01` and `00 01`). The new session keeps the flag in the confirmed snapshot and
gates the equalizer exactly like the legacy `*_tws` modules: with one earbud
disconnected a write is rejected before a frame is transmitted. The A3909
equalizer module has no TWS gate in legacy, so its equalizer writes stay available.
Because the A3926, A3930 and A3951 bodies are derived and not measured, their
disconnected variants in the tests are produced by editing this documented flag
byte; a physical capture of either TWS state would replace that derivation.

The equalizer writes are derived from the legacy builders, not from a capture:

- The A3909 writes factory presets and custom curves. The `02 81` body carries the preset id and both
  eight-band channels in the model's whole-decibel scale (`value + 12`), which is
  the legacy `set_equalizer` body for the A3909 `EqualizerConfiguration`
  bounds of -12 to 12 dB. The preset table is the legacy one. The A3909 capture
  reports the `FE FE` custom preset, which is outside the table; the legacy parser
  derives the zero curve for it. The write body for preset 1 (`Acoustic`) is
  `01 00 10 0D 0E 0E 10 10 10 0E` repeated for both channels; no legacy golden
  frame exists, so the test pins this literal from the documented layout and the
  session confirms it from the preset id in a fresh `01 01` reply.
- The A3926 basic hear-id variant writes the preset, the two eight-band channels,
  the gender, the age range and the basic hear-id volume and time. The legacy
  `EqualizerWithBasicHearIdStateModifier` adapts the basic block into the shared
  `SetEqualizerAndCustomHearId` builder, which is the source of the field order.
- The A3930 and A3951 custom hear-id variant writes the preset, the favorite music
  genre, the two channels, the gender, the age range, the custom hear-id volume,
  time, type and custom channel, and ends with the active compressed curve.
- Both variants select `03 86` instead of `03 87` and replace the hear-id blocks
  with absent markers when the state reports the age range `0xFF`.
- The trailing active curve is the legacy dynamic-range-compression output, so the
  models crate carries that algorithm. The legacy test
  `set_equalizer_and_custom_hear_id.rs::it_matches_a_generated_packet_with_hear_id_set`
  fixes a full `03 87` frame, and the models test
  `reproduces_the_legacy_golden_equalizer_body` rebuilds that body from a state
  with the same hear-id fields. The state carries the genre as one byte, so the
  published two-byte genre `FE FE` becomes `FE 00` in a write built from a state.
- The `06 81` sound-mode write repeats the state's noise-canceling, transparency
  and custom fields and changes only the ambient byte. The A3930 driver offers the
  normal and transparency ambient modes, the A3951 also offers noise canceling.
- The A3930 driver explicitly selects the trailing checksum. The modular core
  frames every model with that trailing checksum, so the fixture and identity
  frames keep it without a separate mode.

The session replay compares each outgoing write with the published body and
confirms the result from a fresh `01 01` reply. For the A3926, A3930 and A3951
the equalizer confirmation requires the same curve on both state channels: a
reply that changed only the first channel does not produce `Applied`. The A3909
state carries no band block: its decoder derives both channels from the preset
id, and the session confirms a factory preset by that id in a fresh `01 01`
reply (`confirms_the_a3909_preset_equalizer_write`); a custom `FE FE` curve is
acknowledged only.

**The A3926, A3930 and A3951 equalizer read-back is synthesized, not measured.**
No physical `01 01` reply after `03 87` exists for these models. The session test
builds its after-write body from the derived state by replacing the preset id and
both eight-band channel blocks with the requested curve, so it shows that the
codec decodes the requested bytes back to the requested curve, not that the
device applies or reports them. The second channel and the curve the device
actually applies are unmeasured. The `03 87` body ends with the DRC curve that
[the `apply_drc` documentation](../crates/models/src/separate_identity.rs) calls
the one the device puts in effect; if the device reports that curve in the fresh
`01 01` reply, the requested-curve match on both channels fails and the write is
not confirmed. A physical capture of the post-write `01 01` reply is required to
lift this.

The A3909 custom replay pins two `02 81` bodies from the legacy builder at
`7e90bb787a6f7a4f925f1c10a98f48f4b5006413`. Both have the `FE FE` marker and
two copies of the eight whole-decibel bands. The first channel of the non-flat
curve is `06 09 0C 0F 12 0B 0D 0E`. The flat channel is eight `0C` bytes.
The virtual reply is the empty `02 81` acknowledgement from the legacy
`SET_EQUALIZER_OK` contract. The masked A3909 state fixture for firmware 01.28
supplies the pre-write state. Its `01 01` body carries the preset id at offsets
6–7, and the legacy parser derives a zero curve for `FE FE`. A matching ACK
returns `Accepted` with the last confirmed snapshot for a custom curve queued
as a quick preset. An ACK timeout on that write returns `Unconfirmed`. Because an
empty `02 81` acknowledgement carries no request ID, that timeout leaves the
command ambiguous on the current connection: the next ACK-only `02 81`
custom-curve write is refused after its fresh pre-read and before its frame with
`CommandError::AcknowledgementAmbiguous` until a new session or an internal
reconnect clears the connection state. A late ACK never confirms a later write,
including a factory preset. Live writes still use the normal interval and wait
until their own deadline when the ACK cannot be attributed; a factory preset then
starts read-back at its own ACK deadline. Unrelated opcodes remain usable. The
two write bodies and the ACK are protocol references for the virtual test.
[Session replay](../crates/session/tests/separate_identity_family.rs)

The **HearID variants follow the legacy registrations.** The A3909 state parses
a HearId block, but the legacy driver registers no HearID setting and writes the
equalizer with `set_equalizer`. Both factory and custom writes use that body,
which has no HearID fields.
The A3926 registers the basic HearID modifier: its `03 87` body repeats the
state's volume and time with the default genre and type and an absent custom
channel. The A3930 and A3951 register the custom HearID modifier: their `03 87`
body also carries the state's genre (one byte), type and custom channel. Both
variants switch to `03 86` and absent markers when the age range is `0xFF`. The
models tests pin those bodies and verify that the state's HearID enable byte is
not part of the write, as in the legacy builder.

Gesture writes are ported from the legacy `button_configuration` module. The
`04 81` body is the legacy `SetButtonConfiguration` body `[side, button_id,
action_id]`. The A3909 registration lists four entries (left/right double and long
presses) with the action table `{0, 1, 2, 3, 5}`, one action byte each and no
enabled flag; a disabled entry is marked by the `0x0F` sentinel, which the same
one-byte write re-enables. The A3926, A3930 and A3951 registrations list six
entries (double, long and single press for each side). Their double and long
presses use `ActionKind::TwsLowBits`, so the write replaces the half of the action
byte the fresh TWS status selects and keeps the neighbouring half; their single
presses carry one action id. The action tables are `COMMON_ACTIONS` (`{0..6}`) for
the A3926 and A3951 and `COMMON_ACTIONS_WITHOUT_SOUND_MODES` (`{0,1,2,3,5,6}`) for
the A3930. A read-back compares the half that was selected when the
write was built, so a TWS change between the write and the reply cannot move the
confirmation to the other half. The state button block is four one-byte entries
at body offsets 31–34 for the A3909, or the twelve-byte enabled/action block at
47–58 for the A3926 and 65–76 for the A3930 and A3951. The read-back fixtures are
the published bodies with only those documented offsets changed, the same
`protocolFixture` convention as the TWS flag; a physical capture would replace
the derivation.

A button the confirmed state reports disabled is enabled with the legacy
two-frame sequence: the `04 81` action frame followed by the `04 83` enabled
flag. Both frames are one session command; each waits for its own
acknowledgement, so an unconfirmed intermediate frame stops the sequence, and
the fresh read-back must report the changed action half and the enabled flag.
The `04 83` body is the legacy `SetButtonConfigurationEnabled` body
`[side, button_id, enabled]`; the family's `EnabledFlagKind::Single` writes the
flag as one byte. Disabling through the same flag goes through the legacy
`DisablingOneSideDisablesOther` registration, which changes the other side of
the press kind in one user action, so the one-command contract refuses it and
the session reports the button as unavailable instead of changing it one
way. An unrecognized enabled flag or TWS status is still refused before a frame
(`DispatchError::ButtonsUnavailable`), as in the previous build.

The A3951 flags are the shared one-byte writes: touch tone writes `01 83` with
`01`/`00` and is confirmed from body offset 83, and wearing detection writes
`01 81` with `01`/`00` and is confirmed from body offset 82. The side tone at
body offset 81 stays read-only: the legacy driver parses the byte but registers
no setting and defines no write body. An unknown flag byte at 82 or 83 decodes
as `None` and refuses the write before the frame.

The A3951 LDAC write is `01 FF` with the requested one-byte flag, the legacy
`FlagConfiguration` with `FlagVerification::Targeted`. It is confirmed by the
dedicated `01 7F` read, whose reply must carry the requested flag, and then by a
fresh `01 01` snapshot of the current connection; a contradicting snapshot stays
unconfirmed. The `01 01` body carries no LDAC byte, so the confirmed flag is
kept as connection evidence and merged into the snapshot. The shared client rule
makes LDAC read-only while the state reports one earbud, and the session refuses
the write before the frame in that state. The `a3951-ldac.bin` fixture is the
recorded `01 7F` reply (flag on); the virtual device changes that stored flag on
`01 FF`, so the settings-cycle test exercises the targeted read and the
fresh snapshot rather than a reply built by the codec under test.

The A3951 `06 81` write repeats the state's noise-canceling, transparency and
custom fields and changes only the ambient byte. The sub-modes come from the
A3951 registration's own values: noise canceling is transport (`0`), outdoor
(`1`), indoor (`2`) or custom (`3`) with a `0..=10` custom level, and
transparency is fully transparent (`0`) or vocal mode (`1`). A byte outside those
sets decodes as unknown and refuses the write before the frame.

The reset action is the legacy `04 82` request with an empty body. The
post-reset button set is not measured, so A3926, A3930 and A3951 log it as
`acceptedAck`: only the matching device acknowledgement accepts it, and a missed
acknowledgement stays a typed `Unconfirmed(Timeout(Receive))` even after the
state read that follows. The A3909 registration has no reset module, so
`ResetButtons` is rejected for it with `InvalidButtonReset`.

## A3035 and A3040 state reference

[a3035-state-reference.bin](a3035-state-reference.bin) and
[a3040-state-reference.bin](a3040-state-reference.bin) are the complete inbound
`01 01` frames built from the single state example in the legacy driver unit
tests `with_known_good_packet` at revision `7e90bb78`
([A3035 driver](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/a3035.rs),
[A3040 driver](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/a3040.rs)). The state bodies are
95 bytes and 142 bytes; the legacy parser reads a known prefix and tolerates the
trailing unknown bytes, which the published frames keep (3 for A3035, 7 for
A3040). The fixtures are derived from those legacy examples, not from a new
physical capture.

The source example carries a device serial at body offsets 7–23. The A3040
serial includes the reversed Bluetooth address, so both serials are replaced
with the synthetic model-prefixed values `3035TEST00000000` and
`3040TEST00000000` at the same offsets and each checksum is recalculated. No
real serial number or MAC address is committed. The frame SHA-256 values are
[A3035](a3035-state-reference.bin) `8b363db428a9fc91e1847c13ae360b1ff416eadd1795f21ad4582fd40e3d73ae`
and [A3040](a3040-state-reference.bin) `e51f12a778001a8c3b20b2ee73976e010fbe70585c478bed635bdea67115a55f`.

The A3035 reference reports firmware `06.87`, 100% device battery, noise
canceling, the SoundcoreSignature curve, auto power off `90m`, the BassUp
double-press action, a noise-canceling and transparency cycle without normal
mode, the high-volume limiter disabled at 90 dB, dual connections disabled,
LDAC enabled, auto play/pause enabled, the power-on battery notice enabled and
the voice prompt enabled. The A3040 reference reports firmware `02.34`, 60%
device battery, noise canceling, the Rock preset curve, auto power off `30m`,
the BassUp double-press action, all three modes in the cycle, the high-volume
limiter disabled at 90 dB, dual connections enabled, LDAC disabled, the voice
prompt and the low battery prompt enabled, and no auto play/pause flag.

The state body carries the current equalizer curve at the same offsets on both
models. The preset id is a little-endian `u16` at body offsets 23–24 and the ten
band gains are the bytes at 25–34. A band byte is the gain in tenths of a
decibel offset by 120 (`78` is 0 dB, `3C` is −6 dB); a first band byte of `FF`
means the state carries no curve. These are the documented offsets the
fixed-state equalizer tests edit; no other state byte changes between the fixed
before and after frames.

The write bodies are derived from the legacy builders and their unit-test
examples; the session tests compare the complete outgoing frames against them:

- The `06 81` sound-mode body is six bytes. A3035 sends
  `ambient, (custom<<4)|adaptive, ambient, noise-canceling mode, wind, custom transparency`;
  A3040 sends
  `ambient, (manual<<4)|adaptive, transparency mode, noise-canceling mode, wind, manual transparency`.
  Both models clamp the packed noise-canceling values the way the legacy
  structures do.
- The `03 87` equalizer write is 53 bytes for A3035 and 93 bytes for A3040. Both
  repeat the requested ten-band curve, echo the state's hear-id fields with hear
  id disabled, and append the curve after the legacy dynamic range compression.
  The reference bodies for the SoundcoreSignature, Acoustic and custom curves
  are recorded in
  [the model tests](../../core/crates/models/tests/a3035_a3040.rs).
- The `01 86` auto power off body is `enabled, duration index` with the same
  half-hour table the A3028 family uses.
- The remaining settings use the legacy commands with their measured state
  offsets: `04 81` button double-press, `06 82` ambient sound-mode cycle,
  `20 82` and `20 81` high-volume limiter, `0b 84` dual connections, `01 ff`
  LDAC (confirmed through the dedicated `01 7f` request), `01 81` auto
  play/pause, `01 ae` voice prompt and `01 af` battery/low battery prompt.

The session tests replay fixed before/after frames for the reviewed writes: each
body is the reference state with its documented field offsets edited, so the
expected read-back is independent of a mutable virtual device. The `03 87`
equalizer write is confirmed the same way: the after state is the reference
`01 01` frame with only the documented preset and band offsets edited, so its
confirmation does not depend on a transport that applies the write to its own
snapshot. The virtual transport still applies and confirms the same `03 87`
write as an end-to-end scenario. The fixed replays are
`confirms_the_a3035_custom_equalizer_from_fixed_states` and
`confirms_the_a3040_custom_equalizer_from_fixed_states`;
`an_unchanged_fixed_state_does_not_confirm_the_equalizer_write` shows that the
acknowledgement alone never confirms the curve. The `04 81` double-press byte at
body offset 67 (A3035) and 47 (A3040) reports the explicit disable `0F` and the
BassUp action `7` as distinct values; any other byte, like a missing field,
yields no confirmed value. Only `0F` confirms a disable, an unknown byte never
confirms one, a write from an unknown value is rejected before any frame, and a
state that reports `0F` still admits enabling the action again.
The `01 86` auto power off index is decoded only inside the four-entry half-hour
table (`0..=3`);
an unknown index makes the setting unavailable, and a disable is rejected before
any frame instead of repeating the unchecked index. The dedicated `01 7f` reply
confirms the LDAC flag, but the following `01 01` snapshot is the source of
truth for the published state: a snapshot opposite to the confirmed flag is
reread until the confirmation deadline and the write is then reported as
unconfirmed, never as applied with the opposite snapshot. The dedicated `01 7f`
reply is decoded only at the documented `0` and `1` values; any other byte
reports no flag, so it cannot confirm either direction and the wait ends
unconfirmed. The boolean settings bytes (LDAC, dual connections, auto
play/pause, the battery and low battery prompts, the voice prompt and the
high-volume limiter enable byte) are decoded the same way: only `0` and `1` are
known values, and any other byte makes the setting unavailable, so it can
neither confirm an enable nor a disable. The `0b 84` enable
switch is confirmed by the state flag alone. The conditional `0b 01` connection
list, the forget action and its masked fixture are covered in
[A3035 and A3040 dual-connections peer list](#a3035-and-a3040-dual-connections-peer-list).

No identity response is recorded for either model, so the sessions identify them
from the state serial, as the A3028 family does. No physical A3035 or A3040
capture exists for these sessions: the virtual transport replays the reference
state with its checksums recomputed and applies the documented write effects,
and the fixed-state tests replay fixed frames whose only edits are the documented
field offsets.

## A3035 and A3040 dual-connections peer list

[a3035-a3040-peers-page-1.bin](a3035-a3040-peers-page-1.bin),
[a3035-a3040-peers-page-2.bin](a3035-a3040-peers-page-2.bin) and
[a3035-a3040-peers-after-forget.bin](a3035-a3040-peers-after-forget.bin) are the
fixed inbound `0B 01` pages that exercise the family's multipoint list. The
format comes from the legacy driver, not from the code under test:

- [request_dual_connections_devices](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/common/packet/outbound/dual_connections.rs)
  sends `0B 01` with an empty body.
- [take_dual_connection_devices](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/common/modules/dual_connections.rs)
  reads the pages right after a state whose dual-connections flag is enabled and
  stops at the page numbered by the total.
- [A3035 driver](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/a3035.rs) and
  [A3040 driver](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/a3040.rs) gate the read on the
  state's dual-connections flag.
- [DualConnectionsDevicePacket](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/common/packet/inbound/dual_connections_device.rs)
  defines the page container: the total page count, the one-based page index and
  then the device records.
- [DualConnectionsDevice](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/common/structures/dual_connections.rs)
  defines a 40-byte record: a one-byte length (`0x28`), the connection flag, a
  six-byte Bluetooth address and a zero-padded 32-byte name.

The two peers and both connection flags are the ones in the A3035 legacy driver
test `realistic_dual_connections_devices`. The measured two-page container is
the one in
[a3953.rs::parses_real_dual_connections_device_list_capture](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/a3953.rs).
**No A3035 or A3040 peer-list capture exists**, so the published pages are a
`protocolFixture`: the same two records are repartitioned into one record per
page to exercise page collection, and the after-forget page is the remaining
first record with a total page count of one. The peer addresses
(`02 11 22 33 44 55`, `02 11 22 33 44 66`) and names (`Synthetic Peer One`,
`Synthetic Peer Two`) are synthetic placeholders; no real peer identifier is
published, and the frame checksums are computed over these exact bytes. The
reference JSON records the hex, derivation and masking:
[a3035-a3040-peers-reference.json](a3035-a3040-peers-reference.json).

| Fixture                                                                  | SHA-256                                                            |
| ------------------------------------------------------------------------ | ------------------------------------------------------------------ |
| [a3035-a3040-peers-page-1.bin](a3035-a3040-peers-page-1.bin)             | `cf6d6453bf41afa28a1795c501571f9ee8dcbafb75e2f66e131554cf8b9c22e7` |
| [a3035-a3040-peers-page-2.bin](a3035-a3040-peers-page-2.bin)             | `5caffab0c47d68fa527e4818a8a27a1576e01be0deb8e733e4d63426abf61b33` |
| [a3035-a3040-peers-after-forget.bin](a3035-a3040-peers-after-forget.bin) | `cf8fdff699e4c6c0ee8747f072cc85a658a5b2f8f311390bacb80bea20d684aa` |

The model parser publishes each peer's connection flag together with an opaque
`PeerId`; the id, not the position, addresses a peer command and stays valid for
the same device when the list shifts. Names are dropped while
parsing. The six address bytes stay inside the opaque page and list values
because the `0B 83` forget command needs them. They are returned only as the
opaque `PeerCommandBody` that `DualConnectionsPeers::peer_command_body` produces,
which exists so the session can build that outbound frame body. Without the
internal feature the body exposes no bytes: the raw bytes are reachable only
through the `#[doc(hidden)]` `into_frame_body` hook, compiled with the
`peer-frame-internals` Cargo feature that `openscl4-session` enables. That hook
is an internal integration seam, not a privacy barrier: Cargo unifies features,
so a crate that depends on both `openscl4-models` and `openscl4-session` compiles
it too. The guarantee is that the published interface, `Debug`, the logs and the
diagnostic export stay address-free: an address is never published as a peer
entry or formatted by a `Debug` form. The diagnostic export keeps inbound pages
as metadata only and masks the address of an outbound `0B 81`/`0B 82`/`0B 83`
body. The outbound forget frame for the second position is the fixed
`08 ee 00 00 00 0b 83 10 00 02 11 22 33 44 66 a6` from `dual_connections_forget`.
No captured `0B 83` response body exists; the fixture reply is the same command
with an empty body, and the session does not treat it as confirmation. It
re-reads `0B 01` and confirms the expected removal from the after-forget page.
The legacy driver sends `0B 81` and `0B 82` without waiting for a response.
The session uses the same send path. A fresh complete `0B 01` pre-read settles the no-op and
the two-source limit, and another complete list must confirm the same `PeerId`
connected or disconnected; an incomplete list never confirms
(`core/crates/session/tests/a3005_a3035_a3040_peers.rs::connect_and_disconnect_confirm_from_fresh_lists`).

The models tests
`core/crates/models/tests/a3035_a3040.rs::reads_the_dual_connections_peer_pages_without_publishing_identifiers`
and `...::releases_a_peer_address_only_as_the_peer_command_body` parse both pages
and check that no address or name survives the published peers. The second test
is compiled only with the `peer-frame-internals` feature, because the
feature-gated `into_frame_body` frame hook is the only release path it exercises;
in a build that does not enable the feature the hook is not compiled at all. The
session tests
`core/crates/session/tests/a3035_a3040.rs::reads_the_a3040_peer_list_and_publishes_only_connection_flags`,
`forgets_a_peer_and_confirms_it_from_a_fresh_list` and
`exports_peer_pages_as_metadata_and_masks_the_peer_address` cover the conditional
read, page reassembly, the forget confirmation and the diagnostic masking.

## A3004, A3005 and A3033 state references

[a3004-a3005-a3033-reference.json](a3004-a3005-a3033-reference.json) records the
state bodies and write frames for the Q20i (A3004), Q11i (A3005) and Life 2 Neo
(A3033) at the legacy revision above. The reference carries the full state body,
the outbound frames and the expected read-back frames for every operation. All
published frames replace the device serial with the synthetic model-prefixed
ASCII value `3004TEST00000000`, `3005TEST00000000` or `3033TEST00000000` at the
parser's serial offsets and recalculate the checksum. The A3004 capture carried a
MAC-derived serial; no real serial or MAC remains.

| Fixture                            | Source                                                                          | SHA-256                                                            |
| ---------------------------------- | ------------------------------------------------------------------------------- | ------------------------------------------------------------------ |
| [a3004-state.bin](a3004-state.bin) | captured Q20i state in `tools/soundcore-device-faker/devices/a3004.toml`        | `1627262a78d6f2fe37b5769f5da5351efc9b932662b0e9965618c61b3d1f06a4` |
| [a3005-state.bin](a3005-state.bin) | captured example in `lib/src/devices/soundcore/a3005.rs::matches_soundcore_app` | `1645021f2bf9c8ce44d068f0ba491dcb15bb681abb3db8d9aca788ba22c820eb` |
| [a3033-state.bin](a3033-state.bin) | derived from the legacy serializer                                              | `636b097acc75a5626fa3612de4812ecbc6321d2ac22699cdfc44ecc72a1d5f66` |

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
document that no A3005 peer capture exists, that the published list carries no
address or name (only the connection flag and an opaque `PeerId`) and that the
forget action is confirmed by a fresh list read.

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

The page container and its record layout are the shared legacy format described above.

- [A3005StateUpdatePacket](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/a3005/packets/inbound/state_update.rs)
  reports the dual-connections enabled flag that gates the read.
- The page container and record layout are the same shared legacy format.

- [dual_connections_forget](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/common/packet/outbound/dual_connections.rs)
  builds the `0B 83` body from the six address bytes of the selected record; the
  legacy driver waits for a reply matching the command only.

The page container is measured on the A3953 capture in
[a3953.rs::parses_real_dual_connections_device_list_capture](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/a3953.rs),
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

The model parser publishes each peer's connection flag together with an opaque
`PeerId`; the id, not the position, addresses a per-peer command and stays valid
for the same device when the list shifts. Names are dropped while
parsing. The six address bytes stay inside the opaque list value because the
`0B 83` forget command needs them. The opaque command body exposes no bytes
without the internal feature: the raw bytes are reachable only through the
internal, doc-hidden frame hook, compiled with the `peer-frame-internals`
feature that `openscl4-session` enables. The hook is an integration seam, not a
barrier: Cargo unifies features, so a crate that depends on both
`openscl4-models` and `openscl4-session` compiles it too. The guarantee is that
the published values, `Debug`, the logs and the diagnostic export stay
address-free. The diagnostic export keeps inbound pages as metadata only and
masks the address of an outbound
`0B 81`/`0B 82`/`0B 83` body. The outbound forget frame for the
second position is the fixed
`08 EE 00 00 00 0B 83 10 00 02 11 22 33 44 66 A6` from
`dual_connections_forget`. No captured `0B 83` response body exists; the fixture
reply is the same command with an empty body, and the session does not treat it
as confirmation. It re-reads `0B 01` and confirms the expected removal from the
after-forget page; a missing acknowledgement is handled by the same independent
list check. The legacy driver sends `0B 81` and `0B 82` without waiting for a
response. The session uses the same send path. A fresh complete `0B 01` pre-read
settles the no-op and the two-source limit, and another complete list must
confirm the same `PeerId` connected or disconnected; an incomplete list never
confirms.

The models test
`core/crates/models/tests/a3004_a3005_a3033.rs::reads_the_a3005_dual_connections_peer_pages_without_publishing_identifiers`
parses all three pages, checks the opaque list operations and checks that no
address or name survives the published values. The feature-gated test
`the_peer_frame_internals_feature_unwraps_the_a3005_peer_address`, which runs
when the build enables the internal feature, checks the six bytes the hidden
frame hook returns. The session tests
`forgets_the_a3005_peer_by_its_identity_and_confirms_it_from_a_fresh_list`,
`forget_is_confirmed_when_the_device_acknowledgement_is_missing`,
`forget_reports_a_mismatch_when_a_different_peer_is_listed`,
`connect_and_disconnect_confirm_from_fresh_lists` and
`exports_the_a3005_forget_frame_with_a_masked_peer_address` cover the forget
confirmation, the acknowledgement and re-read failure paths, the fresh-list
confirmation of connect/disconnect and the diagnostic masking.

## A3944, A3945, A3948 and A3959 state reference

[a3944-a3945-a3948-a3959-state-reference.json](a3944-a3945-a3948-a3959-state-reference.json)
records the derived bodies and the golden write frames of the four
`dualState`/`dualWithPeers` drivers. Each `01 01` body comes from a legacy driver
test example documented by that driver's state parser. The 16-byte serial at
body offsets 16–31 is replaced with the synthetic model-prefixed
`3944TEST00000000`, `3945TEST00000000`, `3948TEST00000000` or
`3959TEST00000000` value, and the additive frame checksum is recomputed. **No
physical capture of these models is recorded**; the virtual transport replays
the derived frames.

| Fixture                                                                  | Body | SHA-256                                                            |
| ------------------------------------------------------------------------ | ---- | ------------------------------------------------------------------ |
| [a3944-state.bin](a3944-state.bin)                                       | 88   | `f4229f6f9449cecd8f483e985e6d41fc9b31e1697d05df1f606c96c1a383f64c` |
| [a3945-state.bin](a3945-state.bin)                                       | 72   | `cb3956e551d585e79072980d9e8e67cd64be75ee225b67b76fb56161ca1ce91d` |
| [a3948-state.bin](a3948-state.bin)                                       | 88   | `002c1f6bf007aefd1abcbb85bd1915a11bc3754c506afe247e3e9f52db38aa0e` |
| [a3959-state.bin](a3959-state.bin)                                       | 91   | `7bb620e70a87b5ee10b56522e05ef6effd86109e5ff5d71437cd782db05cea64` |
| [a3959-gaming-unavailable-state.bin](a3959-gaming-unavailable-state.bin) | 91   | `078a978829b855c2b13356f725ff75925a2f9ba06e606b27326970c04e6ca63d` |

The family shares the serial, firmware and battery fields at offsets 16–31,
6–10, 11–15, 2 and 3. A3944, A3945 and A3948 read the five-step battery scale;
A3959 reads the ten-step scale at the same offsets. A3945 additionally reports
the case battery at offset 69 on the five-step scale; the other three layouts
have no case field. The TWS-connected flag is at offset 1 in every layout.
The equalizer preset id is at offset 32–33 in every layout. A3944, A3948 and
A3959 carry one ten-band curve at 34–43; A3945 carries two separate channels at
34–43 and 44–53, and the session keeps both. A3944's parser documents 73 bytes
and ignores the example's trailing 15 bytes, while A3948's parser documents the
same trailing block. A3945 documents 72 bytes. The gaming-mode flag is at A3945
offset 68 and A3959 offset 78. A3959 sound modes are at 64–70, auto power off at
75–76, and the P30i firmware boundary for gaming mode is `01.60`: the captured
01.59 body has no flag and the captured 01.64 body does. The button entries are
two bytes each at 55–66 for A3944 and A3948, two bytes each at 54–65 for A3945
and one action byte each at 55–62 for A3959. Touch tone is the byte at 72 for
A3944, A3948 and A3959 and at 66 for A3945. The A3959 ambient sound mode cycle
byte is at 63: the measured `0x33` keeps the three legacy mode flags in bits
0–2, and its reserved upper bits are outside the transferred setting.

The A3944 and A3948 writes use `02 83`, the A3959 write uses `02 83`, and the
A3945 two-channel write uses `02 81`. The DRC writes append the legacy
`apply_drc` copy of the curve; the A3944 Acoustic and A3959 legacy equalizer
bodies are reproduced byte for byte by the new driver. The A3959 `06 81`
ambient-mode write repeats the mode around the five preserved controls. Gaming
mode writes `01 87` with one byte, and auto power off writes `01 86` with the
enabled flag and the ten-minute-step duration index.

Button actions write `04 81` with `[side, button_id, action byte]`; the legacy
A3948 test records `04 81 01 00 60` for the right double press and the legacy
A3959 test records `04 81 00 02 F0` for the left single press plus
`04 81 00 02 FF` for the disabled action. The A3944 and A3948 registrations set
`ignore_enabled_flag`, so their per-button enabled byte is ignored: a button is
disabled only when its action nibble is the measured `0xF` action, and the
session confirms those writes by the action alone. The A3945 registration is the
enabled-flag variant: it offers `COMMON_ACTIONS_WITHOUT_SOUND_MODES`
(`{0, 1, 2, 3, 5, 6}`), and enabling a disabled button is the legacy two-frame
sequence — `04 81` with the action, then `04 83` with the enabled flag — sent as
one session command and confirmed by a fresh read-back. The A3945 fixture
reports every button disabled, so the session test derives the applied state by
setting the documented enabled byte and action byte; no physical capture of a
post-write `01 01` reply exists. Touch tone writes `01 83` with one byte. The
equalizer write is refused while the TWS status reports one earbud; A3945, A3948
and A3959 also register the legacy `*_tws` equalizer module, and the A3944 write
follows the shared client rule that hides the equalizer with one earbud.

The legacy driver resets the button configuration with an empty `04 82` frame
built by its reset-button state modifier. The action has no measured post-reset
state, so the session accepts it only from a matching empty `04 82`
acknowledgement and a state read after the acknowledgement deadline is a typed
`Unconfirmed`. The A3944 driver does not register the reset module, so its
capability is absent.
The A3945 registration mounts the shared wearing-detection flag: the flag is the
state byte at offset 67 and its write is the shared one-byte `01 81` body (`01`
enabled, `00` disabled). Any other byte decodes as unknown, and the write is
refused before the frame; the other three layouts carry no such flag.
The A3959 seven-byte `06 81` block carries five single-command sub-fields: the
noise-canceling mode (manual, adaptive or multi-scene), the manual strength
(1–5), the adaptive sensitivity level (0–10), wind-noise suppression and the
multi-scene scenario. Each write changes one field and echoes the other six,
and a change whose legacy migration requirement is not already met — for
example the noise-canceling mode while the ambient mode is Normal — is refused
with `AncSubmodeMigration` naming the missing parent step. The ordered legacy
migration sequence is not imitated. The adaptive strength and the wind-noise
detection bit stay read-only, as in the legacy setting handler.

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
A button the confirmed state reports disabled is enabled by one command that
sends both legacy frames, the `04 81` action frame followed by the `04 83`
enabled frame; both frames wait for their empty acknowledgement and the fresh
read-back confirms the changed action half and the enabled flag. A one-command
disable stays a typed refusal because the legacy registration either has no
individual disable or changes the other side of the press kind in the same
action. This is a confirmed operation, not a blocker. Touch tone is
the one-byte `01 83` body; an unrecognized flag byte decodes as unavailable and
refuses the write before the frame. The reset has no readable setting: only an
actual `04 82` acknowledgement accepts it, and a missed acknowledgement is a
typed `Unconfirmed` even when a state read follows.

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
reports disabled is enabled by one command that sends both legacy frames, the
`04 81` action frame followed by the `04 83` enabled frame; both frames wait for
their empty acknowledgement and the fresh read-back confirms the changed action
half and the enabled flag. A one-command disable stays a typed refusal because
the legacy registration either has no individual disable or changes the other
side of the press kind in the same action; the matrix records the action write
as `confirmedReadBack`, not a blocker. The outbound
frames and empty acknowledgements in
[the reference file](a3933-a3939-state-reference.json) are derived from the
legacy builders and `Outbound::ack()`.

## A3027 and A3030 state reference

[a3027-state.bin](a3027-state.bin) and [a3030-state.bin](a3030-state.bin) are
71-byte inbound `01 01` frames with a 61-byte body. The body layout is taken from
[the legacy A3027 state parser](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/a3027/packets/state_update_packet.rs):
a single battery at 0, the eight-band custom curve at 2–11, gender and age range
at 12–13, the two absent hear-id channels and their timestamp at 14–34, normal
sound modes at 35–38, firmware `01.20` at 39–43, a 16-byte serial at 44–59 and
the wearing-detection flag at 60. The optional touch flag documented at body
offset 61 is absent, so both frames are 61 bytes. The wearing-detection byte is
decoded strictly: only `0` and `1` are confirmed values, and any other byte stays
unknown, refuses the write before a frame and never confirms a read-back.

**No physical A3027 or A3030 capture exists** for these sessions: the bodies are
reconstructed from the legacy layout, not measured over RFCOMM. The serials are
the synthetic model-prefixed values `3027TEST00000000` and `3030TEST00000000`. No
real serial or Bluetooth address was used, so no identifier needed masking; the
frame checksums were computed with the protocol encoder. The
[a3027-state.bin](a3027-state.bin) frame SHA-256 is
`3fc4763b27cd5b566feb6832a4aea363ea8b826cad3ce1c442756ced11262fc1`. The
[a3030-state.bin](a3030-state.bin) frame SHA-256 is
`2dfd0d8f00495c36f5712ad92da103afb00a5dd8b0409b05de92306130f24e16`.

The independent session replay
[a3027_family_replay.rs](../../core/crates/session/tests/a3027_family_replay.rs)
patches these documented body offsets to build the fixed states before and after
each write; it asserts the outgoing frames as fixed legacy bodies instead of
letting a mutable virtual responder confirm its own writes.

The pair's state shares the A3028 body through offset 59 and then carries the
wearing-detection flag instead of the A3028 extra-fields block. The legacy flag
pipeline writes it with `01 81` and a one-byte body, does not wait for a
response, and verifies the change with a state read
[flag write](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/common/write.rs). The virtual
transport replays these bodies, applies the writes and confirms each result with
a fresh state read; when the virtual device recognizes a `01 81` body it updates
offset 60 without an acknowledgement.

## A3031 identity and state

[a3031-identity.bin](a3031-identity.bin) is a 36-byte inbound `01 05` frame with a
26-byte body: the two five-byte firmware versions `01.10` and `01.20` followed by
the synthetic 16-byte serial `A3031TEST0000000`. Its layout is
[the shared serial-number-and-firmware parser](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/common/packet/inbound/serial_number_and_firmware_version.rs).
[a3031-state.bin](a3031-state.bin) is a 54-byte inbound `01 01` frame with a
44-byte body: TWS status at 0–1, the two battery levels at 2–3, the equalizer
preset and both eight-band channels at 6–23, six button statuses at 24–35, normal
sound modes at 36–39, side tone at 40, touch tone at 41 and auto power off at
42–43. The state carries no serial by design; the model code comes from the
separate identity response.

**No physical A3031 capture exists** for these sessions: both bodies are
reconstructed from
[the legacy A3031 state parser](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/a3031/packets/state_update_packet.rs).
The serial is the synthetic model-prefixed value above. No real serial or
Bluetooth address was used, so no identifier needed masking; the frame checksums
were computed with the protocol encoder. The
[a3031-identity.bin](a3031-identity.bin) frame SHA-256 is
`cf11cdc112fc500291bccec2d889b605a14579ee610b9510c4c3e510aa0fc929`. The
[a3031-state.bin](a3031-state.bin) frame SHA-256 is
`64a58a0007a3a3f9fc9a8d860ded36cb3e1899adecddfaeb38bdc7f6b644fef7`.

The legacy equalizer setting is unavailable while the earbuds report TWS
disconnected; the virtual device exposes that variant for the session test. The
two-channel `02 81` write applies the same curve to both channels
[equalizer builder](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/common/packet/outbound/set_equalizer.rs).
The confirmation therefore keeps both channel blocks: an answer that changed only
the first channel is a typed mismatch. The independent session replay
[a3031_replay.rs](../../core/crates/session/tests/a3031_replay.rs) patches the
preset and channel offsets documented above to build the fixed states before and
after each write and asserts the outgoing `01 05`, `01 01`, `06 81`, `02 81`,
`01 83` and `01 86` frames.

The TWS status also reports the leading earbud at body offset 0 (`00` left, `01`
right). The session exposes it read-only as `DeviceState.host_device`; no
operation writes it. The touch tone at body offset 41 is written by the shared
legacy flag builder as `08 EE 00 00 00 01 83 0B 00 00 85` (off) and
`08 EE 00 00 00 01 83 0B 00 01 86` (on) without an acknowledgement and confirmed
by the next `01 01` response; an unrecognized byte is not a confirmed value and
the write is refused before the frame.

The six button statuses at body offsets 24–35 follow the shared legacy
`COMMON_SETTINGS` order (left and right double and long presses, then the two
single presses). Each entry is the enabled flag followed by the action byte; the
double and long action bytes pack the connected action in the low nibble and the
disconnected action in the high one. The block is read-only information in this
session. The legacy A3031 driver parses it but registers no button setting and no
reset module, and no `04 81` or `04 82` capture exists. The session therefore
refuses `SetButtonAction` and `ResetButtons` before a frame with typed
`InvalidButtonWrite` and `InvalidButtonReset` errors; the parity matrix records
both as `rejectedBeforeTransmission`, not `parityPending`
(`core/crates/session/tests/a3031.rs::rejects_the_unregistered_button_operations_before_a_frame`).

The side tone at body offset 40 stays read-only: the legacy A3031 driver parses
the byte but registers no side-tone setting and has no write body, so the parity
matrix records only its read as `confirmedState` instead of an invented write.

## A3949 reference state

[a3949-state.bin](a3949-state.bin) is a 98-byte `01 01` state response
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

## A3949 equalizer, buttons and touch tone

The measured A3949 body carries more than the gaming flag. The field positions
below come from the legacy state parser and match the 88-byte P20i capture; the
last 15 bytes of the capture are not described by that parser and stay
unassigned.

| Field            | Body offsets | Description                                                                                         |
| ---------------- | ------------ | --------------------------------------------------------------------------------------------------- |
| TWS status       | 0–1          | Host device (`00` left, `01` right) and both-earbuds-connected flag.                                |
| Batteries        | 2–5          | Left and right step, then left and right charging flags.                                            |
| Firmware         | 6–15         | Two five-byte version strings, left then right.                                                     |
| Serial number    | 16–31        | Masked to the synthetic `3949TEST00000000` value.                                                   |
| Equalizer preset | 32–33        | Preset identifier, little-endian.                                                                   |
| Equalizer bands  | 34–43        | Ten raw band values; a band value is the gain plus 120. A first byte of `FF` marks an absent block. |
| Button entries   | 55–66        | Six pairs: enabled flag and action byte.                                                            |
| Gaming mode      | 71           | `00` off, `01` on. The measured cycle is described above.                                           |
| Touch tone       | 72           | `00` off, `01` on.                                                                                  |

The equalizer block is read by the legacy shared parser: a two-byte preset id
followed by the ten band bytes, which go through
`VolumeAdjustments::take_optional`. A first band byte of `FF` means the block is
not present; such a state reports no equalizer curve in the modular core
(`equalizer: None`), and an equalizer write is refused before a frame.

A button entry packs two actions into one byte: the low nibble is used while
both earbuds are connected and the high nibble while they are not. The legacy
write body is the whole packed byte `(disconnected << 4) | connected`
(`lib/src/devices/soundcore/common/structures/button_configuration.rs::ActionStatus::byte`):
the partner transaction replaces the half selected by the TWS status in the
fresh state and keeps the neighbouring half unchanged. The read-back confirms
that same changed half, so a TWS status change between the write and the
response cannot make the other half stand in for it. The six entries are ordered
left and right single press, double press, then long press; the wire button ids
are `02`, `00` and `01` for those press kinds and the side byte is `00` for left
and `01` for right. Action `0F` disables a button.

Not every byte below `0F` is an assignable action. The legacy A3949
registration offers `00`, `01`, `02`, `03`, `05` and `06`
(`COMMON_ACTIONS_WITHOUT_SOUND_MODES`); the session rejects any other action id
before sending the write. Disabling is a separate request, not an action id.

The write formats come from the legacy driver. The A3949 does not use the
shared four-byte sound-mode command and does not support the set-all-buttons
packet.

| Operation       | Command | Body                                                              |
| --------------- | ------- | ----------------------------------------------------------------- |
| Equalizer (DRC) | `02 83` | Equalizer preset (two bytes), ten raw band bytes, ten DRC bytes.  |
| Button action   | `04 81` | Side, button id, packed action byte (both TWS halves, see above). |
| Touch tone      | `01 83` | One enable byte.                                                  |
| Reset buttons   | `04 82` | Empty.                                                            |
| Gaming mode     | `01 87` | One enable byte.                                                  |

The A3949 has no custom preset. Its legacy registration passes
`custom_preset_id: None` to `equalizer_with_drc_tws` ("device doesn't support
custom presets"), so the legacy `VolumeAdjustments` setting is read-only and
`has_no_custom_equalizer` asserts it. The only equalizer write the legacy
setting handler can produce is one of the 22 presets from
`common_settings_type_2()` with that preset's own curve. The modular core
mirrors that table in `core/crates/models/src/a3949.rs::PRESETS` and accepts a
write only when both the preset id and the ten-band curve match an entry. The
custom-profile marker `FEFE`, an unknown preset id or a preset id paired with
another preset's curve is rejected before the `02 83` frame, so a custom curve
never reaches the device. A custom equalizer write stays `parityPending`: the
legacy driver cannot produce one and no hardware capture exists.
[Model tests](../crates/models/tests/a3949_variants.rs) ·
[Session tests](../crates/session/tests/a3949_parity.rs)

The equalizer body is the legacy `set_equalizer_with_drc` layout. The ten DRC
bytes are the documented transform of the raw curve
(`lib/src/devices/soundcore/common/structures/volume_adjustments.rs`); only the
first eight bands are transformed and the last two stay at `00 00`. The legacy
R50i test's Piano request body is the reference for the whole body:

```text
0E 00 78 96 96 8C A0 AA 96 A0 78 00 77 7B 7A 78 7B 7C 78 7D 78 00
```

The session tests replay the measured `01 01` state with the documented field
patched for the read-back, and compare the outgoing frames with the legacy
formats. The button write carries the packed byte for both TWS halves and its
read-back comparison keeps the half chosen at write time, so a split or rejoined
pair cannot confirm the write through the other half. The equalizer write is
rejected without a frame while the earbuds are not connected, matching the
legacy TWS gate, and when the state reports no ten-band block (`FF` marker). The
reset action has no measured post-reset state, so its
result is confirmed by the device acknowledgement and a fresh snapshot instead
of a value comparison. A state read after the acknowledgement deadline does not
confirm the action: the command completes as `Unconfirmed` while the snapshot is
still refreshed. There is no hardware capture of the equalizer, touch-tone,
button or reset writes yet; their evidence is the legacy protocol format plus
the captured state layout.
[Equalizer and DRC transform](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/common/packet/outbound/set_equalizer_with_drc.rs) ·
[Button writes](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/common/packet/outbound/set_button_configuration.rs) ·
[Session tests](../crates/session/tests/a3949_parity.rs) ·
[Model variant tests](../crates/models/tests/a3949_variants.rs)

The legacy driver keeps example states for the public variants. P20i firmware
14.43 reports one earbud (right host, not connected) with no left firmware and
touch tone on. P25i 08.30 reports both earbuds, the Piano curve and touch tone
on. R50i 19.43 reports both earbuds and touch tone off. Gaming mode is off in
all four examples, and P20i/R50i/P25i share the same 88-byte layout.

## A3936, A3952 and A3968 state references

[a3936-state.bin](a3936-state.bin), [a3952-state.bin](a3952-state.bin)
and [a3968-state.bin](a3968-state.bin) are 153-, 163- and 153-byte inbound `01 01`
frames rebuilt from the legacy test vectors at revision
`7e90bb787a6f7a4f925f1c10a98f48f4b5006413`. No physical capture of the new session exists for
these models: the bodies are the reference inputs for the legacy parsers.

| Fixture                            | Legacy source                                                                                                                                                                 | State body | Unread tail                       | SHA-256                                                            |
| ---------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------- | --------------------------------- | ------------------------------------------------------------------ |
| [a3936-state.bin](a3936-state.bin) | [`a3936.rs`](https://github.com/SckraT/OpenSCL4/blob/7e90bb787a6f7a4f925f1c10a98f48f4b5006413/lib/src/devices/soundcore/a3936.rs) `it_parses_settings_correctly`              | 143 bytes  | 12 reserved zero bytes            | `77c56dbf998c1c770273eb0514cadace4ba21fb7282904cea463308537f3a162` |
| [a3952-state.bin](a3952-state.bin) | [`a3952.rs`](https://github.com/SckraT/OpenSCL4/blob/7e90bb787a6f7a4f925f1c10a98f48f4b5006413/lib/src/devices/soundcore/a3952.rs) `with_packet_from_github_issue_134`         | 153 bytes  | 13 bytes the parser does not read | `733df93735def45c77e9260322cb7349bbe3b049cf9ccc92b13b01a900c3903f` |
| [a3968-state.bin](a3968-state.bin) | [`a3968.rs`](https://github.com/SckraT/OpenSCL4/blob/7e90bb787a6f7a4f925f1c10a98f48f4b5006413/lib/src/devices/soundcore/a3968.rs) `parses_state_update_packet_from_issue_170` | 143 bytes  | 13 reserved bytes                 | `a4eeb3043f7ffe523b3fbacb6626ecc597918a294b4d892903060bd0fb9449fb` |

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
The session builds it from the fresh state and writes both channels with the requested curve. The
recorded A3936 pre-write state reports both channel blocks separately, while the recorded A3952 and
A3968 states leave the second block absent (`FF`). All three models use the optional second-channel
contract: the write is admitted and confirmed from the measured first channel; an absent second
block (`FF`) does not block confirmation, and a second block that is present must carry the
requested curve (a present contradictory channel is a typed mismatch, never `Applied`). A3936's
channel independence was not measured and no post-write capture exists. The legacy builder selects
the 90-byte `03 86` variant instead when the state's age-range byte (body 54) is the absent marker
`FF` and the registration does not force hear-id support: A3952 uses that non-force registration,
so a fresh `FF` at body 54 selects the `03 86` body and confirms it from a fresh `01 01`
(`core/crates/models/tests/dual_battery_family.rs::selects_the_a3952_equalizer_command_from_the_state_age_range`,
`core/crates/session/tests/a3936_a3952_a3968.rs::confirms_the_a3952_no_hear_id_equalizer_write`).
A3936 forces hear-id support and A3968 does not parse an age range, so both always send `03 87`.
The `03 86` replay derives its pre-read by setting byte 54 to `FF` and its read-back by replacing
the preset id and both channel blocks with the requested values.

The `03 87` golden bodies are the legacy `SetEqualizerAndCustomHearId` encoder's output for the
recorded states and a fixed curve. They are pinned as literals in
`core/crates/models/tests/dual_battery_family.rs` and
`core/crates/session/tests/dual_battery_family.rs`.

No hardware `01 01` reply after `03 87` was captured for these models. The confirmation test's
after-state is the recorded state with both channel blocks replaced by the requested curve and
hear-id disabled, so it exercises the codec and the confirmation rule rather than the device. The
second equalizer channel and the curve the device actually applies after the write are therefore
not measured. Confirmation uses the channel contract above: A3936 is optional like A3952 and
A3968 — the write confirms from the measured first channel, an absent second block (`FF`) does not
block it, and a present contradictory second block is a typed `EqualizerMismatch` (never `Applied`).
The body also carries the DRC-adjusted curve, so a device that reports that curve in `01 01` would
leave the write unconfirmed. A hardware `01 01` capture after `03 87`, covering both channel
blocks, is needed. **No physical capture of this read-back exists.**

An unrecognized TWS status byte is reported as no TWS status: the state stays readable, while the
TWS-dependent button, cycle and equalizer writes are refused instead of choosing a half by
guesswork. The equalizer write is also refused while the earbuds report a disconnected pair,
matching the legacy setting handler. The bypass acknowledgement shape for `04 81`, `04 83`,
`06 82`, `03 86` and `03 87` is the same borrowed empty reply; the outcome is always confirmed by
the fresh `01 01` read-back.

## A3953 reference state

[a3953-state.bin](a3953-state.bin) is the 158-byte `01 01` body from
the legacy A3953 driver's `parses_known_packet` capture
([driver](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/a3953.rs), capture of firmware 03.23).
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
([parser](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/a3953/packets/state_update.rs)).
The identity response reuses the shared dual-firmware layout: 03.23 for both
earbuds and the masked serial. Its 36-byte frame SHA-256 is
`54f4ed24705136024737692a894ddc5d3e07747822ff885bcba24441f3b03c65`.

## A3953 spatial audio, press sensitivity and equalizer writes

The write formats are the legacy driver's own builders
([spatial and press modifiers](https://github.com/SckraT/OpenSCL4/tree/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/a3953/modules), [equalizer builder](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/a3953/packets/set_equalizer_configuration.rs)).
The session reference test sends these frames and compares them byte for byte
([test](../crates/session/tests/a3953_a3957.rs)).

| Operation        | Outbound body                                   | Frame SHA-256                                                      |
| ---------------- | ----------------------------------------------- | ------------------------------------------------------------------ |
| Ambient normal   | `02 30 00 00 01 01` on `06 81`                  | `9d00bfe83541450e4679f680ced1d770355b2d48de66cfd741f2b0412d475dc0` |
| Ambient ANC      | `00 30 00 00 01 01` on `06 81`                  | `dd8dd1f47843e2a4ed2b9977c0d0f73217bb88b2ec9e2806223840b635b17f33` |
| Wind noise off   | `02 30 00 00 00 01` on `06 81`                  | `ad77e6c541d4359079a1b1d3feec49754b6aed9bdaea6707806a636a5c97c5d3` |
| Wind noise on    | `02 30 00 00 01 01` on `06 81`                  | `9d00bfe83541450e4679f680ced1d770355b2d48de66cfd741f2b0412d475dc0` |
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
state and selects the `10 81` command; the disabled-state capture answers an
enable with the fixed/music controls it reports. Both directions are confirmed
by a fresh state reply: a reply that still reports the previous enabled flag is a
typed mismatch, not `Applied`.

The content profile is a separate model setting
([legacy handler](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/a3953/modules/spatial_audio/setting_handler.rs))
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
second absent (`FF`). The `03 87` body repeats the requested curve for both
channels; a fresh reply confirms the write from the measured first channel, while
a second channel that is present must carry the requested curve (a contradictory
one is a typed mismatch). No hardware post-write capture exists for A3953, so the
second channel's post-write value is unmeasured. Equalizer writes are also
unavailable while the earbuds are not paired
(`tws_connected == Some(false)`, state body offset 1, legacy `*_tws`
registration). The check runs when the command is accepted and again on the
fresh state before the write; an unavailable state sends no `03 87` frame.

The shared Liberty settings now use the same masked state as their read-back
base: cycle `06 82` at offset 120, auto power off `01 86` at 140–141, wearing
detection `01 81` at 133, wearing tone `01 8C` at 143, low-battery prompt `10 82`
at 144, ambient sound prompt `10 83` at 145, LDAC `01 FF`/targeted `01 7F` at 138,
and multipoint `0B 84` at 139. Disabling auto power off preserves its duration
index. Six configurable gestures use `04 81` and `TwsLowBits`; the long-press
bytes are not configurable, and reset `04 82` is `Accepted` only after an actual
ACK rather than being promoted to `Applied` by a state read.

The multipoint transfer also covers paged `0B 01`, forget `0B 83` and addressed
connect/disconnect `0B 82`/`0B 81`. Both decisions and confirmation use fresh
complete lists and the same `PeerId`, including the two-active-source limit. The
published peer identifiers are synthetic pages shared with the A3954 scenario,
not an A3953 hardware capture. Every new outbound frame is pinned independently
in `core/crates/session/tests/a3953_a3957.rs`; after-states patch only the
documented fields of the masked capture. No new binary fixture was created and
**no physical A3953 write or peer-list acceptance has been performed**. The
separate wind-noise write is the same six-byte `06 81` body: the legacy module
changes only the suppression bit of the measured block, the read-only detection
bit is not transmitted, and a control byte the legacy serializer would re-clamp
is refused before the frame. Its outbound frames are pinned independently and
the after-state patches only offset 125; no physical write acceptance exists.

## A3957 reference state

[a3957-state.bin](a3957-state.bin) is the 154-byte `01 01` body from
the legacy A3957 driver's `with_liberty5_packet_from_issue_226` capture
([driver](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/a3957.rs), Liberty 5 firmware 03.90
from issue #226).

The capture carried the device serial at body offsets 16–31. This fixture
substitutes the synthetic `3957TEST00000000` serial and recalculates the
checksum. The resulting 164-byte frame SHA-256 is
`fe4d3bfe31b9189f4341fbd6adf654201ec099a36cb22d33e30b39aba3386230`.

The state exercises the model's charging formats: both earbuds and the case use
the ten-level scale with a one-level offset, so raw 8 displays as 9/10 and raw 2
as 3/10 ([battery configuration](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/a3957.rs)).
It also carries firmware 03.90 at offsets 6–15, the noise-canceling sound modes
at offsets 119–125 (manual strength 5, transportation plane), gaming mode off at
offset 146, the equalizer preset at offsets 38–39 and its channels at 40–59, and
the spatial-audio-like immersive byte at 136
([parser](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/a3957/packets/inbound/state_update.rs)).
The identity response follows the shared dual-firmware layout; its 36-byte frame
SHA-256 is
`64c88a0e230256973f12a348e4061a798af3807bdb4cb8706f653faf3766d19e`.

## A3957 gaming mode, ambient mode and equalizer writes

The gaming flag is the shared one-byte flag on `10 85`
([module](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/a3957/modules/flag.rs)), the sound
mode step is the legacy seven-byte `06 81` body
([structures](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/a3957/structures/sound_modes.rs)),
and the equalizer builder is the A3957-specific `03 87` body
([outbound](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/a3957/packets/outbound.rs)).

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
([planner](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/common/modules/sound_modes_v2/migration_planner.rs)).
The session confirms the step by a fresh state reply that reports the requested
ambient mode.

The session now carries the legacy ordered migration planner
([module](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/a3957/modules/sound_modes.rs)). Each
step is one full seven-byte `06 81` body sent only after the previous step's
acknowledgement. `Applied` requires the final writable controls in a fresh
`01 01` read-back. The read-only wind detector bit can change independently.
An unacknowledged intermediate step stops the sequence. From the
measured state (noise canceling, manual mode, strength 5), the derived plans are
(body bytes are offsets 119–125):

| Sub-setting            | Required plan                                                                                                                                                                                                        |
| ---------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Noise-canceling mode   | One step changing byte 3 while ambient is noise canceling; from transparency or normal, first switch ambient (byte 0), then the NC-mode byte.                                                                        |
| Manual strength (1–5)  | One step changing byte 1's high nibble while ambient is noise canceling and the NC mode is manual (the measured state); two steps when the NC mode is adaptive or transportation; three from transparency or normal. |
| Adaptive sensitivity   | Two steps from the measured state (byte 3 to adaptive, then byte 5); three from transparency or normal (byte 0, byte 3, byte 5).                                                                                     |
| Transparency mode      | One step changing byte 2 while ambient is transparency; two steps from the measured state or from normal (ambient byte 0 first, then byte 2).                                                                        |
| Transportation mode    | Two steps from the measured state (byte 3 to transportation, then byte 6); three from transparency or normal (byte 0, byte 3, byte 6).                                                                               |
| Wind-noise suppression | One step changing byte 4's low bit while ambient is noise canceling or transparency (the measured state); two steps from normal (ambient to noise canceling first).                                                  |

Independent replay pins the ordered bodies for manual strength,
Manual/Transportation NC modes, transparency, transportation and wind
suppression, plus root restoration and an interrupted migration. The shared
`06 81` acknowledgement (`09 FF 00 00 01 06 81 0A 00 9A`) remains a
controller-test fixture, not a measured per-step reply. Adaptive, Train/Bus,
MultiScene, EnvironmentDetection and manual values outside `1..=5` are refused
before a frame: the legacy A3957 registration selects only Manual and
Transportation noise-canceling modes, its transportation enum has only Plane/Car,
it has no MultiScene or EnvironmentDetection fields and its manual strength range
is `1..=5`; Adaptive is encodable in the structure but is not registered as a
selectable setting. These refusals are parity with the legacy registration, not
an evidence gap; porting them would need a legacy or application registration
contract for the model. **No physical A3957 migration has been run.**

The same masked capture backs the common flags and read-backs: cycle `06 82` at
118, auto power off `01 86` at 131–132, wearing detection `01 81` at 144, wearing
tone `01 8C` at 127, low-battery prompt `10 82` at 128, LDAC `01 FF`/`01 7F` at
129, multipoint `0B 84` at 130, touch tone `01 83` at 145, sound-leak compensation
`10 86` at 143, and volume limit `20 82`/`20 81` at 133–135. Eight gestures use
`04 81`; reset `04 82` returns `Accepted` only after its ACK. Multipoint forget
and connect/disconnect use fresh complete lists and the same `PeerId`, but their
identifiers are synthetic rather than an A3957 capture. All new frames and
after-states are independent legacy-derived protocol fixtures in
`core/crates/session/tests/a3953_a3957.rs`; no new binary fixture was created and
no physical A3957 acceptance has been performed.

The equalizer state also carries two channels, at body offsets 40–59, and the
capture reports only the first one while the second block starts with the `FF`
absent marker. As for A3953, a confirmed `03 87` write is confirmed from the
measured first channel; a present second channel must carry the requested curve,
and no hardware post-write capture exists. Equalizer writes are unavailable
while the earbuds are not paired (state body offset 1); the check runs at
command acceptance and again on the fresh state before the write, and no
`03 87` frame is sent in that case.

## A3947 and A3955 state reference

[a3947-state.bin](a3947-state.bin) and
[a3955-state.bin](a3955-state.bin) are `01 01` state frames derived
from the legacy driver tests at base `1791f151`, not new hardware captures. The
A3947 body comes from
[the Liberty 4 NC test](https://github.com/SckraT/OpenSCL4/blob/1791f1518581271f95247272c05903b50df616b0/lib/src/devices/soundcore/a3947.rs)
(`with_known_good_packet`) and reports firmware `05.88` on both earbuds. The A3955
body comes from
[the P40i test](https://github.com/SckraT/OpenSCL4/blob/1791f1518581271f95247272c05903b50df616b0/lib/src/devices/soundcore/a3955.rs)
(`with_packet_from_firmware_1_6_1`, the packet from upstream issue 159) and
reports firmware `01.61` on both earbuds.

The two committed files are complete `01 01` frames: a 169-byte frame carrying
a 159-byte A3947 state body, and a 165-byte frame carrying a 155-byte A3955
state body. The two-byte little-endian frame-length field at bytes 7–8 stores
the **full frame length** (`169` / `165`), including the 5-byte inbound header,
2-byte command, 2-byte length field and 1-byte checksum; the decoded state
body is ten bytes smaller (`159` / `155`). The legacy parser maps fields through
body offsets 157 for A3947 and 142 for A3955 and tolerates the retained trailing
bytes (one for A3947 and twelve for A3955), which are part of the committed
bodies. A response that only carries the parsed prefix is therefore rejected,
and an unverified extra tail stays read-only instead of being admitted as the
committed layout.

The unmodified legacy test vectors in the legacy source keep a real device
serial at body offsets 16–31. Both committed fixtures replace that entire
16-byte field with the synthetic model-prefixed `3947TEST00000000` or
`3955TEST00000000` value and recalculate the trailing checksum. They are masked
legacy-derived references, not new hardware captures, and publish no real
serial, MAC or peer identifier.

| Fixture                            | SHA-256                                                            |
| ---------------------------------- | ------------------------------------------------------------------ |
| [a3947-state.bin](a3947-state.bin) | `78ac405cbc82c3a29e8771a4543631db6d0a446480fe1fc7658f8ea178c0258f` |
| [a3955-state.bin](a3955-state.bin) | `0d56b7d575cf9c9e8b3ec9af02fdddd7554aea828b2477ff1f438876a5cbc44e` |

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
auto power off at 139–140 and the remaining flags through 142. The P40i ambient
sound mode cycle byte is at 118: the measured `0x35` keeps the three legacy mode
flags in bits 0–2, and its reserved upper bits are outside the transferred
setting. Neither device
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
The full outbound `12 81` frame is 11 bytes: the 5-byte outbound header
`08 EE 00 00 00`, the 2-byte command, the 2-byte frame-length field `0B 00`, the
one-byte body and a 1-byte additive checksum. The one-byte body contains no
identifiers; the state serial masking is described above. The state does not
report the current immersive experience, so no read-back fixture exists for it.

The `12 81` operation is acknowledgement-only. An empty acknowledgement carries
no request ID, so a timeout leaves the command ambiguous on the current
connection: the next `12 81` action (same or different value) is refused after
its fresh pre-read and before its write frame with
`CommandError::AcknowledgementAmbiguous`; a late ACK never confirms it, and no
automatic replay occurs. A new session or an internal reconnect clears the
ambiguity. If the sent frame is interrupted by EOF/Closed/transport failure
before the acknowledgement, the session result is `CommandError::Unconfirmed`
with the exact stage and cause, while an EOF before the frame is sent stays
`Disconnected`; an already acknowledged action stays `Accepted` and only the
connection fails. Android maps `Unconfirmed` to
`ModularCommandFailure::ConfirmationInterrupted` with the exact cause and
`AcknowledgementAmbiguous` to its own typed refusal whose message says the write
was not sent and directs reconnect, not retry. The committed state and outbound
literals are replayed through the generated UniFFI bindings in
`A3955ImmersiveExperienceEndToEndTest.kt`; this is a scripted virtual RFCOMM
test, not a hardware run. The same late-ACK and interruption cases are pinned by
`core/crates/session/tests/ack_ambiguity.rs` and
`core/crates/session/tests/a3955_interruption.rs`.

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
than a separate capture. The connection-scoped ambiguity refusal above is scoped
to the acknowledgement-only A3955 and A3909 writes; analogous `04 82` reset and
`01 85` power-off ambiguity is not changed here.

Both measured states report only the first equalizer channel: the second channel
block at body offsets 49–58 (A3947) and 50–59 (A3955) begins with the absent
marker (`FF`). The `03 87` write still carries the requested curve twice, and
the session confirms the write from the measured first channel; a second channel
that is present must carry the requested curve, so a contradictory one leaves
the write unconfirmed. The both-channel reply in
[the session tests](../../core/crates/session/tests/a3947_a3955.rs) is assembled
by applying the documented write effect to the captured state, not a separate
capture. No hardware post-write capture exists for these models.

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

| Fixture                                  | SHA-256                                                            |
| ---------------------------------------- | ------------------------------------------------------------------ |
| [a3947-eq-write.bin](a3947-eq-write.bin) | `a3acf3adca336dd7b3c5d3e09085183043d870732f94d74637980f89ed87538b` |
| [a3955-eq-write.bin](a3955-eq-write.bin) | `163abaa26844958eb299d980f4eb87ba95ef44fb5a00cde216b7ac9c8a16823f` |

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

## D1301 sleep states

[d1301-post-sleep-keep.bin](d1301-post-sleep-keep.bin),
[d1301-post-sleep-pause.bin](d1301-post-sleep-pause.bin) and
[d1301-post-sleep-play-local.bin](d1301-post-sleep-play-local.bin) are 150-byte
`01 01` state bodies captured from a Sleep A30 on firmware `01.91`. They are the
three values the official app offers for switching audio after the device detects
sleep: keep audio (switch disabled), pause audio and play local audio. The source
is the legacy driver test
[`state_update.rs`](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/d1301/packets/inbound/state_update.rs)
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
`a61932d8fbf9463f3892c576291aaeb79db4844a181833836550ee7d996dfa8d`.
It documents the body offsets, the decoded examples and the captured outbound
alarm frames. The `timerExample` is the `15 03` reply from the legacy
`settings_match_soundcore_app` test: disabled, 30 minutes, unidentified byte `01`
and 60 seconds left. The alarm examples are the two records of the same test and
a changed list that applies the captured `14 81` update of slot 0 to the filled
list; the changed list is derived, while both `14 81` record writes and the
`14 82` delete are captured frames.

| Fixture                                                                | Command | SHA-256                                                            |
| ---------------------------------------------------------------------- | ------- | ------------------------------------------------------------------ |
| [d1301-auto-stop-timer.bin](d1301-auto-stop-timer.bin)                 | `15 03` | `514c602360d79debaac860ebb0705169af01a123a21610746f0be59d1f4c759c` |
| [d1301-alarms-empty.bin](d1301-alarms-empty.bin)                       | `14 01` | `907e793686160bdc6b132905a88d8faf6c7575c62dd3b6a34cb7ba322f7014a7` |
| [d1301-alarms-filled.bin](d1301-alarms-filled.bin)                     | `14 01` | `37b4ec25b5858658c7b507cb490be22d60c823d1077c1a273e8a331f5c751b79` |
| [d1301-alarms-changed.bin](d1301-alarms-changed.bin)                   | `14 01` | `d23b25590742cac658b4417a5035dc6cb1bf031ae8f26520cb6b0436906a666e` |
| [d1301-auto-stop-timer-enabled.bin](d1301-auto-stop-timer-enabled.bin) | `15 03` | `bf437d7cec80ce2416ac7dfa50b93b15179cf1a12364f0ce71a5769db8bd9317` |
| [d1301-alarms-after-delete.bin](d1301-alarms-after-delete.bin)         | `14 01` | `0b226732f22a439cb7adc8cdd9e226c1a2561613092e9f8bdbd3dcc85c9b318a` |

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

## D1202 and D1202C reference states

[d1202-state.bin](d1202-state.bin) is a 152-byte inbound `01 01`
frame built from the P31i state capture reported in upstream OpenSCQ30
[issue #237](https://github.com/Oppzippy/OpenSCQ30/issues/237). The source
body SHA-256 is
`305f6b6a4b927e1397013422ec6c838056310b21c346d7fa48eb7118a5a104b5`.
The capture carried a real 16-byte device serial at body offsets 16–31. The
fixture replaces the full serial with the synthetic `1202TEST00000000` value and
recalculates the frame checksum; the masked body SHA-256 is
`d26352f448a6a0d769c7fb977cbc779520386bb861c38d2e0fe278e08643ddea` and the
resulting frame SHA-256 is
`8fb597056759f1f5a4ff3485f2067a86d3d87e82c7fe39bc7748802347004cbc`.

[d1202c-state.bin](d1202c-state.bin) is a 152-byte inbound `01 01`
frame built from the R60i NC state capture reported in upstream OpenSCQ30
[issue #311](https://github.com/Oppzippy/OpenSCQ30/issues/311). The source
body SHA-256 is
`e4c48b275f980c5705b5ad022bb1cbc9d8bf7f6100cd6d09d06aaac3a1b6119d`.
It masks the same serial offset with the same synthetic value and recalculates
the checksum; the masked body SHA-256 is
`18cc8d949704226527849494a0fd1875aeb977c87bb352e1e17a410223822396` and the
resulting frame SHA-256 is
`6e8a44b07276c14edcb91d3eee92adabd68829f59f4796c132b0d39c079241b6`.

The measured body parses with the legacy D1202 parser as 139 bytes of fields and
thirteen trailing bytes. Both public codes report the four-digit model number
`1202` in the state serial, so the state response names the family but not the
code. The public code is selected from connection metadata: the inherited device
faker research configurations record the Soundcore RFCOMM service UUID
`0cf12d31-fac3-4553-bd80-d6832e7d1202` for P31i and
`0cf12d31-fac3-4553-bd80-d6832e71202c` for R60i NC. The R60i NC value is
confirmed by the Windows discovery log of a physical device in upstream
OpenSCQ30 [issue #350](https://github.com/Oppzippy/OpenSCQ30/issues/350)
(`found uuids: [... 0cf12d31-fac3-4553-bd80-d6832e71202c ...]`). The fixtures
therefore share the synthetic serial and differ only in the
recorded service metadata. The synthetic serial deliberately keeps the family
prefix so tests cover the overlapping identification strings. No real serial,
MAC address or pairing data is committed.

The measured bodies report only the first equalizer channel (the second 10-byte
block starts with the `FF` absent marker) and report `0xFF` for the absent
hear-id fields. The session write tests compare their outgoing `03 87` body
against a 114-byte golden body taken from the legacy `set_preset_eq` and
`disable_spatial_audio` unit tests in
[`lib/src/devices/soundcore/d1202.rs`](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src/devices/soundcore/d1202.rs).
Those legacy state vectors are checked in with a fabricated serial and are
masked again with `1202TEST00000000` for the new tests; no device identifier is
added by this change. The model tests also compare the body built from each
measured capture against a literal produced by the legacy
`set_equalizer_configuration` builder on the same body. The legacy builder
re-encodes the parsed hear-id fields instead of copying the state bytes, so the
absent channel with the zero tail re-encodes as a ten-byte `FF` block and the
capture's unknown `FF` type re-encodes as `Initial`; a body that echoes the
measured bytes differs at exactly those positions. The "after" states for
read-back are assembled by editing the documented offsets of the same fixed
bodies, never by the codec under test.

The legacy disable path keeps the reported hear-id state, so the replay for
spatial-audio disabling enables the hear-id flag at body offset 61 (the byte
before the reported hear-id curve) and edits the curve at offsets 62–81. The
expected `03 87` body then keeps the enabled flag, the reported hear-id fields
and the hear-id curve as the active curve, which distinguishes it from the
ordinary curve write that disables hear-id. The kept hear-id fields are
re-encoded the same way as the ordinary curve write.

## D1202 and D1202C dual-connections peers

[d1202-peers-page-1.bin](d1202-peers-page-1.bin),
[d1202-peers-page-2.bin](d1202-peers-page-2.bin) and
[d1202-peers-after-forget.bin](d1202-peers-after-forget.bin) are inbound `0B 01`
frames in the common legacy `DualConnectionsDevicePacket` container: the total
page count, the one-based page index and peer records of a length byte, the
connection flag, six address bytes and a zero-padded 32-byte name. No physical
D1202 peer-list capture exists, so the pages are built from the legacy container
with synthetic identifiers: `02:11:22:33:44:55` / "Synthetic Peer One"
(connected) and `02:11:22:33:44:66` / "Synthetic Peer Two" (disconnected). Page
one carries the connected peer and page two the disconnected one; the
after-forget frame is the single remaining page after forgetting position one.
The frame SHA-256 values are
`cf6d6453bf41afa28a1795c501571f9ee8dcbafb75e2f66e131554cf8b9c22e7`,
`d3753bab3dca42b5763f4f4a730fe0fefdb42dfb29be1e2a6bb7f8fe2e3e2014` and
`cf8fdff699e4c6c0ee8747f072cc85a658a5b2f8f311390bacb80bea20d684aa`.
The session tests use the fixed frames to prove the conditional read, page
reassembly in any order, the shared deadline, the masking and the forget
re-read; they are not a captured P31i or R60i NC response. Each entry publishes
the connection flag, an opaque `PeerId` and an optional sanitized display label;
the address stays inside the session for the `0B 83` body and is never
formatted. The label is bounded to 32 UTF-8 bytes and rejects malformed,
control-filled or empty names; `Debug` and diagnostics still redact it, and it
never identifies the addressed peer.

## D1202 and D1202C flag writes

LDAC is written with the common `01 FF` flag command and confirmed with the
dedicated `01 7F` read from the common flag module. The dedicated reply is the
documented one-byte flag: only `0` and `1` decode, and an unrecognized byte
reports no flag. No captured `01 7F` reply exists for the family, so the tests
use the documented format and a fixed `FE` reply that must not confirm either
direction. The `01 01` snapshot is the source of truth for the published state:
a snapshot that contradicts the confirmed flag is re-read until the legacy
fifteen-second window and then reported as `Unconfirmed` instead of `Applied`
with an opposite snapshot.

Touch tone (`01 83`), the low battery prompt (`10 82`) and the high-volume
limiter (`20 82` for the enable flag and decibel limit, `20 81` for the reading
refresh rate) are legacy fire-and-forget writes with no captured
acknowledgement. The session sends them and confirms the result from a fresh
`01 01` read; the limiter's two frames are separate session commands. The state
bytes of
these settings decode only from their documented values (`0`/`1`, and the
refresh rate from `0`/`1`/`2`), so an unknown byte leaves the setting unknown
and a write from it is rejected before any frame is built.
