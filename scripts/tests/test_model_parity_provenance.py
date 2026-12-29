"""Provenance checks for historical parity sources (#487)."""

import copy
import hashlib
import importlib.util
import json
import re
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
CONTRACT_PATH = ROOT / "scripts/model_parity_android_contract.py"
ANDROID_PATH = ROOT / "scripts/model_parity_android.py"
LEDGER_RELATIVE = "docs/model-parity-provenance.json"
HISTORICAL_PREFIX = "lib/src/devices/"
FULL_SHA = re.compile(r"^[0-9a-f]{40}$")


def _load_module(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    sys.modules[name] = module
    spec.loader.exec_module(module)
    return module


contract = _load_module("model_parity_android_contract_provenance", CONTRACT_PATH)
android = _load_module("model_parity_android_provenance", ANDROID_PATH)


def load_json(path):
    return json.loads(Path(path).read_text(encoding="utf-8"))


def write_json(path, data):
    Path(path).write_text(
        json.dumps(data, ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
    )


def walk_strings(value):
    if isinstance(value, dict):
        for item in value.values():
            yield from walk_strings(item)
    elif isinstance(value, list):
        for item in value:
            yield from walk_strings(item)
    elif isinstance(value, str):
        yield value


def ledger_data(root=ROOT):
    return load_json(Path(root) / LEDGER_RELATIVE)


def doc_historical_paths(document):
    paths = set()
    pattern = re.compile(r"lib/src/devices/[A-Za-z0-9_./-]+")
    for value in walk_strings(document):
        paths.update(pattern.findall(value))
    return paths


def models_from_symbols(symbols):
    return {
        code
        for symbol in symbols
        for code in re.findall(r"\bSoundcore([AD]\d+\w*)\b", symbol)
    }


def build_isolated_root(directory):
    """Copy only evidence inputs; the legacy lib/src/devices tree is omitted."""
    root = Path(directory)
    docs = root / "docs"
    docs.mkdir(parents=True)
    for name in (
        "model-parity-1.2.json",
        "model-parity-android.json",
        "model-parity-surfaces.json",
        "model-parity-android-exceptions.md",
        "model-parity-android.md",
        "model-parity-android-fixtures.json",
        "model-parity-android-legacy-demo.json",
        "model-parity-android-baseline.json",
        "model-parity-provenance.json",
    ):
        shutil.copyfile(ROOT / "docs" / name, docs / name)
    (docs / "history").mkdir()
    for relative in ("device-development.md", "history/upstream.md"):
        shutil.copyfile(ROOT / "docs" / relative, docs / relative)
    shutil.copytree(ROOT / "core" / "data", root / "core" / "data")

    test_paths = set()
    for name in (
        "model-parity-1.2.json",
        "model-parity-android.json",
        "model-parity-android-fixtures.json",
    ):
        document = load_json(docs / name)
        for value in walk_strings(document):
            if value.startswith("test:"):
                test_paths.add(value[len("test:"):].split("::", 1)[0])
    ledger = load_json(docs / "model-parity-provenance.json")
    for section in ("sources", "evidence"):
        for entry in ledger[section]:
            for oracle in entry.get("oracle", []):
                if oracle.get("kind") == "test":
                    test_paths.add(oracle["path"])
    for relative in sorted(test_paths):
        source = ROOT / relative
        if not source.is_file():
            raise AssertionError(f"referenced test source is missing: {relative}")
        destination = root / relative
        destination.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source, destination)
    return root


class ProvenanceCase(unittest.TestCase):
    def assert_error(self, errors, fragment):
        self.assertTrue(
            any(fragment in error for error in errors),
            f"expected {fragment!r} in errors: {errors[:6]}",
        )


class ProvenanceRegistryTest(ProvenanceCase):
    def test_desktop_origin_rejects_rewritten_fields_without_history(self):
        record = ledger_data()["desktopSurfaces"]
        self.assertEqual(contract.validate_desktop_origin(record), [])
        for field in ("revision", "path", "sha256", "names"):
            with self.subTest(field=field):
                self.assertTrue(contract.validate_desktop_origin(record | {field: "rewritten"}))

    def test_desktop_columns_preserve_the_original_rows_when_history_is_present(self):
        record = ledger_data()["desktopSurfaces"]
        if not (ROOT / ".git").exists():
            self.skipTest("an exported tree has no historical blobs")
        revision = record["revision"]
        if subprocess.run(["git", "cat-file", "-e", revision], cwd=ROOT, capture_output=True).returncode:
            self.skipTest("the shallow checkout does not contain the historical revision")
        original = subprocess.check_output(["git", "show", revision + ":" + record["path"]], cwd=ROOT)
        self.assertEqual(hashlib.sha256(original).hexdigest(), record["sha256"])
        baseline = json.loads(original)
        current = load_json(ROOT / record["path"])
        mapping = record["names"]
        self.assertEqual(len(set(mapping.values())), 2)

        def rows(document, column):
            entries = [(None, item) for item in document["application"]]
            entries.extend((model["code"], item) for model in document["models"]
                           for item in model["capabilities"])
            for code, item in entries:
                cell = item[column]
                result = cell if isinstance(cell, str) else cell["status"]
                exception = cell.get("exception") if isinstance(cell, dict) else None
                yield code, item["id"], item.get("group"), result, exception

        for previous, live in mapping.items():
            with self.subTest(column=live):
                # Future models may add rows without changing any of the original evidence.
                expected = list(rows(baseline, previous))
                keys = {(code, cap) for code, cap, *_ in expected}
                self.assertCountEqual(expected, (r for r in rows(current, live) if r[:2] in keys))

    def test_legacy_demo_fixture_is_frozen(self):
        # Git blob at ce7b9725052a5eb54859ada28749911bbc4c8944, where
        # android_parity_demo_catalog last matched all 40 legacy demo models.
        self.assertEqual(
            contract.oracle_sha256(ROOT, "docs/model-parity-android-legacy-demo.json"),
            "4f4cdfa793960ef5d7957f48b980f83b1bb97a0045352dd4158189ede772df07",
        )

    def test_local_provenance_registry_is_valid_without_network_or_git(self):
        self.assertTrue((ROOT / LEDGER_RELATIVE).is_file())
        self.assertEqual([], contract.validate_provenance(ROOT))
        self.assertEqual([], contract.check_historical_references(ROOT))

    def test_inventory_covers_every_consumer_and_matches_the_ledger(self):
        summary, errors = contract.historical_reference_inventory(ROOT)
        self.assertEqual([], errors)
        by_consumer = summary["byConsumer"]
        self.assertTrue({"matrix", "android", "fixtures"} <= set(by_consumer))
        self.assertTrue(set(by_consumer) <= {"matrix", "android", "fixtures", "surfaces"})
        documents = {
            "matrix": load_json(ROOT / "docs/model-parity-1.2.json"),
            "android": load_json(ROOT / "docs/model-parity-android.json"),
            "fixtures": load_json(ROOT / "docs/model-parity-android-fixtures.json"),
            "surfaces": load_json(ROOT / "docs/model-parity-surfaces.json"),
        }
        for consumer, document in documents.items():
            self.assertEqual(
                doc_historical_paths(document),
                set(by_consumer.get(consumer, [])),
                consumer,
            )
        ledger = ledger_data()
        ledger_paths = {entry["path"] for entry in ledger["sources"]}
        self.assertEqual(ledger_paths, set(summary["union"]))
        self.assertGreaterEqual(summary["referenceCount"], len(summary["union"]))

    def test_historical_android_excerpt_with_a_forged_digest_still_fails_with_git_history(self):
        data = ledger_data()
        archive = data["androidSources"]
        revision = archive["revision"]
        if not contract._git_has_revision(ROOT, revision):
            self.skipTest("the historical commit is unavailable in this source checkout")
        kotlin_path = next(path for path in archive["files"] if path.endswith(".kt"))
        for path in (kotlin_path, "lib/src/api/session.rs"):
            with self.subTest(path=path):
                tampered = copy.deepcopy(data)
                anchors = tampered["androidSources"]["files"][path]
                anchor, entry = next(iter(anchors.items()))
                entry["excerpt"] += " /* altered after sourceRevision */"
                entry["sha256"] = contract.android_excerpt_sha256(
                    revision, path, anchor, entry["excerpt"]
                )
                self.assert_error(
                    contract.validate_provenance_data(tampered, ROOT),
                    f"{path}::{anchor} excerpt is not in the file at {revision}",
                )

    def test_inventory_deduplicates_consumer_references(self):
        summary, errors = contract.historical_reference_inventory(ROOT)
        self.assertEqual([], errors)
        references, catalog_errors = contract._historical_reference_catalog(ROOT)
        self.assertEqual([], catalog_errors)
        keys = [
            (
                reference["consumer"],
                reference["path"],
                reference["symbol"],
                reference["revision"],
            )
            for reference in references
        ]
        self.assertEqual(len(keys), len(set(keys)))
        self.assertEqual(len(keys), summary["referenceCount"])
        for consumer, paths in summary["byConsumer"].items():
            self.assertEqual(
                {key[1] for key in keys if key[0] == consumer},
                set(paths),
                consumer,
            )

    def test_source_entries_record_full_provenance_and_live_oracles(self):
        ledger = ledger_data()
        matrix = load_json(ROOT / "docs/model-parity-1.2.json")
        android_doc = load_json(ROOT / "docs/model-parity-android.json")
        self.assertEqual(matrix.get("legacyRevision"), ledger.get("legacyRevision"))
        revisions = {entry["revision"] for entry in ledger["sources"]}
        self.assertIn(android_doc.get("sourceRevision"), revisions)
        gate = android.AndroidGate(ROOT)
        for entry in ledger["sources"]:
            with self.subTest(path=entry.get("path"), revision=entry.get("revision")):
                self.assertEqual(contract.PROVENANCE_SOURCE_FIELDS, set(entry))
                self.assertRegex(entry["revision"], FULL_SHA)
                self.assertTrue(entry["path"].startswith(HISTORICAL_PREFIX))
                self.assertNotIn("..", entry["path"])
                self.assertNotIn("\\", entry["path"])
                self.assertEqual("legacy_source", entry["sourceType"])
                self.assertTrue(entry["symbols"])
                self.assertEqual(len(entry["symbols"]), len(set(entry["symbols"])))
                self.assertIn(entry["symbol"], entry["symbols"])
                self.assertTrue(entry["transformations"])
                self.assertTrue(all(item.strip() for item in entry["transformations"]))
                self.assertTrue(entry["authorship"].strip())
                self.assertTrue(entry["masking"].strip())
                kinds = [oracle["kind"] for oracle in entry["oracle"]]
                self.assertIn("test", kinds)
                self.assertTrue({"fixture", "doc"} & set(kinds))
                for oracle in entry["oracle"]:
                    if oracle["kind"] == "test":
                        self.assertTrue(
                            oracle["path"].startswith(contract.PROVENANCE_TEST_PREFIXES)
                        )
                        self.assertIsNone(
                            gate._resolve_test(oracle["path"], oracle["symbol"])
                        )
                    elif oracle["kind"] == "fixture":
                        self.assertIn(oracle["path"], contract.ORACLE_FIXTURE_PATHS)
                        actual = contract.oracle_sha256(ROOT, oracle["path"])
                        self.assertEqual(actual, oracle["sha256"])
                    elif oracle["kind"] == "doc":
                        self.assertIn(oracle["path"], contract.ORACLE_DOC_PATHS)
                        text = (ROOT / oracle["path"]).read_text(encoding="utf-8")
                        self.assertIn(oracle["anchor"], text)
                evidence_symbols = []
                for item in entry["symbolEvidence"]:
                    self.assertEqual({"symbol", "excerpt", "sha256"}, set(item))
                    self.assertLessEqual(len(item["excerpt"]), 400)
                    self.assertNotIn("\n", item["excerpt"])
                    self.assertNotIn("\r", item["excerpt"])
                    self.assertIn(item["symbol"], item["excerpt"])
                    self.assertEqual(
                        hashlib.sha256(item["excerpt"].encode("utf-8")).hexdigest(),
                        item["sha256"],
                    )
                    evidence_symbols.append(item["symbol"])
                self.assertEqual(set(entry["symbols"]), set(evidence_symbols))
                self.assertEqual(len(evidence_symbols), len(set(evidence_symbols)))
                self.assertIsNone(
                    contract.resolve_historical_source(
                        ROOT, entry["path"], entry["symbol"], entry["revision"]
                    )
                )
                self.assertIsNotNone(
                    contract.resolve_historical_source(
                        ROOT, entry["path"], entry["symbol"], "0" * 40
                    )
                )

    def test_evidence_distinguishes_capture_reconstruction_and_synthetic_reply(self):
        ledger = ledger_data()
        evidence = ledger["evidence"]
        self.assertTrue(evidence)
        types = {entry["sourceType"] for entry in evidence}
        self.assertTrue(
            {"sanitized_capture", "reconstruction", "synthetic_reply"} <= types
        )
        self.assertTrue(types <= set(contract.PROVENANCE_EVIDENCE_TYPES))
        fixtures = load_json(ROOT / "docs/model-parity-android-fixtures.json")["fixtures"]
        by_id = {entry["id"]: entry for entry in evidence}
        gate = android.AndroidGate(ROOT)
        cited = {
            oracle["path"]
            for entry in list(ledger["sources"]) + evidence
            for oracle in entry["oracle"]
            if oracle["kind"] == "fixture"
        }
        for record in fixtures:
            entry = by_id.get(record["id"])
            self.assertIsNotNone(entry, record["id"])
            legacy = record["provenance"]["legacySource"]
            self.assertEqual(
                (entry["path"], entry["revision"], entry["symbol"]),
                (legacy["path"], legacy["revision"], legacy["symbol"]),
                record["id"],
            )
            if record["provenance"]["kind"] == "reconstruction":
                self.assertEqual("reconstruction", entry["sourceType"], record["id"])
            else:
                self.assertIn(
                    entry["sourceType"],
                    ("legacy_reference", "sanitized_capture"),
                    record["id"],
                )
        fixture_ids = {record["id"] for record in fixtures}
        for entry in evidence:
            with self.subTest(evidence=entry.get("id")):
                self.assertEqual(contract.PROVENANCE_EVIDENCE_FIELDS, set(entry))
                self.assertRegex(entry["revision"], FULL_SHA)
                self.assertTrue(entry["path"].startswith(HISTORICAL_PREFIX))
                self.assertTrue(entry["symbol"].strip())
                self.assertTrue(entry["transformations"])
                self.assertTrue(all(item.strip() for item in entry["transformations"]))
                self.assertTrue(entry["origin"].strip())
                self.assertTrue(entry["authorship"].strip())
                self.assertTrue(entry["masking"].strip())
                kinds = [oracle["kind"] for oracle in entry["oracle"]]
                self.assertIn("test", kinds)
                self.assertTrue({"fixture", "doc"} & set(kinds))
                for oracle in entry["oracle"]:
                    if oracle["kind"] == "test":
                        self.assertIsNone(
                            gate._resolve_test(oracle["path"], oracle["symbol"])
                        )
                    elif oracle["kind"] == "fixture":
                        self.assertIn(oracle["path"], contract.ORACLE_FIXTURE_PATHS)
                        actual = contract.oracle_sha256(ROOT, oracle["path"])
                        self.assertEqual(actual, oracle["sha256"])
                    elif oracle["kind"] == "doc":
                        self.assertIn(oracle["path"], contract.ORACLE_DOC_PATHS)
                        text = (ROOT / oracle["path"]).read_text(encoding="utf-8")
                        self.assertIn(oracle["anchor"], text)
                context = (entry["origin"] + " " + entry["masking"]).lower()
                if entry["sourceType"] == "sanitized_capture":
                    self.assertTrue(
                        any(token in context for token in ("issue", "captured", "masked"))
                    )
                elif entry["sourceType"] == "synthetic_reply":
                    self.assertRegex(
                        context, r"synthetic[^.]{0,60}(placeholder|peer|reply)"
                    )
                elif entry["sourceType"] == "reconstruction":
                    self.assertTrue(
                        any(
                            token in context
                            for token in (
                                "reconstruct",
                                "derived",
                                "rebuilt",
                                "modified",
                                "edited",
                                "set to",
                                "body[",
                            )
                        )
                    )
                else:
                    self.assertTrue(
                        any(
                            token in context
                            for token in (
                                "legacy",
                                "reference",
                                "copied",
                                "device-faker",
                                "faker",
                            )
                        )
                    )
                if entry["id"] not in fixture_ids:
                    self.assertTrue(entry["id"].startswith("oracle:"))
                    oracle_path = entry["id"][len("oracle:"):]
                    self.assertIn(oracle_path, contract.ORACLE_FIXTURE_PATHS)
                    self.assertIn(oracle_path, cited)


class ProvenanceMutationTest(ProvenanceCase):
    def setUp(self):
        self.ledger = copy.deepcopy(ledger_data())

    def first_oracle(self, data, kind):
        for entry in list(data["sources"]) + list(data["evidence"]):
            for oracle in entry["oracle"]:
                if oracle["kind"] == kind:
                    return oracle
        self.fail(f"no oracle of kind {kind}")

    def evidence_of_type(self, data, source_type):
        for entry in data["evidence"]:
            if entry["sourceType"] == source_type:
                return entry
        self.fail(f"no evidence with sourceType {source_type}")

    def test_rejects_corrupted_revision_path_and_symbol(self):
        data = copy.deepcopy(self.ledger)
        data["sources"][0]["revision"] = "0" * 40
        self.assert_error(
            contract.validate_provenance_data(data, ROOT),
            "undeclared historical revision",
        )
        data = copy.deepcopy(self.ledger)
        data["sources"][0]["revision"] = "abc123"
        self.assert_error(
            contract.validate_provenance_data(data, ROOT),
            "full 40-character lowercase commit SHA",
        )
        for path in (
            "lib/src/devices/../escape.rs",
            "https://example.com/source.rs",
            "docs/model-parity-1.2.json",
        ):
            data = copy.deepcopy(self.ledger)
            data["sources"][0]["path"] = path
            self.assert_error(
                contract.validate_provenance_data(data, ROOT),
                "path must be repository-relative under lib/src/devices/",
            )
        data = copy.deepcopy(self.ledger)
        data["sources"][0]["symbol"] = "NotARecordedSymbol"
        self.assert_error(
            contract.validate_provenance_data(data, ROOT),
            "symbol must name one of the recorded symbols",
        )
        data = copy.deepcopy(self.ledger)
        data["sources"][0]["symbols"] = []
        self.assert_error(
            contract.validate_provenance_data(data, ROOT),
            "symbols must be a non-empty list",
        )

    def test_rejects_corrupted_symbol_evidence(self):
        data = copy.deepcopy(self.ledger)
        item = data["sources"][0]["symbolEvidence"][0]
        item["excerpt"] = item["excerpt"] + " trailing"
        self.assert_error(
            contract.validate_provenance_data(data, ROOT),
            "excerpt sha256 mismatch",
        )
        data = copy.deepcopy(self.ledger)
        item = data["sources"][0]["symbolEvidence"][0]
        item["excerpt"] = "unrelated line"
        self.assert_error(
            contract.validate_provenance_data(data, ROOT),
            "excerpt does not contain symbol",
        )
        data = copy.deepcopy(self.ledger)
        data["sources"][0]["symbolEvidence"][0]["sha256"] = "0" * 64
        self.assert_error(
            contract.validate_provenance_data(data, ROOT),
            "excerpt sha256 mismatch",
        )
        data = copy.deepcopy(self.ledger)
        data["sources"][0]["symbolEvidence"].pop()
        self.assert_error(
            contract.validate_provenance_data(data, ROOT),
            "symbolEvidence must cover every recorded symbol exactly once",
        )

    def test_peer_page_oracles_require_their_own_source_and_synthetic_reply(self):
        ids = (
            "oracle:core/data/a3035-a3040-peers-reference.json",
            "oracle:core/data/a3954-peers-reference.json",
        )
        for field, value in (
            ("revision", "0" * 40),
            ("path", "lib/src/devices/soundcore/a3954.rs"),
            ("symbol", "dual_connections_disconnect"),
            ("sourceType", "legacy_reference"),
            ("oracle", None),
        ):
            with self.subTest(field=field):
                data = copy.deepcopy(self.ledger)
                for entry in data["evidence"]:
                    if entry["id"] not in ids:
                        continue
                    if field == "oracle":
                        entry["oracle"] = [
                            item for item in entry["oracle"]
                            if item.get("path") != entry["id"].removeprefix("oracle:")
                        ]
                    else:
                        entry[field] = value
                errors = contract.validate_provenance_data(data, ROOT)
                for evidence_id in ids:
                    self.assert_error(errors, f"evidence {evidence_id!r}.{field}")

    def test_rejects_missing_peer_page_evidence(self):
        data = self.ledger
        missing = "oracle:core/data/a3954-peers-reference.json"
        data["evidence"] = [item for item in data["evidence"] if item["id"] != missing]
        self.assert_error(
            contract.validate_provenance_data(data, ROOT), f"missing evidence {missing!r}"
        )

    def test_rejects_corrupted_oracles_and_self_confirming_references(self):
        data = copy.deepcopy(self.ledger)
        oracle = self.first_oracle(data, "fixture")
        oracle["sha256"] = (
            ("0" if oracle["sha256"][0] != "0" else "1") + oracle["sha256"][1:]
        )
        self.assert_error(
            contract.validate_provenance_data(data, ROOT), "sha256 mismatch"
        )
        data = copy.deepcopy(self.ledger)
        self.first_oracle(data, "fixture")["path"] = "https://example.com/oracle.json"
        self.assert_error(
            contract.validate_provenance_data(data, ROOT),
            "must name a pinned independent fixture",
        )
        data = copy.deepcopy(self.ledger)
        data["sources"][0]["oracle"] = []
        self.assert_error(
            contract.validate_provenance_data(data, ROOT),
            "oracle must be a non-empty list",
        )
        data = copy.deepcopy(self.ledger)
        data["sources"][0]["oracle"] = [
            oracle
            for oracle in data["sources"][0]["oracle"]
            if oracle["kind"] == "test"
        ]
        self.assert_error(
            contract.validate_provenance_data(data, ROOT),
            "oracle needs an independent fixture or doc reference",
        )
        data = copy.deepcopy(self.ledger)
        data["sources"][0]["oracle"] = [
            oracle
            for oracle in data["sources"][0]["oracle"]
            if oracle["kind"] != "test"
        ]
        self.assert_error(
            contract.validate_provenance_data(data, ROOT),
            "oracle needs a live test reference",
        )
        data = copy.deepcopy(self.ledger)
        oracle = self.first_oracle(data, "test")
        oracle["path"] = "scripts/tests/test_model_parity_provenance.py"
        self.assert_error(
            contract.validate_provenance_data(data, ROOT),
            "test oracle path must name a repository test source",
        )
        data = copy.deepcopy(self.ledger)
        oracle = self.first_oracle(data, "test")
        oracle["symbol"] = "test_declaration_that_does_not_exist"
        self.assert_error(
            contract.validate_provenance_data(data, ROOT), "is not a declared"
        )
        data = copy.deepcopy(self.ledger)
        oracle = self.first_oracle(data, "test")
        oracle["path"] = "core/crates/nonexistent/tests/missing.rs"
        self.assert_error(
            contract.validate_provenance_data(data, ROOT), "does not exist"
        )
        data = copy.deepcopy(self.ledger)
        oracle = self.first_oracle(data, "doc")
        oracle["path"] = "docs/model-parity-provenance.json"
        self.assert_error(
            contract.validate_provenance_data(data, ROOT), "must be one of"
        )
        data = copy.deepcopy(self.ledger)
        oracle = self.first_oracle(data, "doc")
        oracle["anchor"] = "anchor-that-does-not-exist-xyz"
        self.assertTrue(contract.validate_provenance_data(data, ROOT))

    def test_rejects_evidence_relabeling_loss_and_orphans(self):
        data = copy.deepcopy(self.ledger)
        entry = self.evidence_of_type(data, "sanitized_capture")
        entry["sourceType"] = "synthetic_reply"
        self.assert_error(
            contract.validate_provenance_data(data, ROOT),
            "synthetic_reply origin must identify",
        )
        data = copy.deepcopy(self.ledger)
        entry = self.evidence_of_type(data, "reconstruction")
        entry["sourceType"] = "legacy_reference"
        self.assert_error(
            contract.validate_provenance_data(data, ROOT),
            "must use sourceType 'reconstruction'",
        )
        data = copy.deepcopy(self.ledger)
        entry = self.evidence_of_type(data, "reconstruction")
        entry["sourceType"] = "imagined_type"
        self.assert_error(
            contract.validate_provenance_data(data, ROOT),
            "sourceType must be one of",
        )
        data = copy.deepcopy(self.ledger)
        entry = next(item for item in data["evidence"] if not item["id"].startswith("oracle:"))
        data["evidence"].remove(entry)
        self.assert_error(
            contract.validate_provenance_data(data, ROOT),
            "has no provenance evidence entry",
        )
        data = copy.deepcopy(self.ledger)
        entry = next(item for item in data["evidence"] if not item["id"].startswith("oracle:"))
        entry["symbol"] = entry["symbol"] + "Tampered"
        self.assert_error(
            contract.validate_provenance_data(data, ROOT),
            "must match fixture provenance.legacySource.symbol",
        )
        data = copy.deepcopy(self.ledger)
        data["evidence"].append(copy.deepcopy(data["evidence"][0]))
        self.assert_error(
            contract.validate_provenance_data(data, ROOT), "duplicate evidence id"
        )
        data = copy.deepcopy(self.ledger)
        entry = next(item for item in data["evidence"] if item["id"].startswith("oracle:"))
        entry["id"] = "oracle:core/data/not-a-pinned-oracle.json"
        self.assert_error(
            contract.validate_provenance_data(data, ROOT),
            "not linked to a fixture record or a pinned oracle",
        )

    def test_rejects_missing_fields_wrong_source_type_and_duplicate_sources(self):
        data = copy.deepcopy(self.ledger)
        del data["sources"][0]["authorship"]
        self.assert_error(
            contract.validate_provenance_data(data, ROOT),
            "is missing field(s) ['authorship']",
        )
        data = copy.deepcopy(self.ledger)
        data["sources"][0]["code"] = "pub fn legacy_snippet() {}"
        self.assert_error(
            contract.validate_provenance_data(data, ROOT),
            "has unexpected field(s) ['code']",
        )
        data = copy.deepcopy(self.ledger)
        data["sources"][0]["sourceType"] = "legacy_reference"
        self.assert_error(
            contract.validate_provenance_data(data, ROOT),
            "sourceType must be legacy_source",
        )
        data = copy.deepcopy(self.ledger)
        data["sources"].append(copy.deepcopy(data["sources"][0]))
        self.assert_error(
            contract.validate_provenance_data(data, ROOT), "duplicate source entry"
        )
        data = copy.deepcopy(self.ledger)
        data["evidence"][0]["sourceType"] = "imagined_type"
        self.assert_error(
            contract.validate_provenance_data(data, ROOT),
            "sourceType must be one of",
        )
        data = copy.deepcopy(self.ledger)
        del data["evidence"][0]["origin"]
        self.assert_error(
            contract.validate_provenance_data(data, ROOT),
            "is missing field(s) ['origin']",
        )
        data = copy.deepcopy(self.ledger)
        data["legacyRevision"] = "short"
        self.assert_error(
            contract.validate_provenance_data(data, ROOT),
            "legacyRevision must be a full 40-character lowercase commit SHA",
        )
        data = copy.deepcopy(self.ledger)
        data["schemaVersion"] = 2
        self.assert_error(
            contract.validate_provenance_data(data, ROOT),
            "schemaVersion must be 1",
        )

    def test_rejects_uncovered_and_orphan_source_entries(self):
        summary, inventory_errors = contract.historical_reference_inventory(ROOT)
        self.assertEqual([], inventory_errors)
        target_path = summary["union"][0]
        data = copy.deepcopy(self.ledger)
        data["sources"] = [
            entry for entry in data["sources"] if entry["path"] != target_path
        ]
        self.assertLess(len(data["sources"]), len(self.ledger["sources"]))
        errors = contract.validate_provenance_data(data, ROOT)
        self.assert_error(errors, "is not covered by docs/model-parity-provenance.json")
        data = copy.deepcopy(self.ledger)
        orphan = copy.deepcopy(data["sources"][0])
        orphan["path"] = "lib/src/devices/legacy/orphan_not_referenced.rs"
        orphan["revision"] = data["legacyRevision"]
        data["sources"].append(orphan)
        self.assert_error(
            contract.validate_provenance_data(data, ROOT),
            "is not referenced by any consumer",
        )


class IsolatedTreeProvenanceTest(ProvenanceCase):
    @classmethod
    def setUpClass(cls):
        cls._temp = tempfile.TemporaryDirectory()
        cls.base_root = build_isolated_root(cls._temp.name)

    @classmethod
    def tearDownClass(cls):
        cls._temp.cleanup()

    def isolated_copy(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        root = Path(directory.name) / "tree"
        shutil.copytree(self.base_root, root)
        return root

    def test_isolated_fixture_without_old_tree_passes_locally(self):
        root = self.isolated_copy()
        self.assertFalse((root / "lib" / "src").exists())
        self.assertFalse((root / "lib" / "src" / "devices").exists())
        self.assertEqual([], contract.validate_provenance(root))
        self.assertEqual([], contract.check_historical_references(root))
        self.assertEqual([], contract.validate_fixture_registry(root))
        matrix = load_json(root / "docs/model-parity-1.2.json")
        ledger = ledger_data(root)
        recorded = max(ledger["sources"], key=lambda item: len(item["symbols"]))
        entry = contract.lookup_historical_source(
            root, recorded["path"], revision=recorded["revision"]
        )
        self.assertEqual(recorded, entry)
        self.assertEqual(
            {model["code"] for model in matrix["models"]},
            models_from_symbols(entry["symbols"]),
        )
        self.assertIsNone(
            contract.resolve_historical_source(
                root,
                "lib/src/devices/device_model.rs",
                "SoundcoreA3004",
                matrix["legacyRevision"],
            )
        )
        gate = android.AndroidGate(root)
        android_doc = load_json(root / "docs/model-parity-android.json")
        legacy_references = {
            reference
            for model in android_doc["models"]
            for row in model.get("rows", [])
            for reference in row.get("legacy", [])
            if isinstance(reference, str)
            and reference.startswith("source:lib/src/devices/")
        }
        self.assertTrue(legacy_references)
        for reference in sorted(legacy_references):
            with self.subTest(reference=reference):
                self.assertIsNone(gate._resolve_baseline_reference(reference))
                self.assertIn("does not exist", gate._resolve_reference(reference))

    def test_android_baseline_resolves_removed_and_rewritten_sources_in_an_archive(self):
        root = self.isolated_copy()
        self.assertFalse((root / ".git").exists())
        gate = android.AndroidGate(root)
        call_sites = {site["id"]: site["ref"] for site in gate.data["callSites"]}
        deleted = call_sites["device-settings-read"]
        rewritten = call_sites["notification-action"]
        for reference in (deleted, rewritten):
            self.assertIsNone(gate._resolve_baseline_reference(reference))
            self.assertIn("does not exist", gate._resolve_reference(reference))

        rewritten_path, _ = contract.historical_android_source_reference(rewritten)
        target = root / rewritten_path
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text("class DeviceService { fun newFunction() {} }\n", encoding="utf-8")
        self.assertIsNone(gate._resolve_baseline_reference(rewritten))
        self.assertIn("does not contain 'ACTION_QUICK_PRESET'", gate._resolve_reference(rewritten))

    def test_android_baseline_rejects_an_unrecorded_anchor_even_if_the_live_file_has_it(self):
        root = self.isolated_copy()
        gate = android.AndroidGate(root)
        reference = next(site["ref"] for site in gate.data["callSites"] if site["id"] == "notification-action")
        path, anchor = contract.historical_android_source_reference(reference)
        target = root / path
        target.parent.mkdir(parents=True, exist_ok=True)
        fake_anchor = anchor[:-1]
        target.write_text(f"private const val {fake_anchor} = 1\n", encoding="utf-8")
        partial = f"source:{path}::{fake_anchor}"

        self.assertIsNone(gate._resolve_reference(partial))
        self.assertIn("not covered", gate._resolve_baseline_reference(partial))
        self.assertIn("not covered", gate._resolve_baseline_reference(f"source:{path}"))

    def test_android_baseline_resolves_retired_rust_api_without_git(self):
        root = self.isolated_copy()
        self.assertFalse((root / ".git").exists())
        gate = android.AndroidGate(root)
        paths = {
            "lib/src/api/device.rs",
            "lib/src/api/quick_presets.rs",
            "lib/src/api/session.rs",
        }
        archive = ledger_data(root)["androidSources"]
        retired_api = {
            "revision": archive["revision"],
            "files": {path: archive["files"][path] for path in paths},
        }
        canonical = json.dumps(
            retired_api, sort_keys=True, separators=(",", ":"), ensure_ascii=False
        ).encode("utf-8")
        # Nine entries checked against git show at sourceRevision 6ffbed9c3f25.
        self.assertEqual(
            hashlib.sha256(canonical).hexdigest(),
            "0fd736373d2dcc9e60441cffb3e229ed180743f15c457d2101cb656ed4b84978",
        )
        sources = {
            (path, reference)
            for reference in walk_strings(gate.data)
            if reference.startswith("source:")
            and (path := reference.removeprefix("source:").split("::")[0]) in paths
        }
        self.assertEqual(paths, {path for path, _ in sources})
        for path, reference in sorted(sources):
            with self.subTest(reference=reference):
                self.assertFalse((root / path).exists())
                self.assertIsNone(gate._resolve_baseline_reference(reference))
                self.assertIn("does not exist", gate._resolve_reference(reference))

    def test_retired_rust_api_archive_requires_an_exact_anchor_and_intact_excerpt(self):
        root = self.isolated_copy()
        path = "lib/src/api/device.rs"
        anchor = "settings_by_category"
        reference = f"source:{path}::{anchor}"
        gate = android.AndroidGate(root)
        ledger = ledger_data(root)
        archive = ledger["androidSources"]
        anchors = archive["files"][path]
        entry = anchors[anchor]
        partial_anchor = anchor[:-1]
        partial_reference = f"source:{path}::{partial_anchor}"
        anchors[partial_anchor] = {
            "excerpt": entry["excerpt"],
            "sha256": contract.android_excerpt_sha256(
                archive["revision"], path, partial_anchor, entry["excerpt"]
            ),
        }
        unknown_path = "lib/src/api/unlisted.rs"
        archive["files"][unknown_path] = {anchor: dict(entry)}
        entry["excerpt"] += " /* modified */"
        write_json(root / LEDGER_RELATIVE, ledger)
        errors = gate.validate()
        self.assert_error(errors, "historical source digest mismatch")
        self.assert_error(errors, "must name the exact historical Rust function")
        self.assert_error(errors, f"invalid historical source path '{unknown_path}'")
        self.assertIn("not covered", gate._resolve_baseline_reference(reference))
        self.assertIn("not covered", gate._resolve_baseline_reference(partial_reference))
        self.assertIn(
            "does not exist",
            gate._resolve_baseline_reference(f"source:{unknown_path}::{anchor}"),
        )

    def test_retired_rust_api_archive_does_not_hide_a_broken_live_citation(self):
        root = self.isolated_copy()
        path = "lib/src/api/session.rs"
        target = root / path
        target.parent.mkdir(parents=True)
        target.write_text("pub async fn unrelated() {}\n", encoding="utf-8")
        gate = android.AndroidGate(root)
        self.assertIn(
            "does not contain 'pub async fn pair'",
            gate._resolve_baseline_reference(f"source:{path}::pub async fn pair"),
        )

    def test_android_source_archive_rejects_mismatched_revision_and_modified_excerpt(self):
        root = self.isolated_copy()
        data = ledger_data(root)
        archive = data["androidSources"]
        path = next(iter(archive["files"]))
        anchor = next(iter(archive["files"][path]))
        gate = android.AndroidGate(root)
        reference = f"source:{path}::{anchor}"

        archive["revision"] = "0" * 40
        write_json(root / LEDGER_RELATIVE, data)
        self.assert_error(gate.validate(), "androidSources revision must equal the full Android sourceRevision")
        self.assertIn("not covered", gate._resolve_baseline_reference(reference))

        archive["revision"] = gate.data["sourceRevision"]
        archive["files"][path][anchor]["excerpt"] += " /* modified */"
        write_json(root / LEDGER_RELATIVE, data)
        self.assert_error(gate.validate(), "historical source digest mismatch")
        self.assertIn("not covered", gate._resolve_baseline_reference(reference))

    def test_android_source_archive_rejects_a_removed_attestation(self):
        root = self.isolated_copy()
        gate = android.AndroidGate(root)
        reference = next(site["ref"] for site in gate.data["callSites"] if site["id"] == "notification-action")
        path, anchor = contract.historical_android_source_reference(reference)
        ledger = ledger_data(root)
        del ledger["androidSources"]["files"][path][anchor]
        write_json(root / LEDGER_RELATIVE, ledger)

        self.assert_error(gate.validate(), f"historical Android source {path}::{anchor}@")
        self.assert_error(contract.validate_provenance(root), f"does not cover the historical reference {path}::{anchor}")

    def test_isolated_missing_ledger_fails_instead_of_accepting_absence(self):
        root = self.isolated_copy()
        revision = ledger_data(self.base_root)["legacyRevision"]
        (root / LEDGER_RELATIVE).unlink()
        errors = contract.validate_provenance(root)
        self.assert_error(errors, "cannot read")
        historical = contract.check_historical_references(root)
        self.assert_error(historical, "cannot read")
        fixture_errors = contract.validate_fixture_registry(root)
        self.assertTrue(fixture_errors)
        self.assert_error(fixture_errors, "cannot read")
        error = contract.resolve_historical_source(
            root, "lib/src/devices/device_model.rs", None, revision
        )
        self.assertIsNotNone(error)
        self.assertIn("provenance ledger is invalid", error)

    def test_isolated_missing_live_test_declaration_is_rejected(self):
        root = self.isolated_copy()
        ledger = ledger_data(root)
        oracle = next(
            oracle
            for entry in ledger["sources"]
            for oracle in entry["oracle"]
            if oracle["kind"] == "test"
        )
        path = root / oracle["path"]
        original = path.read_text(encoding="utf-8")
        self.assertIn(oracle["symbol"], original)
        path.write_text(
            original.replace(oracle["symbol"], oracle["symbol"] + "_renamed"),
            encoding="utf-8",
        )
        self.assert_error(contract.validate_provenance(root), "is not a declared")
        fixture = load_json(
            root / "docs/model-parity-android-fixtures.json"
        )["fixtures"][0]
        reference = fixture["test"]
        self.assertTrue(reference.startswith("test:"))
        test_path, _, symbol = reference[len("test:"):].partition("::")
        test_file = root / test_path
        test_original = test_file.read_text(encoding="utf-8")
        self.assertIn(symbol, test_original)
        test_file.write_text(
            test_original.replace(symbol, symbol + "_renamed"), encoding="utf-8"
        )
        fixture_errors = contract.validate_fixture_registry(root)
        self.assertTrue(fixture_errors)
        self.assert_error(fixture_errors, "is not a declared")

    def test_isolated_missing_or_corrupted_oracle_file_is_rejected(self):
        root = self.isolated_copy()
        ledger = ledger_data(root)
        oracle = next(
            oracle
            for entry in ledger["sources"]
            for oracle in entry["oracle"]
            if oracle["kind"] == "fixture"
        )
        target = root / oracle["path"]
        original = target.read_bytes()
        target.unlink()
        self.assert_error(contract.validate_provenance(root), "does not exist")
        target.write_bytes(original + b"\n")
        self.assert_error(contract.validate_provenance(root), "sha256 mismatch")

    def test_isolated_live_file_without_symbol_is_not_bypassed_by_ledger(self):
        root = self.isolated_copy()
        self.assertFalse((root / "lib" / "src").exists())
        legacy_file = root / "lib" / "src" / "devices" / "device_model.rs"
        legacy_file.parent.mkdir(parents=True)
        legacy_file.write_text(
            "// placeholder without the recorded historical symbols\n",
            encoding="utf-8",
        )
        errors = contract.check_historical_references(root)
        self.assertTrue(errors)
        self.assertTrue(
            any(
                "live historical source lib/src/devices/device_model.rs" in error
                and "does not contain" in error
                for error in errors
            ),
            errors[:5],
        )

    def test_isolated_new_consumer_reference_is_reported_and_inventory_is_derived(self):
        root = self.isolated_copy()
        matrix_path = root / "docs" / "model-parity-1.2.json"
        matrix = load_json(matrix_path)
        matrix["provenanceProbe"] = "source:lib/src/devices/legacy/orphan_probe.rs"
        write_json(matrix_path, matrix)
        summary, errors = contract.historical_reference_inventory(root)
        self.assertEqual([], errors)
        self.assertIn("lib/src/devices/legacy/orphan_probe.rs", summary["union"])
        errors = contract.validate_provenance(root)
        self.assert_error(
            errors,
            "matrix: historical reference lib/src/devices/legacy/orphan_probe.rs",
        )
        self.assert_error(
            errors, "is not covered by docs/model-parity-provenance.json"
        )
        self.assertTrue(contract.check_historical_references(root))

    def test_isolated_removed_source_entry_breaks_android_and_fixture_resolution(self):
        root = self.isolated_copy()
        ledger_path = root / LEDGER_RELATIVE
        ledger = load_json(ledger_path)
        android_doc = load_json(root / "docs/model-parity-android.json")
        reference = next(
            reference
            for model in android_doc["models"]
            for row in model["rows"]
            for reference in row.get("legacy", [])
            if isinstance(reference, str)
            and reference.startswith("source:lib/src/devices/")
        )
        path_text = reference[len("source:"):].split("::", 1)[0]
        ledger["sources"] = [
            entry for entry in ledger["sources"] if entry["path"] != path_text
        ]
        write_json(ledger_path, ledger)
        errors = contract.validate_provenance(root)
        self.assert_error(
            errors, "is not covered by docs/model-parity-provenance.json"
        )
        gate = android.AndroidGate(root)
        error = gate._resolve_baseline_reference(reference)
        self.assertIsNotNone(error)
        self.assertIn("does not exist", error)
        self.assertIn("not covered", error)
        self.assertIn("does not exist", gate._resolve_reference(reference))

    def test_isolated_fixture_legacy_source_requires_ledger_entry(self):
        root = self.isolated_copy()
        fixtures = load_json(
            root / "docs/model-parity-android-fixtures.json"
        )["fixtures"]
        legacy = fixtures[0]["provenance"]["legacySource"]
        ledger_path = root / LEDGER_RELATIVE
        ledger = load_json(ledger_path)
        ledger["sources"] = [
            entry
            for entry in ledger["sources"]
            if not (
                entry["path"] == legacy["path"]
                and entry["revision"] == legacy["revision"]
            )
        ]
        write_json(ledger_path, ledger)
        errors = contract.validate_fixture_registry(root)
        self.assert_error(errors, "provenance.legacySource")
        self.assert_error(errors, "not covered")


if __name__ == "__main__":
    unittest.main()
