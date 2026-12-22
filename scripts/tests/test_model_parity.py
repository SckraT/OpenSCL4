import hashlib
import importlib.util
import json
import re
import sys
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
MATRIX_PATH = ROOT / "docs/model-parity-1.2.json"
CONTRACT_PATH = ROOT / "scripts/model_parity_android_contract.py"

_PROVENANCE_SPEC = importlib.util.spec_from_file_location(
    "model_parity_android_contract_provenance_sources", CONTRACT_PATH
)
provenance = importlib.util.module_from_spec(_PROVENANCE_SPEC)
sys.modules[_PROVENANCE_SPEC.name] = provenance
_PROVENANCE_SPEC.loader.exec_module(provenance)
REFERENCE_PATH = ROOT / "core/data/a3028-a3029-mode-reference.json"
A3931_REFERENCE_PATH = ROOT / "core/data/a3931-a3935-state-reference.json"
A3933_REFERENCE_PATH = ROOT / "core/data/a3933-a3939-state-reference.json"
PEERS_REFERENCE_PATH = ROOT / "core/data/a3035-a3040-peers-reference.json"
A3954_PEERS_REFERENCE_PATH = ROOT / "core/data/a3954-peers-reference.json"
Q20I_Q11I_LIFE2NEO_PATH = ROOT / "core/data/a3004-a3005-a3033-reference.json"
D1301_REFERENCE_PATH = ROOT / "core/data/d1301-sleep-reference.json"


