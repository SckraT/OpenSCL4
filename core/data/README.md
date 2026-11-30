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

## A3035 and A3040 state reference

[a3035-state-reference.bin](a3035-state-reference.bin) and
[a3040-state-reference.bin](a3040-state-reference.bin) are the complete inbound
`01 01` frames built from the single state example in the legacy driver unit
tests `with_known_good_packet` at revision `7e90bb78`
([A3035 driver](../../lib/src/devices/soundcore/a3035.rs),
[A3040 driver](../../lib/src/devices/soundcore/a3040.rs)). The state bodies are
95 bytes and 142 bytes; the legacy parser reads a known prefix and tolerates the
trailing unknown bytes, which the published frames keep (3 for A3035, 7 for
A3040). The fixtures are derived from those legacy examples, not from a new
physical capture.

The source example carries a device serial at body offsets 7–23. The A3040
serial includes the reversed Bluetooth address, so both serials are replaced
with the synthetic model-prefixed values `3035TEST00000000` and
`3040TEST00000000` at the same offsets and each checksum is recalculated. No
real serial number or MAC address is committed. The frame SHA-256 values are
A3035 `8b363db428a9fc91e1847c13ae360b1ff416eadd1795f21ad4582fd40e3d73ae`
and A3040 `e51f12a778001a8c3b20b2ee73976e010fbe70585c478bed635bdea67115a55f`.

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

No identity response is recorded for either model, so the pilots discover them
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

- [request_dual_connections_devices](../../lib/src/devices/soundcore/common/packet/outbound/dual_connections.rs)
  sends `0B 01` with an empty body.
- [take_dual_connection_devices](../../lib/src/devices/soundcore/common/modules/dual_connections.rs)
  reads the pages right after a state whose dual-connections flag is enabled and
  stops at the page numbered by the total.
- [A3035 driver](../../lib/src/devices/soundcore/a3035.rs) and
  [A3040 driver](../../lib/src/devices/soundcore/a3040.rs) gate the read on the
  state's dual-connections flag.
- [DualConnectionsDevicePacket](../../lib/src/devices/soundcore/common/packet/inbound/dual_connections_device.rs)
  defines the page container: the total page count, the one-based page index and
  then the device records.
- [DualConnectionsDevice](../../lib/src/devices/soundcore/common/structures/dual_connections.rs)
  defines a 40-byte record: a one-byte length (`0x28`), the connection flag, a
  six-byte Bluetooth address and a zero-padded 32-byte name.

The two peers and both connection flags are the ones in the A3035 legacy driver
test `realistic_dual_connections_devices`. The measured two-page container is
the one in
[a3953.rs::parses_real_dual_connections_device_list_capture](../../lib/src/devices/soundcore/a3953.rs).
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

The model parser publishes only each peer's connection flag; its position in the
list is the opaque identifier used by a peer command. Names are dropped while
parsing. The six address bytes stay inside the opaque page and list values
because the `0B 83` forget command needs them. They are returned only by the
`DualConnectionsPeers::peer_command_body` accessor, which exists so the session
can build that outbound frame body. The accessor is `#[doc(hidden)]` and is
compiled only with the `peer-frame-internals` Cargo feature; `openscl4-session`
is the only crate that enables it, so a default consumer of `openscl4-models`
cannot obtain a peer address at all. The address is never published as a peer
entry, formatted by a `Debug` form or included in the diagnostic export. The
diagnostic export keeps inbound pages as metadata only and masks the address of
an outbound `0B 81`/`0B 82`/`0B 83` body. The outbound forget frame for the
second position is the fixed `08 ee 00 00 00 0b 83 10 00 02 11 22 33 44 66 a6`
from `dual_connections_forget`. No captured `0B 83` response body exists; the
fixture reply is the same command with an empty body, and the session does not
treat it as confirmation. It re-reads `0B 01` and confirms the expected removal
from the after-forget page. The legacy driver sends `0B 81` and `0B 82` without
a response and no measured acknowledgement contract exists for this family, so
the session rejects those two actions instead of reporting an unconfirmed
result.

The models tests
`core/crates/models/tests/a3035_a3040.rs::reads_the_dual_connections_peer_pages_without_publishing_identifiers`
and `...::releases_a_peer_address_only_as_the_peer_command_body` parse both pages
and check that no address or name survives the published peers. The second test
is compiled only with the `peer-frame-internals` feature, because the
feature-gated accessor is the only release path it exercises; without the
feature the crate has no way to obtain an address. The session tests
`core/crates/session/tests/a3035_a3040.rs::reads_the_a3040_peer_list_and_publishes_only_connection_flags`,
`forgets_a_peer_and_confirms_it_from_a_fresh_list` and
`exports_peer_pages_as_metadata_and_masks_the_peer_address` cover the conditional
read, page reassembly, the forget confirmation and the diagnostic masking.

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
