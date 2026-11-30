import hashlib
import json
import re
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
MATRIX_PATH = ROOT / "docs/model-parity-1.2.json"
REFERENCE_PATH = ROOT / "core/data/a3028-a3029-mode-reference.json"
PEERS_REFERENCE_PATH = ROOT / "core/data/a3954-peers-reference.json"


class ModelParityTest(unittest.TestCase):
    def assert_source_exists(self, reference):
        path, _, symbol = reference.partition("::")
        source = ROOT / path
        self.assertTrue(source.is_file(), reference)
        if symbol:
            self.assertIn(symbol, source.read_text(encoding="utf-8"), reference)

    def test_every_public_model_resolves_its_operations(self):
        matrix = json.loads(MATRIX_PATH.read_text(encoding="utf-8"))
        source = (ROOT / matrix["source"]).read_text(encoding="utf-8")
        enum = source.split("pub enum DeviceModel {", 1)[1].split("\n}", 1)[0]
        codes = set(re.findall(r"\bSoundcore([AD]\d+\w*),", enum))
        models = {entry["code"]: entry for entry in matrix["models"]}
        self.assertEqual(len(models), len(matrix["models"]), "Duplicate model code")
        self.assertEqual(set(models), codes)

        startup = matrix["startupOperations"]
        modules = matrix["moduleOperations"]
        for name, operation in startup.items():
            with self.subTest(startup=name):
                self.assert_source_exists(operation["outbound"])
                if operation["inbound"] != "model.stateParserSource":
                    self.assert_source_exists(operation["inbound"])
        self.assertEqual(
            set(modules), {name for model in models.values() for name in model["modules"]}
        )
        for code, model in models.items():
            with self.subTest(model=code):
                self.assert_source_exists(model["legacyDriver"])
                self.assert_source_exists(model["stateParserSource"])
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
                    self.assert_source_exists(inbound)
        for name, operation in modules.items():
            with self.subTest(operation=name):
                self.assertLessEqual(set(operation["outboundRead"]), set(startup))
                for field in ("registration", "availability", "inboundState"):
                    if not operation[field].startswith("model."):
                        self.assert_source_exists(operation[field])
                for reference in operation["outboundWrite"] + operation.get("inboundUpdates", []):
                    self.assert_source_exists(reference)
                self.assertTrue(operation["evidence"])
                self.assertTrue(operation["result"])
        for variant in matrix["operationVariants"]:
            with self.subTest(variant=variant["operation"], models=variant["models"]):
                for code in variant["models"]:
                    self.assertIn(variant["operation"], models[code]["modules"])
                for field in ("inbound", "outbound", "availabilitySource", "reference"):
                    if field in variant:
                        self.assert_source_exists(variant[field])
                self.assertTrue(variant["evidence"])
                self.assertTrue(variant["result"])
        for code, model in models.items():
            for entry in model.get("coreCoverage", []):
                with self.subTest(model=code, operation=entry.get("operation")):
                    for field in ("outbound", "inbound"):
                        reference = entry.get(field)
                        if reference:
                            self.assert_source_exists(reference.split("#", 1)[0])
                    test = entry.get("test")
                    if test:
                        self.assert_source_exists(test)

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

    def test_a3954_peer_frames(self):
        reference = json.loads(PEERS_REFERENCE_PATH.read_text(encoding="utf-8"))
        pages = reference["peerPages"]
        self.assertEqual(reference["models"], ["A3954"])
        self.assertEqual(pages["evidence"], "protocolFixture")
        self.assertIn("request_dual_connections_devices", pages["formatSource"])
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
        self.assertEqual(frame[5:7], command)
        self.assertEqual(int.from_bytes(frame[7:9], "little"), len(frame))
        self.assertEqual(frame[-1], sum(frame[:-1]) & 0xff)
        return frame
