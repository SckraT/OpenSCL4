"""Tests for the legacy boundary check (scripts/legacy_boundary_check.py).

The check is a fail-closed architectural gate: modular client paths must not
gain new dependencies on the legacy session, device, driver, connection backend
or desktop controller. Existing dependencies live in an explicit, narrow,
hand-maintained allowlist. These tests pin the negative examples (new legacy
session, driver and controller calls), the positive examples (shared storage,
independent device model, reading the 1.x format), indirect references
(renames and re-exports), the narrowness of the allowlist, and the CI entry
point in lint.yml.
"""

import importlib.util
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "scripts/legacy_boundary_check.py"
ALLOWLIST = ROOT / "scripts/legacy_boundary_allowlist.json"


def load_module():
    spec = importlib.util.spec_from_file_location("legacy_boundary_check", SCRIPT)
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


def write(root: Path, relative: str, text: str) -> None:
    path = root / relative
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8", newline="\n")


def write_allowlist(root: Path, exceptions) -> None:
    write(
        root,
        "scripts/legacy_boundary_allowlist.json",
        json.dumps({"schema": 1, "exceptions": exceptions}, indent=2),
    )


class Fixture(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.root = Path(self.temp.name)
        write_allowlist(self.root, [])
        self.check = load_module()

    def tearDown(self):
        self.temp.cleanup()

    def violations(self, relative: str, text: str):
        write(self.root, relative, text)
        return self.check.check(self.root).violations

    def assert_violation(self, violations, relative, line, target):
        self.assertTrue(violations, "expected a boundary violation")
        matches = [
            v
            for v in violations
            if v.path == relative and v.line == line and v.target == target
        ]
        self.assertTrue(
            matches,
            f"expected {relative}:{line} -> {target}, got {[str(v) for v in violations]}",
        )
        message = matches[0].message()
        self.assertIn(f"{relative}:{line}", message)
        self.assertIn(target, message)


class NegativeExamples(Fixture):
    def test_new_legacy_session_import_from_desktop_pilot_fails(self):
        relative = "desktop/src/pilot/app_catalog.rs"
        violations = self.violations(
            relative,
            "use openscq30_lib::OpenSCQ30Session;\n"
            "fn open() { let _ = OpenSCQ30Session::new(\"db\".into()); }\n",
        )
        self.assert_violation(violations, relative, 1, "OpenSCQ30Session")
        self.assert_violation(violations, relative, 2, "OpenSCQ30Session")

    def test_new_legacy_session_direct_path_from_cli_fails(self):
        relative = "cli/src/cli/device.rs"
        violations = self.violations(
            relative,
            "async fn open() {\n"
            "    let _ = openscq30_lib::OpenSCQ30Session::new(\"db\".into()).await;\n"
            "}\n",
        )
        self.assert_violation(violations, relative, 2, "OpenSCQ30Session")

    def test_renamed_legacy_session_is_resolved(self):
        relative = "android/src/modular/service.rs"
        violations = self.violations(
            relative,
            "use openscq30_lib::OpenSCQ30Session as FormerSession;\n"
            "fn open() { let _ = FormerSession::new(\"db\".into()); }\n",
        )
        self.assert_violation(violations, relative, 1, "OpenSCQ30Session")
        self.assert_violation(violations, relative, 2, "OpenSCQ30Session")

    def test_reexported_legacy_session_is_detected(self):
        relative = "desktop/src/pilot/exports.rs"
        violations = self.violations(
            relative,
            "pub use openscq30_lib::OpenSCQ30Session as ExportedSession;\n",
        )
        self.assert_violation(violations, relative, 1, "OpenSCQ30Session")

    def test_new_legacy_driver_module_import_from_shared_library_fails(self):
        relative = "lib/src/client/catalog/helpers.rs"
        violations = self.violations(
            relative,
            "use crate::devices::soundcore::a3954;\n",
        )
        self.assert_violation(violations, relative, 1, "crate::devices")

    def test_new_legacy_driver_factory_call_fails(self):
        relative = "cli/src/cli/device.rs"
        violations = self.violations(
            relative,
            "use openscq30_lib::DeviceModel;\n"
            "fn build(model: DeviceModel) { let _ = model.device_registry; }\n",
        )
        self.assert_violation(violations, relative, 2, "device_registry")

    def test_new_legacy_device_trait_import_fails(self):
        relative = "android/src/modular/service.rs"
        violations = self.violations(
            relative,
            "use openscq30_lib::api::device::OpenSCQ30Device;\n",
        )
        self.assert_violation(violations, relative, 1, "OpenSCQ30Device")

    def test_new_legacy_controller_call_from_desktop_pilot_fails(self):
        relative = "desktop/src/pilot/devices.rs"
        violations = self.violations(
            relative,
            "fn go() { let _ = crate::controller::DeviceSnapshot; }\n"
            "use crate::controller::Command;\n",
        )
        self.assert_violation(violations, relative, 1, "controller::DeviceSnapshot")
        self.assert_violation(violations, relative, 2, "controller::Command")

    def test_renamed_controller_module_is_resolved(self):
        relative = "desktop/src/pilot/lifecycle.rs"
        violations = self.violations(
            relative,
            "use crate::controller as old_controller;\n"
            "fn go() { let _ = old_controller::Command::Connect; }\n",
        )
        self.assert_violation(violations, relative, 1, "controller")
        self.assert_violation(violations, relative, 2, "controller::Command")

    def test_grouped_controller_module_import_is_resolved(self):
        relative = "desktop/src/pilot/banner.rs"
        violations = self.violations(
            relative,
            "use crate::{AppWindow, controller};\n"
            "fn go() { let _ = controller::failure; }\n",
        )
        self.assert_violation(violations, relative, 1, "controller")
        self.assert_violation(violations, relative, 2, "controller::failure")

    def test_new_legacy_connection_backend_from_transport_path_fails(self):
        relative = "transports/mock/src/lib.rs"
        violations = self.violations(
            relative,
            "use openscq30_lib::ConnectionBackends;\n",
        )
        self.assert_violation(violations, relative, 1, "ConnectionBackends")

    def test_libcosmic_in_a_protected_crate_manifest_fails(self):
        violations = self.violations(
            "desktop/Cargo.toml",
            "[dependencies]\nlibcosmic = { workspace = true }\n",
        )
        self.assert_violation(violations, "desktop/Cargo.toml", 2, "libcosmic")


class PositiveExamples(Fixture):
    def test_shared_storage_is_allowed(self):
        violations = self.violations(
            "desktop/src/pilot/migration.rs",
            "use openscq30_lib::storage::{\n"
            "    PairedDevice, ProfileMergeOutcome, merge_legacy_profiles, stored_model_code,\n"
            "};\n"
            "fn migration(path: &std::path::Path) { let _ = merge_legacy_profiles(path, path); }\n",
        )
        self.assertEqual([], violations)

    def test_independent_device_model_is_allowed(self):
        violations = self.violations(
            "cli/src/cli/list_models.rs",
            "use openscq30_lib::DeviceModel;\n"
            "use openscl4_models::{ModelDriver, registry};\n"
            "enum LocalDeviceModel { One }\n"
            "fn code(model: DeviceModel) -> &'static str { model.into() }\n"
            "fn driver() -> Option<ModelDriver> { registry::by_code(\"A3954\") }\n",
        )
        self.assertEqual([], violations)

    def test_reading_the_1x_format_is_allowed(self):
        violations = self.violations(
            "android/src/modular/profiles.rs",
            "use openscq30_lib::storage::{ProfileMergeOutcome, merge_legacy_profiles};\n"
            "use rusqlite::Connection;\n"
            "fn read_legacy(connection: &Connection) {\n"
            "    let _ = connection.path();\n"
            "}\n"
            "fn migrate(source: &std::path::Path, dest: &std::path::Path) {\n"
            "    let _ = merge_legacy_profiles(source, dest);\n"
            "}\n",
        )
        self.assertEqual([], violations)

    def test_legacy_names_in_comments_and_strings_are_ignored(self):
        violations = self.violations(
            "desktop/src/pilot/notes.rs",
            "// use openscq30_lib::OpenSCQ30Session; crate::controller::Command\n"
            "/* crate::devices::soundcore */\n"
            "fn text() -> &'static str { \"OpenSCQ30Session controller::failure\" }\n",
        )
        self.assertEqual([], violations)

    def test_legacy_package_manifests_and_legacy_clients_are_not_checked(self):
        write(self.root, "gui/Cargo.toml", "[dependencies]\nlibcosmic = { workspace = true }\n")
        write(self.root, "desktop/src/controller.rs", "use openscq30_lib::OpenSCQ30Session;\n")
        write(self.root, "lib/src/devices/mod.rs", "use crate::api::session::OpenSCQ30Session;\n")
        self.assertEqual([], self.check.check(self.root).violations)


class AllowlistRules(Fixture):
    def test_unlisted_file_is_rejected_and_listed_file_is_bounded(self):
        relative = "desktop/src/pilot/app_catalog.rs"
        write(self.root, relative, "use openscq30_lib::OpenSCQ30Session;\n")
        write_allowlist(
            self.root,
            [
                {
                    "path": relative,
                    "rule": "legacy-session",
                    "target": "OpenSCQ30Session",
                    "max": 1,
                    "category": "release-catalog",
                    "reason": "release catalog path still uses the release session",
                }
            ],
        )
        self.assertEqual([], self.check.check(self.root).violations)

    def test_new_call_in_an_already_allowed_file_fails(self):
        relative = "desktop/src/pilot/app_catalog.rs"
        write(
            self.root,
            relative,
            "use openscq30_lib::OpenSCQ30Session;\n"
            "fn open() { let _ = OpenSCQ30Session::new(\"db\".into()); }\n",
        )
        write_allowlist(
            self.root,
            [
                {
                    "path": relative,
                    "rule": "legacy-session",
                    "target": "OpenSCQ30Session",
                    "max": 1,
                    "category": "release-catalog",
                    "reason": "release catalog path still uses the release session",
                }
            ],
        )
        violations = self.check.check(self.root).violations
        self.assert_violation(violations, relative, 2, "OpenSCQ30Session")
        self.assertEqual(1, len(violations))

    def test_removing_a_legacy_dependency_does_not_fail(self):
        relative = "desktop/src/pilot/app_catalog.rs"
        write(self.root, relative, "pub fn unrelated() {}\n")
        write_allowlist(
            self.root,
            [
                {
                    "path": relative,
                    "rule": "legacy-session",
                    "target": "OpenSCQ30Session",
                    "max": 4,
                    "category": "release-catalog",
                    "reason": "release catalog path still uses the release session",
                }
            ],
        )
        result = self.check.check(self.root)
        self.assertEqual([], result.violations)
        self.assertEqual(1, len(result.unused))

    def test_different_symbol_in_an_allowed_file_fails(self):
        relative = "desktop/src/pilot/app_catalog.rs"
        write(self.root, relative, "use openscq30_lib::OpenSCQ30Device;\n")
        write_allowlist(
            self.root,
            [
                {
                    "path": relative,
                    "rule": "legacy-session",
                    "target": "OpenSCQ30Session",
                    "max": 4,
                    "category": "release-catalog",
                    "reason": "release catalog path still uses the release session",
                }
            ],
        )
        violations = self.check.check(self.root).violations
        self.assert_violation(violations, relative, 1, "OpenSCQ30Device")

    def test_allowlist_cannot_allow_a_whole_directory(self):
        write_allowlist(
            self.root,
            [
                {
                    "path": "desktop",
                    "rule": "legacy-session",
                    "target": "OpenSCQ30Session",
                    "max": 10,
                    "category": "release-catalog",
                    "reason": "too broad",
                }
            ],
        )
        with self.assertRaises(self.check.ConfigError):
            self.check.check(self.root)


class RepositoryAndCI(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.module = load_module()

    def test_repository_check_is_green(self):
        result = self.module.check(ROOT)
        self.assertEqual([], result.violations)

    def test_allowlist_is_explicit_narrow_and_explained(self):
        data = json.loads(ALLOWLIST.read_text(encoding="utf-8"))
        self.assertEqual(1, data["schema"])
        exceptions = data["exceptions"]
        self.assertTrue(exceptions)
        seen = set()
        for entry in exceptions:
            key = (entry["path"], entry["rule"], entry["target"])
            self.assertNotIn(key, seen)
            seen.add(key)
            self.assertTrue(entry["path"].startswith(self.module.PROTECTED_AREAS))
            self.assertFalse(entry["path"].endswith("/"))
            self.assertGreater(entry["max"], 0)
            self.assertTrue(entry["reason"].strip())
            self.assertTrue(entry["category"].strip())
            self.assertTrue((ROOT / entry["path"]).is_file(), entry["path"])

    def test_cli_check_is_reproducible_from_the_repository_root(self):
        completed = subprocess.run(
            [sys.executable, "-B", str(SCRIPT), "--check"],
            cwd=ROOT,
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(0, completed.returncode, completed.stdout + completed.stderr)
        self.assertIn("legacy boundary check passed", completed.stdout)

    def test_allowlist_is_never_rewritten_by_the_checker(self):
        self.assertFalse(hasattr(self.module, "write_allowlist"))
        self.assertFalse(hasattr(self.module, "update_allowlist"))
        source = SCRIPT.read_text(encoding="utf-8")
        self.assertNotIn("--update", source)
        self.assertNotIn("--write", source)

    def test_lint_workflow_runs_the_check_on_pull_requests(self):
        workflow = (ROOT / ".github/workflows/lint.yml").read_text(encoding="utf-8")
        self.assertIn("scripts/legacy_boundary_check.py --check", workflow)
        self.assertIn("pull_request:", workflow)
        self.assertNotIn("paths-ignore", workflow)


if __name__ == "__main__":
    unittest.main()