class ModelParityTest(unittest.TestCase):
    def assert_source_exists(self, reference, revision=None):
        path, _, symbol = reference.partition("::")
        source = ROOT / path
        if source.is_file():
            if symbol:
                self.assertIn(symbol, source.read_text(encoding="utf-8"), reference)
            return
        if path.startswith("lib/src/devices/"):
            error = provenance.resolve_historical_source(
                ROOT, path, symbol or None, revision
            )
            self.assertIsNone(error, reference)
            return
        self.fail(f"{reference}: source does not exist")

    def test_every_public_model_resolves_its_operations(self):
        matrix = json.loads(MATRIX_PATH.read_text(encoding="utf-8"))
        legacy_revision = matrix.get("legacyRevision")
        source_path = ROOT / matrix["source"]
        if source_path.is_file():
            source = source_path.read_text(encoding="utf-8")
            enum = source.split("pub enum DeviceModel {", 1)[1].split("\n}", 1)[0]
            codes = set(re.findall(r"\bSoundcore([AD]\d+\w*),", enum))
        else:
            entry = provenance.lookup_historical_source(
                ROOT, matrix["source"], revision=legacy_revision
            )
            self.assertIsNotNone(
                entry, f"historical source {matrix['source']} has no provenance"
            )
            codes = {
                code
                for symbol in entry["symbols"]
                for code in re.findall(r"\bSoundcore([AD]\d+\w*)\b", symbol)
            }
        models = {entry["code"]: entry for entry in matrix["models"]}
        self.assertEqual(len(models), len(matrix["models"]), "Duplicate model code")
        self.assertEqual(set(models), codes)

        startup = matrix["startupOperations"]
        modules = matrix["moduleOperations"]
        for name, operation in startup.items():
            with self.subTest(startup=name):
                self.assert_source_exists(operation["outbound"], legacy_revision)
                if operation["inbound"] != "model.stateParserSource":
                    self.assert_source_exists(operation["inbound"], legacy_revision)
        self.assertEqual(
            set(modules), {name for model in models.values() for name in model["modules"]}
        )
        for code, model in models.items():
            with self.subTest(model=code):
                self.assert_source_exists(model["legacyDriver"], legacy_revision)
                self.assert_source_exists(model["stateParserSource"], legacy_revision)
                reads = set(model["startup"]) | set(model.get("conditionalStartup", {}))
                self.assertLessEqual(reads, set(startup))
                overrides = model.get("operationSources", {})
                self.assertLessEqual(set(overrides), set(model["modules"]))
                for name in model["modules"]:
                    operation = modules[name] | overrides.get(name, {})
                    self.assertTrue(reads.intersection(operation["outboundRead"]), name)
                    inbound = operation["inboundState"]
                    if inbound.startswith("model."):
                        inbound = model[inbound.removeprefix("model.")]
                    self.assert_source_exists(inbound, legacy_revision)
        for name, operation in modules.items():
            with self.subTest(operation=name):
                self.assertLessEqual(set(operation["outboundRead"]), set(startup))
                for field in ("registration", "availability", "inboundState"):
                    if not operation[field].startswith("model."):
                        self.assert_source_exists(operation[field], legacy_revision)
                for reference in operation["outboundWrite"] + operation.get("inboundUpdates", []):
                    self.assert_source_exists(reference, legacy_revision)
                self.assertTrue(operation["evidence"])
                self.assertTrue(operation["result"])
        for variant in matrix["operationVariants"]:
            with self.subTest(variant=variant["operation"], models=variant["models"]):
                for code in variant["models"]:
                    self.assertIn(variant["operation"], models[code]["modules"])
                for field in ("inbound", "outbound", "availabilitySource", "reference"):
                    if field in variant:
                        self.assert_source_exists(variant[field], legacy_revision)
                self.assertTrue(variant["evidence"])
                self.assertTrue(variant["result"])
        for code, model in models.items():
            for entry in model.get("coreCoverage", []):
                with self.subTest(model=code, operation=entry.get("operation")):
                    for field in ("outbound", "inbound"):
                        reference = entry.get(field)
                        # A refused operation documents the absence of a
                        # frame with an explicit sentinel instead of a path.
                        if reference and not reference.startswith("none:"):
                            self.assert_source_exists(reference.split("#", 1)[0], legacy_revision)
                    test = entry.get("test")
                    if test:
                        path, _, symbol = test.partition("::")
                        source = ROOT / path
                        self.assertTrue(source.is_file(), test)
                        if symbol:
                            # Nested items such as 	ests::name are checked
                            # by their final segment.
                            self.assertIn(
                                symbol.rsplit("::", 1)[-1],
                                source.read_text(encoding="utf-8"),
                                test,
                            )

    def test_a3949_custom_equalizer_is_rejected_before_transmission(self):
        matrix = json.loads(MATRIX_PATH.read_text(encoding="utf-8"))
        model = next(entry for entry in matrix["models"] if entry["code"] == "A3949")
        coverage = next(
            entry
            for entry in model["coreCoverage"]
            if entry["operation"] == "rejectCustomEqualizer"
        )
        variant = next(
            entry
            for entry in matrix["operationVariants"]
            if entry["models"] == ["A3949"]
            and entry["operation"] == "equalizer_with_drc_tws"
            and entry.get("availabilitySource")
            == "core/crates/models/src/driver_features.rs::equalizer_is_writable"
        )
        for entry in (coverage, variant):
            self.assertEqual(entry["result"], "rejectedBeforeTransmission")
            self.assertEqual(
                entry["test"],
                "core/crates/session/tests/a3949_parity.rs::"
                "rejects_a_custom_equalizer_curve_before_sending_a_frame",
            )
            explanation = entry.get("note", entry.get("missing", ""))
            self.assertIn("InvalidEqualizerWrite", explanation)
        self.assertTrue(coverage["outbound"].startswith("none:"))
        self.assertTrue(coverage["inbound"].startswith("none:"))

    def test_a3947_a3955_anc_and_gesture_gaps_are_recorded(self):
        matrix = json.loads(MATRIX_PATH.read_text(encoding="utf-8"))
        variants = {
            (variant["operation"], tuple(variant["models"])): variant
            for variant in matrix["operationVariants"]
        }
        anc_fields = {
            "A3947": ("a3947_sound_modes", ("transportation", "environmentDetection")),
            "A3955": ("a3955_sound_modes", ("multiScene", "03 90")),
        }
        for model, (operation, fields) in anc_fields.items():
            with self.subTest(operation="anc", model=model):
                variant = variants.get((operation, (model,)))
                self.assertIsNotNone(variant, model)
                # The single-step sub-mode writes are confirmed by a fresh
                # state read-back; the ordered multi-step migration remains the
                # documented blocker with its missing step bodies and replies.
                self.assertEqual(variant["result"], "confirmedReadBack")
                for token in ("read-back", "06 81", "migration", *fields):
                    self.assertIn(token, variant["missing"], model)
        for model in ("A3947", "A3955"):
            with self.subTest(operation="gestures", model=model):
                variant = variants.get(("button_configuration", (model,)))
                self.assertIsNotNone(variant, model)
                # The per-button writes are confirmed from the measured button
                # block; the reset has no measured post-reset value and is
                # confirmed only by the matching acknowledgement.
                self.assertEqual(variant["result"], "confirmedReadBack")
                for token in ("04 81", "04 82", "read back", "acknowledgement"):
                    self.assertIn(token, variant["missing"], model)
                if model == "A3947":
                    self.assertIn("04 83", variant["missing"])

    def test_a3028_a3029_reference_frames(self):
        reference = json.loads(REFERENCE_PATH.read_text(encoding="utf-8"))
        outgoing = reference["outbound"]
        for name, command in (
            ("readState", bytes.fromhex("01 01")),
            ("writeNoiseCanceling", bytes.fromhex("06 81")),
            ("restoreNormal", bytes.fromhex("06 81")),
        ):
            with self.subTest(command=name):
                self.assert_frame(outgoing[name], bytes.fromhex("08 ee"), command)
        serial_offset = reference["stateBodyOffsets"]["serial"]
        mode_offset = reference["stateBodyOffsets"]["soundModes"]
        for code, replies in reference["inbound"].items():
            with self.subTest(model=code):
                expected_serial = f"{code[1:]}TEST00000000".encode("ascii")
                states = []
                for reply in ("initial", "noiseCanceling"):
                    frame = self.assert_frame(
                        replies[reply], bytes.fromhex("09 ff"), bytes.fromhex("01 01")
                    )
                    body = frame[9:-1]
                    self.assertEqual(body[serial_offset:serial_offset + 16], expected_serial)
                    states.append(body)
                initial, noise_canceling = states
                self.assertEqual(initial[mode_offset], 2)
                self.assertEqual(noise_canceling[mode_offset], 0)
                self.assertEqual(initial[:mode_offset], noise_canceling[:mode_offset])
                self.assertEqual(initial[mode_offset + 1:], noise_canceling[mode_offset + 1:])
        self.assertEqual(set(reference["inbound"]), {"A3028", "A3029"})

    def test_a3035_a3040_peer_frames(self):
        reference = json.loads(PEERS_REFERENCE_PATH.read_text(encoding="utf-8"))
        pages = reference["peerPages"]
        self.assertEqual(pages["evidence"], "protocolFixture")
        self.assertIn(
            "request_dual_connections_devices", pages["formatSource"]
        )
        self.assertIn("realistic_dual_connections_devices", pages["recordSource"])
        self.assertIn("a3035", pages["recordSource"].lower())
        self.assertIn("a3953", pages["measurementSource"].lower())
        self.assertIn("synthetic", pages["masking"].lower())

        bodies = {}
        for name in ("page1", "page2", "afterForget"):
            frame = self.assert_frame(
                pages["frames"][name], bytes.fromhex("09 ff"), bytes.fromhex("0b 01")
            )
            fixture = PEERS_REFERENCE_PATH.parent / pages["frameFiles"][name]
            self.assertEqual(
                fixture.read_bytes(), frame, f"{name} matches the published hex"
            )
            self.assertEqual(
                hashlib.sha256(frame).hexdigest(),
                pages["checksums"][name],
                f"{name} SHA-256",
            )
            bodies[name] = frame[9:-1]

        def records(body):
            parsed = []
            rest = body[2:]
            while rest:
                self.assertGreaterEqual(len(rest), 8, "record header fits")
                length = rest[0]
                self.assertGreaterEqual(length, 8, "length byte covers a record")
                record = rest[:length]
                self.assertEqual(len(record), length, "record length is honest")
                parsed.append(record)
                rest = rest[length:]
            return parsed

        first, second, after = (
            records(bodies["page1"]),
            records(bodies["page2"]),
            records(bodies["afterForget"]),
        )
        self.assertEqual(
            (bodies["page1"][0], bodies["page1"][1]), (2, 1), "page one header"
        )
        self.assertEqual(
            (bodies["page2"][0], bodies["page2"][1]), (2, 2), "page two header"
        )
        self.assertEqual(
            (bodies["afterForget"][0], bodies["afterForget"][1]),
            (1, 1),
            "the after-forget list is one page",
        )
        self.assertEqual(len(first), 1)
        self.assertEqual(len(second), 1)
        self.assertEqual(len(after), 1)
        addresses = [record[2:8] for record in first + second]
        self.assertEqual(
            addresses,
            [
                bytes.fromhex("02 11 22 33 44 55"),
                bytes.fromhex("02 11 22 33 44 66"),
            ],
        )
        self.assertEqual([record[1] for record in first + second], [1, 1])
        names = [
            record[8:].rstrip(b"\x00").decode("ascii") for record in first + second
        ]
        self.assertEqual(names, ["Synthetic Peer One", "Synthetic Peer Two"])
        self.assertEqual(after[0], first[0], "the remaining peer is unchanged")

        forget = pages["forget"]
        self.assertIn("dual_connections_forget", forget["source"])
        self.assertEqual(forget["command"], "0b83")
        self.assertEqual(forget["body"], "02 11 22 33 44 66")
        frame = self.assert_frame(
            forget["frame"], bytes.fromhex("08 ee"), bytes.fromhex("0b 83")
        )
        self.assertEqual(frame[9:-1], bytes.fromhex(forget["body"]))
        self.assertIn("missing", forget)
        self.assertIn("0b 01", forget["missing"].lower())

    def test_a3004_a3005_a3033_reference_frames(self):
        reference = json.loads(Q20I_Q11I_LIFE2NEO_PATH.read_text(encoding="utf-8"))
        self.assertEqual(set(reference["models"]), {"A3004", "A3005", "A3033"})
        expected_lengths = {"A3004": 61, "A3005": 55, "A3033": 34}
        for code, model in reference["models"].items():
            with self.subTest(model=code):
                offsets = model["stateBodyOffsets"]
                body = bytes.fromhex(model["stateBody"])
                self.assertEqual(len(body), expected_lengths[code])
                self.assertEqual(len(body), len(bytes.fromhex(model["inbound"]["initial"])) - 10)
                for name, hex_frame in model["inbound"].items():
                    frame = self.assert_frame(
                        hex_frame, bytes.fromhex("09 ff"), bytes.fromhex("01 01")
                    )
                    frame_body = frame[9:-1]
                    serial = frame_body[offsets["serial"]:offsets["serial"] + 16]
                    self.assertEqual(
                        serial, f"{code[1:]}TEST00000000".encode("ascii"), name
                    )
                    if name == "initial":
                        self.assertEqual(frame_body, body)
                if code == "A3004":
                    self.assertEqual(len(body), offsets["soundModes"] + 4 + 22)
                if code == "A3005":
                    self.assertEqual(len(body), offsets["autoPowerOff"] + 2 + 7)
                for name, hex_frame in model["outbound"].items():
                    self.assert_frame(hex_frame, bytes.fromhex("08 ee"), None)
        drc = reference["drc"]
        self.assert_frame(
            drc["outboundFrame"], bytes.fromhex("08 ee"), bytes.fromhex("02 83")
        )
        self.assertEqual(
            bytes.fromhex(drc["writeBody"]),
            bytes.fromhex(drc["outboundFrame"])[9:-1],
        )
        self.assertEqual(
            bytes.fromhex(reference["models"]["A3033"]["outbound"]["writeEqualizer"]),
            bytes.fromhex(
                "08 EE 00 00 00 02 81 14 00 FE FE 3C B4 8F A0 8E B4 74 88 E6"
            ),
            "the Life 2 Neo equalizer frame stays the legacy set_equalizer example",
        )

    def test_a3005_peer_page_frames(self):
        reference = json.loads(Q20I_Q11I_LIFE2NEO_PATH.read_text(encoding="utf-8"))
        pages = reference["models"]["A3005"]["peerPages"]
        self.assertEqual(pages["evidence"], "protocolFixture")
        self.assertIn(
            "request_dual_connections_devices", pages["formatSource"]
        )
        expected_sizes = {"page1": 92, "page2": 52, "afterForget": 92}
        bodies = {}
        for name, expected_size in expected_sizes.items():
            frame = self.assert_frame(
                pages["frames"][name], bytes.fromhex("09 ff"), bytes.fromhex("0b 01")
            )
            self.assertEqual(len(frame), expected_size)
            fixture = Q20I_Q11I_LIFE2NEO_PATH.parent / pages["frameFiles"][name]
            self.assertEqual(
                fixture.read_bytes(), frame, f"{name} matches the published hex"
            )
            self.assertEqual(
                hashlib.sha256(frame).hexdigest(),
                pages["checksums"][name],
                f"{name} SHA-256",
            )
            bodies[name] = frame[9:-1]
        first, second, after = (
            bodies["page1"],
            bodies["page2"],
            bodies["afterForget"],
        )
        self.assertEqual((first[0], first[1]), (2, 1))
        self.assertEqual((second[0], second[1]), (2, 2))
        self.assertEqual(first[0], second[0], "both pages report the same total")
        self.assertEqual((after[0], after[1]), (1, 1), "the after-forget list is one page")

        def records(body):
            parsed = []
            rest = body[2:]
            while rest:
                self.assertGreaterEqual(len(rest), 8, "record header fits")
                length = rest[0]
                self.assertGreaterEqual(length, 8, "length byte covers a record")
                record = rest[:length]
                self.assertEqual(len(record), length, "record length is honest")
                parsed.append(record)
                rest = rest[length:]
            return parsed

        page_one = records(first)
        page_two = records(second)
        remaining = records(after)
        self.assertEqual([record[0] for record in page_one + page_two], [0x28] * 3)
        self.assertEqual([record[1] for record in page_one], [1, 0])
        self.assertEqual([record[1] for record in page_two], [0])
        addresses = [record[2:8] for record in page_one + page_two]
        self.assertEqual(
            addresses,
            [
                bytes.fromhex("02 11 22 33 44 55"),
                bytes.fromhex("02 11 22 33 44 66"),
                bytes.fromhex("02 11 22 33 44 77"),
            ],
        )
        names = [
            record[8:].rstrip(b"\x00").decode("ascii")
            for record in page_one + page_two
        ]
        self.assertEqual(
            names,
            ["Synthetic Peer One", "Synthetic Peer Two", "Synthetic Peer Three"],
        )
        for record in page_one + page_two:
            self.assertEqual(len(record[8:]), 32, "name field is 32 bytes")
        # The fixed re-read is the two peers left after forgetting position one;
        # it is the independent reference for the session's removal check.
        self.assertEqual(remaining, [page_one[0], page_two[0]])
        self.assertIn("synthetic", pages["masking"].lower())
        self.assertIn("outbound", pages["masking"].lower())

        forget = pages["forget"]
        self.assertIn("dual_connections_forget", forget["source"])
        self.assertEqual(forget["command"], "0b83")
        self.assertEqual(forget["body"], "02 11 22 33 44 66")
        frame = self.assert_frame(
            forget["frame"], bytes.fromhex("08 ee"), bytes.fromhex("0b 83")
        )
        self.assertEqual(frame[9:-1], bytes.fromhex(forget["body"]))
        self.assertIn("synthetic", forget["masking"].lower())
        self.assertIn("acknowledgement", forget["missing"].lower())
        self.assertIn("0b 01", forget["missing"].lower())

    def test_a3931_a3935_reference_frames(self):
        reference = json.loads(A3931_REFERENCE_PATH.read_text(encoding="utf-8"))
        outgoing = reference["outbound"]
        for name, command in (
            ("readState", bytes.fromhex("01 01")),
            ("readIdentity", bytes.fromhex("01 05")),
            ("writeNoiseCanceling", bytes.fromhex("06 81")),
            ("restoreNormal", bytes.fromhex("06 81")),
            ("writeCustomEqualizer", bytes.fromhex("02 83")),
            ("writeSignatureEqualizer", bytes.fromhex("02 83")),
            ("writeAutoPowerOffDisabled", bytes.fromhex("01 86")),
            ("writeAutoPowerOffEnabledDuration3", bytes.fromhex("01 86")),
            ("writeButtonLeftDoubleAction4", bytes.fromhex("04 81")),
            ("resetButtons", bytes.fromhex("04 82")),
            ("writeTouchToneOn", bytes.fromhex("01 83")),
            ("writeTouchToneOff", bytes.fromhex("01 83")),
        ):
            with self.subTest(command=name):
                self.assert_frame(outgoing[name], bytes.fromhex("08 ee"), command)

        button = self.assert_frame(
            outgoing["writeButtonLeftDoubleAction4"], bytes.fromhex("08 ee"), bytes.fromhex("04 81")
        )        # The legacy per-button body is side 0, button id 0 and the packed action.
        self.assertEqual(button[9:-1], bytes.fromhex("00 00 04"))
        self.assertEqual(self.assert_frame(outgoing["resetButtons"], bytes.fromhex("08 ee"), bytes.fromhex("04 82"))[9:-1], b"")
        self.assertEqual(self.assert_frame(outgoing["writeTouchToneOn"], bytes.fromhex("08 ee"), bytes.fromhex("01 83"))[9:-1], bytes([1]))
        self.assertEqual(self.assert_frame(outgoing["writeTouchToneOff"], bytes.fromhex("08 ee"), bytes.fromhex("01 83"))[9:-1], bytes([0]))

        for name, command in (
            ("buttonAction", bytes.fromhex("04 81")),
            ("resetButtons", bytes.fromhex("04 82")),
        ):
            with self.subTest(acknowledgement=name):
                ack = self.assert_frame(
                    reference["inbound"]["acknowledgements"][name],
                    bytes.fromhex("09 ff"),
                    command,
                )
                self.assertEqual(ack[9:-1], b"")

        offsets = reference["stateBodyOffsets"]
        state = self.assert_frame(
            reference["inbound"]["state"], bytes.fromhex("09 ff"), bytes.fromhex("01 01")
        )
        body = state[9:-1]
        self.assertEqual(len(body), reference["stateLength"])
        self.assertEqual(
            body[offsets["equalizerPreset"]:offsets["equalizerPreset"] + 2],
            bytes.fromhex("00 00"),
        )
        self.assertEqual(
            body[offsets["soundModes"]:offsets["soundModes"] + 4],
            bytes.fromhex("00 00 01 00"),
        )
        self.assertEqual(
            body[offsets["autoPowerOff"]:offsets["autoPowerOff"] + 2],
            bytes.fromhex("00 00"),
        )
        self.assertEqual(
            len(body[offsets["buttonConfiguration"]:offsets["buttonConfiguration"] + 12]),
            12,
        )
        self.assertEqual(body[offsets["touchTone"]], 0)

        equalizer = self.assert_frame(
            outgoing["writeCustomEqualizer"], bytes.fromhex("08 ee"), bytes.fromhex("02 83")
        )
        equalizer_body = equalizer[9:-1]
        self.assertEqual(len(equalizer_body), 34)
        self.assertEqual(equalizer_body[0:2], bytes.fromhex("fe fe"))
        self.assertEqual(equalizer_body[2:10], equalizer_body[10:18])
        self.assertEqual(equalizer_body[18:26], equalizer_body[26:34])

        serials = {}
        for code, identity_hex in reference["inbound"]["identities"].items():
            identity = self.assert_frame(
                identity_hex, bytes.fromhex("09 ff"), bytes.fromhex("01 05")
            )
            identity_body = identity[9:-1]
            self.assertEqual(len(identity_body), 26)
            self.assertEqual(identity_body[:10], b"00.0000.00")
            serial = identity_body[10:26]
            serials[code] = serial
            self.assertEqual(serial, f"{code[1:]}TEST00000000".encode("ascii"))
        self.assertEqual(set(serials), {"A3931", "A3935"})

    def test_a3933_a3939_reference_frames(self):
        reference = json.loads(A3933_REFERENCE_PATH.read_text(encoding="utf-8"))
        outgoing = reference["outbound"]
        for name, command in (
            ("readState", bytes.fromhex("01 01")),
            ("writeNoiseCanceling", bytes.fromhex("06 81")),
            ("restoreNormal", bytes.fromhex("06 81")),
            ("writeCustomEqualizer", bytes.fromhex("02 81")),
            ("writeTrebleReducerEqualizer", bytes.fromhex("02 81")),
            ("writeGamingModeOff", bytes.fromhex("01 87")),
            ("writeGamingModeOn", bytes.fromhex("01 87")),
            ("writeButtonLeftDoubleAction4", bytes.fromhex("04 81")),
            ("resetButtons", bytes.fromhex("04 82")),
            ("writeTouchToneOn", bytes.fromhex("01 83")),
            ("writeWearingDetectionOn", bytes.fromhex("01 81")),
            ("writeCycleNoTransparency", bytes.fromhex("06 82")),
        ):
            with self.subTest(command=name):
                self.assert_frame(outgoing[name], bytes.fromhex("08 ee"), command)

        for name, command, expected_body in (
            ("writeButtonLeftDoubleAction4", "04 81", "00 00 04"),
            ("writeTouchToneOn", "01 83", "01"),
            ("writeWearingDetectionOn", "01 81", "01"),
            ("writeCycleNoTransparency", "06 82", "05"),
        ):
            with self.subTest(command=name):
                frame = self.assert_frame(
                    outgoing[name],
                    bytes.fromhex("08 ee"),
                    bytes.fromhex(command),
                )
                self.assertEqual(frame[9:-1], bytes.fromhex(expected_body))
        self.assertEqual(
            self.assert_frame(
                outgoing["resetButtons"], bytes.fromhex("08 ee"), bytes.fromhex("04 82")
            )[9:-1],
            b"",
        )

        for name, command in (
            ("buttonAction", bytes.fromhex("04 81")),
            ("resetButtons", bytes.fromhex("04 82")),
            ("touchTone", bytes.fromhex("01 83")),
            ("wearingDetection", bytes.fromhex("01 81")),
            ("ambientSoundModeCycle", bytes.fromhex("06 82")),
        ):
            with self.subTest(acknowledgement=name):
                ack = self.assert_frame(
                    reference["inbound"]["acknowledgements"][name],
                    bytes.fromhex("09 ff"),
                    command,
                )
                self.assertEqual(ack[9:-1], b"")

        offsets = reference["stateBodyOffsets"]
        self.assertEqual(set(reference["inbound"]), {"A3933", "A3939", "acknowledgements"})
        for code, state_hex in reference["inbound"].items():
            if code == "acknowledgements":
                continue
            with self.subTest(model=code):
                expected_serial = f"{code[1:]}TEST00000000".encode("ascii")
                state = self.assert_frame(
                    state_hex, bytes.fromhex("09 ff"), bytes.fromhex("01 01")
                )
                body = state[9:-1]
                self.assertEqual(len(body), reference["stateLength"])
                self.assertEqual(
                    body[offsets["serial"]:offsets["serial"] + 16], expected_serial
                )
                self.assertEqual(
                    body[offsets["firmware"]:offsets["firmware"] + 10], b"00.0000.00"
                )
                self.assertEqual(
                    body[offsets["soundModes"]:offsets["soundModes"] + 4],
                    bytes.fromhex("00 00 01 00"),
                )
                self.assertEqual(body[offsets["gamingMode"]], 0)
                self.assertEqual(
                    len(body[offsets["buttonConfiguration"]:offsets["buttonConfiguration"] + 12]),
                    12,
                )
                self.assertEqual(body[offsets["ambientSoundModeCycle"]], 7)
                self.assertEqual(body[offsets["touchTone"]], 0)
                self.assertEqual(body[offsets["wearingDetection"]], 0)

        equalizer = self.assert_frame(
            outgoing["writeCustomEqualizer"], bytes.fromhex("08 ee"), bytes.fromhex("02 81")
        )
        equalizer_body = equalizer[9:-1]
        self.assertEqual(len(equalizer_body), 22)
        self.assertEqual(equalizer_body[0:2], bytes.fromhex("fe fe"))
        self.assertEqual(equalizer_body[2:12], equalizer_body[12:22])

        for name, enabled in (("writeGamingModeOff", 0), ("writeGamingModeOn", 1)):
            frame = self.assert_frame(
                outgoing[name], bytes.fromhex("08 ee"), bytes.fromhex("01 87")
            )
            self.assertEqual(frame[9:-1], bytes([enabled]))

    def test_a3954_peer_frames(self):
        reference = json.loads(A3954_PEERS_REFERENCE_PATH.read_text(encoding="utf-8"))
        pages = reference["peerPages"]
        self.assertEqual(reference["models"], ["A3954"])
        self.assertEqual(pages["evidence"], "protocolFixture")
        self.assertIn(
            "request_dual_connections_devices", pages["formatSource"]
        )
        self.assertIn("DualConnectionsDevice", pages["pageLayoutSource"])
        self.assertIn(
            "parses_a_name_truncated_mid_utf8_character", pages["measurementSource"]
        )
        self.assertIn("synthetic", pages["masking"].lower())

        bodies = {}
        for name in ("page1", "page2", "afterForget"):
            frame = self.assert_frame(
                pages["frames"][name], bytes.fromhex("09 ff"), bytes.fromhex("0b 01")
            )
            fixture = A3954_PEERS_REFERENCE_PATH.parent / pages["frameFiles"][name]
            self.assertEqual(
                fixture.read_bytes(), frame, f"{name} matches the published hex"
            )
            self.assertEqual(
                hashlib.sha256(frame).hexdigest(),
                pages["checksums"][name],
                f"{name} SHA-256",
            )
            bodies[name] = frame[9:-1]

        def records(body):
            parsed = []
            rest = body[2:]
            while rest:
                self.assertGreaterEqual(len(rest), 8, "record header fits")
                length = rest[0]
                self.assertGreaterEqual(length, 8, "length byte covers a record")
                record = rest[:length]
                self.assertEqual(len(record), length, "record length is honest")
                parsed.append(record)
                rest = rest[length:]
            return parsed

        first, second, after = (
            records(bodies["page1"]),
            records(bodies["page2"]),
            records(bodies["afterForget"]),
        )
        self.assertEqual(
            (bodies["page1"][0], bodies["page1"][1]), (2, 1), "page one header"
        )
        self.assertEqual(
            (bodies["page2"][0], bodies["page2"][1]), (2, 2), "page two header"
        )
        self.assertEqual(
            (bodies["afterForget"][0], bodies["afterForget"][1]),
            (1, 1),
            "the after-forget list is one page",
        )
        self.assertEqual((len(first), len(second), len(after)), (2, 2, 3))
        addresses = [record[2:8] for record in first + second]
        self.assertEqual(
            addresses,
            [
                bytes.fromhex("02 11 22 33 44 55"),
                bytes.fromhex("02 11 22 33 44 66"),
                bytes.fromhex("02 11 22 33 44 77"),
                bytes.fromhex("02 11 22 33 44 88"),
            ],
        )
        self.assertEqual([record[1] for record in first + second], [1, 1, 0, 0])
        names = [
            record[8:].rstrip(b"\x00").decode("ascii") for record in first + second
        ]
        self.assertEqual(
            names,
            [
                "Synthetic Peer One",
                "Synthetic Peer Two",
                "Synthetic Peer Three",
                "Synthetic Peer Four",
            ],
        )
        self.assertEqual(
            after,
            [first[0], second[0], second[1]],
            "the after-forget page keeps the remaining peers in order",
        )

        forget = pages["forget"]
        self.assertIn("dual_connections_forget", forget["source"])
        self.assertEqual(forget["command"], "0b83")
        self.assertEqual(forget["body"], "02 11 22 33 44 66")
        frame = self.assert_frame(
            forget["frame"], bytes.fromhex("08 ee"), bytes.fromhex("0b 83")
        )
        self.assertEqual(frame[9:-1], bytes.fromhex(forget["body"]))
        self.assertIn("missing", forget)
        self.assertIn("0b 01", forget["missing"].lower())

    def assert_frame(self, hex_frame, prefix, command):
        frame = bytes.fromhex(hex_frame)
        self.assertEqual(frame[:2], prefix)
        if command is not None:
            self.assertEqual(frame[5:7], command)
        self.assertEqual(int.from_bytes(frame[7:9], "little"), len(frame))
        self.assertEqual(frame[-1], sum(frame[:-1]) & 0xff)
        return frame

    def test_d1301_sleep_reference_frames(self):
        reference = json.loads(D1301_REFERENCE_PATH.read_text(encoding="utf-8"))
        self.assertEqual(reference["sourceModelPrefix"], "1301")
        offsets = reference["stateBodyOffsets"]
        self.assertEqual(offsets["serial"], 14)
        self.assertEqual(offsets["postSleepAudio"], 144)
        self.assertEqual(offsets["autoSwitchOnceAsleep"], 148)

        commands = {
            "postSleepKeep": bytes.fromhex("01 01"),
            "postSleepPause": bytes.fromhex("01 01"),
            "postSleepPlayLocal": bytes.fromhex("01 01"),
            "autoStopTimer": bytes.fromhex("15 03"),
            "autoStopTimerEnabled": bytes.fromhex("15 03"),
            "alarmsEmpty": bytes.fromhex("14 01"),
            "alarmsFilled": bytes.fromhex("14 01"),
            "alarmsChanged": bytes.fromhex("14 01"),
            "alarmsAfterDelete": bytes.fromhex("14 01"),
        }
        frames = {}
        for name, expected in commands.items():
            entry = reference["inbound"][name]
            path = ROOT / "core/data" / entry["file"]
            self.assertTrue(path.is_file(), entry["file"])
            self.assertEqual(
                hashlib.sha256(path.read_bytes()).hexdigest(),
                entry["sha256"],
                entry["file"],
            )
            frame = path.read_bytes()
            frames[name] = self.assert_frame(frame.hex(" "), bytes.fromhex("09 ff"), expected)

        for name, expected in (
            ("postSleepKeep", (1, 0)),
            ("postSleepPause", (0, 1)),
            ("postSleepPlayLocal", (1, 1)),
        ):
            body = frames[name][9:-1]
            self.assertEqual(len(body), 150, name)
            self.assertEqual(
                body[offsets["serial"]:offsets["serial"] + 16],
                b"1301TEST00000000",
                name,
            )
            self.assertEqual(
                (
                    body[offsets["postSleepAudio"]],
                    body[offsets["autoSwitchOnceAsleep"]],
                ),
                expected,
                name,
            )
            self.assertEqual(body[offsets["firmware"]:offsets["firmware"] + 5], b"01.91")

        timer = frames["autoStopTimer"][9:-1]
        self.assertEqual(timer, bytes.fromhex("00 1e 00 01 3c 00 00 00"))
        # The enabled report is derived from the published one by patching the
        # enabled and duration bytes and recomputing the checksum.
        self.assertEqual(
            frames["autoStopTimerEnabled"][9:-1],
            bytes.fromhex("01 2d 00 01 3c 00 00 00"),
        )
        self.assertEqual(len(frames["alarmsEmpty"][9:-1]), 0)
        filled = frames["alarmsFilled"][9:-1]
        changed = frames["alarmsChanged"][9:-1]
        self.assertEqual(len(filled), 16)
        self.assertEqual(len(changed), 16)
        self.assertEqual(filled[8:], changed[8:], "only the first alarm changes")
        self.assertNotEqual(filled[:8], changed[:8])
        self.assertEqual(len(reference["alarmRecords"]["filled"]), 2)
        self.assertEqual(len(reference["alarmRecords"]["changed"]), 2)
        # The post-delete list is derived from the filled list by removing the
        # last record and recomputing the checksum.
        self.assertEqual(frames["alarmsAfterDelete"][9:-1], filled[:8])

        captured = {
            "setAlarm": bytes.fromhex("14 81"),
            "updateAlarm": bytes.fromhex("14 81"),
            "deleteAlarm": bytes.fromhex("14 82"),
            "setAutoStopTimer": bytes.fromhex("15 85"),
        }
        for name, command in captured.items():
            self.assert_frame(reference["outbound"][name], bytes.fromhex("08 ee"), command)
        self.assertEqual(
            reference["outbound"]["setAutoStopTimer"],
            "08 EE 00 00 00 15 85 0E 00 01 2D 00 01 CD",
        )

    def test_d1301_core_coverage_uses_the_published_fixtures(self):
        matrix = json.loads(MATRIX_PATH.read_text(encoding="utf-8"))
        model = next(entry for entry in matrix["models"] if entry["code"] == "D1301")
        coverage = {entry["operation"]: entry for entry in model["coreCoverage"]}
        for operation in (
            "identifyFromState",
            "readState",
            "readAutoStopTimer",
            "readAlarms",
            "writePostSleepAudio",
            "writeAutoSwitchOnceAsleep",
            "writeListeningMode",
            "writeDefaultListeningMode",
            "writeNoiseCanceling",
            "writeAutoStopTimer",
            "writeAlarms",
            "deleteAlarm",
        ):
            with self.subTest(operation=operation):
                self.assertIn(operation, coverage)
        for entry in coverage.values():
            for field in ("inbound", "outbound", "test"):
                reference = entry.get(field)
                if reference:
                    self.assert_source_exists(reference, matrix.get("legacyRevision"))
        variants = {
            entry["operation"]: entry
            for entry in matrix["operationVariants"]
            if "D1301" in entry["models"]
        }
        for operation in ("d1301_auto_stop_timer", "d1301_alarms"):
            self.assertEqual(
                variants[operation]["result"], "confirmedReadBack", operation
            )
        self.assertIn("d1301-sleep-reference", model["variants"])
        self.assertEqual(model["reference"], "core/data/d1301-sleep-reference.json")
