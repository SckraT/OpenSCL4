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
import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "scripts/legacy_boundary_check.py"
ALLOWLIST = ROOT / "scripts/legacy_boundary_allowlist.json"
OPENSCL4_LIB = "openscl4_lib"
sys.path.insert(0, str(SCRIPT.parent))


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


PROTECTED_FIXTURE_FILES = {
    "core/crates/fixture/src/lib.rs": "pub fn fixture() {}\n",
    "transports/fixture/src/lib.rs": "pub fn fixture() {}\n",
    "lib/src/client/fixture.rs": "pub fn fixture() {}\n",
    "desktop/src/bindings/fixture.rs": "pub fn fixture() {}\n",
    "android/src/modular/fixture.rs": "pub fn fixture() {}\n",
    "cli/src/fixture.rs": "pub fn fixture() {}\n",
}

PROTECTED_FIXTURE_MANIFESTS = (
    "Cargo.toml",
    "lib/Cargo.toml",
    "desktop/Cargo.toml",
    "android/Cargo.toml",
    "cli/Cargo.toml",
    "core/crates/fixture/Cargo.toml",
    "transports/fixture/Cargo.toml",
)


def populate_workspace(root: Path, skip_areas=(), skip_manifests=()) -> None:
    for relative, text in PROTECTED_FIXTURE_FILES.items():
        if any(relative.startswith(area) for area in skip_areas):
            continue
        write(root, relative, text)
    for relative in PROTECTED_FIXTURE_MANIFESTS:
        if relative in skip_manifests:
            continue
        write(root, relative, "[package]\nname = \"fixture\"\nversion = \"0.0.0\"\n")


def parse_workflow_triggers(text: str) -> dict:
    triggers = {}
    in_on = False
    current = None
    for line in text.splitlines():
        if re.match(r"^on:\s*$", line):
            in_on = True
            continue
        if not in_on:
            continue
        if not line.strip() or line.lstrip().startswith("#"):
            continue
        indent = len(line) - len(line.lstrip())
        if indent == 0:
            break
        stripped = line.strip()
        if indent == 2 and stripped.endswith(":"):
            current = stripped[:-1].strip("\"'")
            triggers[current] = {}
        elif indent == 2 and ":" in stripped:
            key, value = stripped.split(":", 1)
            current = key.strip()
            triggers[current] = {}
        elif current and indent > 2 and ":" in stripped:
            key, value = stripped.split(":", 1)
            triggers[current][key.strip()] = value.strip()
    return triggers


class Fixture(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.root = Path(self.temp.name)
        write_allowlist(self.root, [])
        populate_workspace(self.root)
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
    def test_new_legacy_session_import_from_desktop_bindings_fails(self):
        relative = "desktop/src/bindings/app_catalog.rs"
        violations = self.violations(
            relative,
            "use openscl4_lib::OpenSCQ30Session;\n"
            "fn open() { let _ = OpenSCQ30Session::new(\"db\".into()); }\n",
        )
        self.assert_violation(violations, relative, 1, "OpenSCQ30Session")
        self.assert_violation(violations, relative, 2, "OpenSCQ30Session")

    def test_new_legacy_session_direct_path_from_cli_fails(self):
        relative = "cli/src/cli/device.rs"
        violations = self.violations(
            relative,
            "async fn open() {\n"
            "    let _ = openscl4_lib::OpenSCQ30Session::new(\"db\".into()).await;\n"
            "}\n",
        )
        self.assert_violation(violations, relative, 2, "OpenSCQ30Session")

    def test_legacy_session_outside_android_modular_subdirectory_is_detected(self):
        relative = "android/src/adapter.rs"
        violations = self.violations(relative, "use openscl4_lib::OpenSCQ30Session;\n")
        self.assert_violation(violations, relative, 1, "OpenSCQ30Session")

    def test_renamed_legacy_session_is_resolved(self):
        relative = "android/src/modular/service.rs"
        violations = self.violations(
            relative,
            "use openscl4_lib::OpenSCQ30Session as FormerSession;\n"
            "fn open() { let _ = FormerSession::new(\"db\".into()); }\n",
        )
        self.assert_violation(violations, relative, 1, "OpenSCQ30Session")
        self.assert_violation(violations, relative, 2, "OpenSCQ30Session")

    def test_reexported_legacy_session_is_detected(self):
        relative = "desktop/src/bindings/exports.rs"
        violations = self.violations(
            relative,
            "pub use openscl4_lib::OpenSCQ30Session as ExportedSession;\n",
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
            "use openscl4_lib::DeviceModel;\n"
            "fn build(model: &DeviceModel, backends: &B, db: Arc<Db>) {\n"
            "    let _ = model.device_registry(backends, db);\n"
            "    let _ = model.demo_device_registry(db);\n"
            "}\n"
            "fn associated() { let _ = DeviceModel::device_registry; }\n",
        )
        self.assert_violation(violations, relative, 3, "device_registry")
        self.assert_violation(violations, relative, 4, "device_registry")
        self.assert_violation(violations, relative, 6, "device_registry")

    def test_legacy_driver_factory_call_on_typed_local_fails(self):
        relative = "cli/src/cli/device.rs"
        violations = self.violations(
            relative,
            "use openscl4_lib::DeviceModel;\n"
            "fn build(backends: &B, db: Arc<Db>) {\n"
            "    let model: DeviceModel = build_model();\n"
            "    let _ = model.device_registry(backends, db);\n"
            "}\n",
        )
        self.assert_violation(violations, relative, 4, "device_registry")

    def test_legacy_driver_factory_call_on_chained_receiver_fails(self):
        relative = "cli/src/cli/device.rs"
        violations = self.violations(
            relative,
            "use openscl4_lib::DeviceModel;\n"
            "fn f() { let _ = DeviceModel::from_code(\"A3954\").device_registry(); }\n",
        )
        self.assert_violation(violations, relative, 2, "device_registry")

    def test_legacy_driver_factory_call_on_renamed_type_fails(self):
        relative = "cli/src/cli/device.rs"
        violations = self.violations(
            relative,
            "use openscl4_lib::DeviceModel as Model;\n"
            "fn f(m: &Model) { let _ = m.device_registry(); }\n",
        )
        self.assert_violation(violations, relative, 2, "device_registry")

    def test_legacy_driver_factory_call_on_local_type_alias_fails(self):
        relative = "cli/src/cli/device.rs"
        violations = self.violations(
            relative,
            "use openscl4_lib::DeviceModel;\n"
            "type Model = DeviceModel;\n"
            "fn f(m: &Model) { let _ = m.device_registry(); }\n",
        )
        self.assert_violation(violations, relative, 3, "device_registry")

    def test_legacy_driver_factory_call_through_helper_result_fails(self):
        relative = "cli/src/cli/device.rs"
        violations = self.violations(
            relative,
            "use openscl4_lib::DeviceModel;\n"
            "fn current() -> DeviceModel { todo!() }\n"
            "fn f() { let m = current(); let _ = m.device_registry(); }\n",
        )
        self.assert_violation(violations, relative, 3, "device_registry")

    def test_legacy_driver_factory_call_on_unresolved_helper_fails(self):
        relative = "cli/src/cli/device.rs"
        violations = self.violations(
            relative,
            "fn f() {\n"
            "    let m = make_model();\n"
            "    m.device_registry();\n"
            "}\n",
        )
        self.assert_violation(violations, relative, 3, "device_registry")

    def test_legacy_driver_factory_call_on_if_let_binding_fails(self):
        relative = "cli/src/cli/device.rs"
        violations = self.violations(
            relative,
            "use openscl4_lib::DeviceModel;\n"
            "fn f(x: Option<DeviceModel>) { if let Some(m) = x { let _ = m.device_registry(); } }\n",
        )
        self.assert_violation(violations, relative, 2, "device_registry")

    def test_legacy_driver_factory_call_with_turbofish_on_device_model_param_fails(self):
        relative = "cli/src/cli/device.rs"
        violations = self.violations(
            relative,
            "use openscl4_lib::DeviceModel;\n"
            "fn f<B>(m: &DeviceModel, b: &B, db: Arc<Db>) {\n"
            "    let _ = m.device_registry::<B>(b, db);\n"
            "    let _ = m.demo_device_registry::<Option<B>>(db);\n"
            "    let _ = m.device_registry::<fn() -> B>(b, db);\n"
            "}\n",
        )
        self.assert_violation(violations, relative, 3, "device_registry")
        self.assert_violation(violations, relative, 4, "device_registry")
        self.assert_violation(violations, relative, 5, "device_registry")

    def test_legacy_driver_factory_call_with_turbofish_on_call_chain_fails(self):
        relative = "cli/src/cli/device.rs"
        violations = self.violations(
            relative,
            "use openscl4_lib::DeviceModel;\n"
            "fn f<B>(b: &B) { let _ = DeviceModel::from_code(\"A3954\").device_registry::<B>(b); }\n",
        )
        self.assert_violation(violations, relative, 2, "device_registry")

    def test_legacy_driver_factory_call_with_turbofish_on_helper_result_fails(self):
        relative = "cli/src/cli/device.rs"
        violations = self.violations(
            relative,
            "use openscl4_lib::DeviceModel;\n"
            "fn current() -> DeviceModel { todo!() }\n"
            "fn f<B>(b: &B) { let m = current(); let _ = m.device_registry::<B>(b); }\n",
        )
        self.assert_violation(violations, relative, 3, "device_registry")

    def test_legacy_driver_factory_call_with_turbofish_on_renamed_type_fails(self):
        relative = "cli/src/cli/device.rs"
        violations = self.violations(
            relative,
            "use openscl4_lib::DeviceModel as Model;\n"
            "fn f(m: &Model) { let _ = m.device_registry::<u8>(); }\n",
        )
        self.assert_violation(violations, relative, 2, "device_registry")

    def test_cross_file_reexported_device_model_alias_is_blocked(self):
        write(
            self.root,
            "lib/src/lib.rs",
            "pub use devices::DeviceModel as Alias;\n",
        )
        relative = "lib/src/client/user.rs"
        violations = self.violations(
            relative,
            "use crate::Alias;\n"
            "fn f(m: Alias) { let _ = m.device_registry(); }\n",
        )
        self.assert_violation(violations, relative, 2, "device_registry")

    def test_desktop_reexported_device_model_alias_is_blocked_across_files(self):
        write(
            self.root,
            "desktop/src/alias.rs",
            "pub use openscl4_lib::DeviceModel as Alias;\n",
        )
        relative = "desktop/src/bindings/user.rs"
        violations = self.violations(
            relative,
            "use crate::alias::Alias;\n"
            "fn f(m: Alias) { let _ = m.demo_device_registry(); }\n",
        )
        self.assert_violation(violations, relative, 2, "device_registry")

    def test_chained_device_model_reexports_are_blocked_across_files(self):
        write(
            self.root,
            "lib/src/lib.rs",
            "pub use devices::DeviceModel as Alias;\n"
            "pub use crate::Alias as Chained;\n",
        )
        relative = "lib/src/client/user.rs"
        violations = self.violations(
            relative,
            "use crate::Chained;\n"
            "fn f(m: Chained) { let _ = m.device_registry(); }\n",
        )
        self.assert_violation(violations, relative, 2, "device_registry")

    def test_pub_type_alias_of_device_model_is_blocked_across_files(self):
        write(
            self.root,
            "lib/src/lib.rs",
            "pub type Model = crate::devices::DeviceModel;\n",
        )
        relative = "lib/src/client/user.rs"
        violations = self.violations(
            relative,
            "use crate::Model;\n"
            "fn f(m: Model) { let _ = m.device_registry(); }\n",
        )
        self.assert_violation(violations, relative, 2, "device_registry")

    def test_qualified_reexported_device_model_alias_in_annotation_is_blocked(self):
        write(
            self.root,
            "desktop/src/alias.rs",
            "pub use openscl4_lib::DeviceModel as Alias;\n",
        )
        relative = "desktop/src/bindings/user.rs"
        violations = self.violations(
            relative,
            "fn f(m: crate::alias::Alias) { let _ = m.device_registry(); }\n",
        )
        self.assert_violation(violations, relative, 1, "device_registry")

    def test_ufcs_legacy_driver_factory_call_through_local_type_alias_fails(self):
        relative = "cli/src/cli/device.rs"
        violations = self.violations(
            relative,
            "use openscl4_lib::DeviceModel;\n"
            "type Model = DeviceModel;\n"
            "async fn f<B>(m: &Model, bt: &B, store: Arc<Store>) {\n"
            "    let _ = Model::device_registry::<B>(m, bt, store).await;\n"
            "}\n",
        )
        self.assert_violation(violations, relative, 4, "device_registry")

    def test_ufcs_legacy_driver_factory_call_through_cross_file_alias_fails(self):
        write(
            self.root,
            "lib/src/lib.rs",
            "pub use devices::DeviceModel as Alias;\n",
        )
        relative = "cli/src/cli/device.rs"
        violations = self.violations(
            relative,
            "use openscl4_lib::Alias;\n"
            "async fn f<B>(m: &Alias, bt: &B, store: Arc<Store>) {\n"
            "    let _ = Alias::demo_device_registry::<B>(m, bt, store).await;\n"
            "}\n",
        )
        self.assert_violation(violations, relative, 3, "device_registry")

    def test_glob_reexport_of_module_with_glob_keeps_device_model_alias(self):
        write(
            self.root,
            "lib/src/alias.rs",
            "pub use crate::devices::DeviceModel as Alias;\n"
            "pub use crate::settings::*;\n",
        )
        write(self.root, "lib/src/lib.rs", "pub mod alias;\npub use alias::*;\n")
        relative = "lib/src/client/user.rs"
        violations = self.violations(
            relative,
            "use crate::Alias;\n"
            "fn f(m: Alias) { let _ = m.device_registry(); }\n",
        )
        self.assert_violation(violations, relative, 2, "device_registry")

    def test_angle_qualified_device_model_factory_paths_fail(self):
        relative = "cli/src/cli/device.rs"
        violations = self.violations(
            relative,
            f"use {OPENSCL4_LIB}::DeviceModel;\n"
            "fn f<B>(m: &DeviceModel, b: &B) {\n"
            "    let _ = <DeviceModel>::device_registry(m, b);\n"
            "    let _ = <DeviceModel>::demo_device_registry::<B>(m, b);\n"
            f"    let _ = <{OPENSCL4_LIB}::DeviceModel>::device_registry(m, b);\n"
            "}\n",
        )
        self.assert_violation(violations, relative, 3, "device_registry")
        self.assert_violation(violations, relative, 4, "device_registry")
        self.assert_violation(violations, relative, 5, "device_registry")

    def test_angle_qualified_crate_driver_factory_path_fails(self):
        relative = "lib/src/client/user.rs"
        violations = self.violations(
            relative,
            "fn f(m: &crate::devices::DeviceModel) {\n"
            "    let _ = <crate::devices::DeviceModel>::device_registry(m);\n"
            "}\n",
        )
        self.assert_violation(violations, relative, 2, "device_registry")

    def test_angle_qualified_factory_call_through_local_type_alias_fails(self):
        relative = "cli/src/cli/device.rs"
        violations = self.violations(
            relative,
            f"use {OPENSCL4_LIB}::DeviceModel;\n"
            "type Model = DeviceModel;\n"
            "fn f(m: &Model) {\n"
            "    let _ = <Model>::device_registry(m);\n"
            "}\n",
        )
        self.assert_violation(violations, relative, 4, "device_registry")

    def test_angle_qualified_factory_call_through_cross_file_alias_fails(self):
        write(
            self.root,
            "lib/src/lib.rs",
            "pub use devices::DeviceModel as Alias;\n",
        )
        relative = "cli/src/cli/device.rs"
        violations = self.violations(
            relative,
            f"use {OPENSCL4_LIB}::Alias;\n"
            "fn f<B>(m: &Alias, b: &B) {\n"
            "    let _ = <Alias>::device_registry(m, b);\n"
            "    let _ = <Alias>::demo_device_registry::<B>(m, b);\n"
            "}\n",
        )
        self.assert_violation(violations, relative, 3, "device_registry")
        self.assert_violation(violations, relative, 4, "device_registry")

    def test_self_qualified_factory_call_in_device_model_impl_fails(self):
        relative = "cli/src/cli/device.rs"
        violations = self.violations(
            relative,
            f"use {OPENSCL4_LIB}::DeviceModel;\n"
            "trait RegistryCall {}\n"
            "impl RegistryCall for DeviceModel {\n"
            "    fn f<B>(m: &DeviceModel, b: &B) {\n"
            "        let _ = Self::device_registry(m, b);\n"
            "        let _ = <Self>::demo_device_registry::<B>(m, b);\n"
            "    }\n"
            "}\n",
        )
        self.assert_violation(violations, relative, 5, "device_registry")
        self.assert_violation(violations, relative, 6, "device_registry")

    def test_self_qualified_factory_call_in_alias_impl_fails(self):
        relative = "cli/src/cli/device.rs"
        violations = self.violations(
            relative,
            f"use {OPENSCL4_LIB}::DeviceModel;\n"
            "type Model = DeviceModel;\n"
            "impl Model { fn call(m: &Model) { let _ = Self::device_registry(m); } }\n",
        )
        self.assert_violation(violations, relative, 3, "device_registry")

    def test_absolute_deref_trait_cannot_hide_a_legacy_receiver(self):
        relative = "cli/src/cli/device.rs"
        violations = self.violations(
            relative,
            f"use {OPENSCL4_LIB}::DeviceModel;\n"
            "struct W(DeviceModel);\n"
            "impl ::std::ops::Deref for W { type Target = DeviceModel; "
            "fn deref(&self) -> &DeviceModel { &self.0 } }\n"
            "fn f(w: W) { w.device_registry(); }\n",
        )
        self.assert_violation(violations, relative, 4, "device_registry")

    def test_absolute_model_alias_in_annotation_and_qualified_call(self):
        write(self.root, "lib/src/lib.rs", "pub type Alias = crate::devices::DeviceModel;\n")
        relative = "cli/src/cli/device.rs"
        violations = self.violations(
            relative,
            f"fn f(m: ::{OPENSCL4_LIB}::Alias) {{\n"
            "    m.device_registry();\n"
            f"    <::{OPENSCL4_LIB}::Alias>::device_registry(&m);\n"
            "}\n",
        )
        for line in (2, 3):
            with self.subTest(line=line):
                self.assert_violation(violations, relative, line, "device_registry")

    def test_absolute_model_alias_after_lifetime_and_in_expression(self):
        write(self.root, "lib/src/lib.rs", "pub type Alias = crate::devices::DeviceModel;\n")
        relative = "cli/src/cli/device.rs"
        violations = self.violations(
            relative,
            f"fn f<'a>(m: &'a ::{OPENSCL4_LIB}::Alias) {{\n"
            "    m.device_registry();\n"
            f"    let other = ::{OPENSCL4_LIB}::Alias::default();\n"
            "    other.device_registry();\n"
            "}\n",
        )
        for line in (2, 4):
            with self.subTest(line=line):
                self.assert_violation(violations, relative, line, "device_registry")

    def test_absolute_model_alias_ignores_a_shadowing_import(self):
        write(self.root, "lib/src/lib.rs", "pub type Alias = crate::devices::DeviceModel;\n")
        relative = "cli/src/cli/device.rs"
        violations = self.violations(
            relative,
            f"use crate::other as {OPENSCL4_LIB};\n"
            f"fn f(m: ::{OPENSCL4_LIB}::Alias) {{ m.device_registry(); }}\n",
        )
        self.assert_violation(violations, relative, 2, "device_registry")

    def test_absolute_use_keeps_the_external_crate_despite_shadowing(self):
        write(self.root, "lib/src/lib.rs", "pub type Alias = crate::devices::DeviceModel;\n")
        relative = "cli/src/cli/device.rs"
        violations = self.violations(
            relative,
            f"use crate::other as {OPENSCL4_LIB};\n"
            f"use ::{OPENSCL4_LIB}::Alias as Model;\n"
            "fn f(m: Model) { m.device_registry(); }\n",
        )
        self.assert_violation(violations, relative, 3, "device_registry")

    def test_private_alias_of_deref_wrapper_in_unindexed_cli_test(self):
        relative = "cli/tests/check_device.rs"
        violations = self.violations(
            relative,
            f"use {OPENSCL4_LIB}::DeviceModel;\n"
            "struct W(DeviceModel); type Alias = W;\n"
            "impl ::std::ops::Deref for W { type Target = DeviceModel; "
            "fn deref(&self) -> &DeviceModel { &self.0 } }\n"
            "fn f(w: Alias) { w.device_registry(); }\n",
        )
        self.assert_violation(violations, relative, 4, "device_registry")

    def test_absolute_model_path_in_a_public_alias_in_another_module(self):
        write(
            self.root, "desktop/src/catalog.rs",
            f"pub type Alias = ::{OPENSCL4_LIB}::DeviceModel;\n",
        )
        relative = "desktop/src/bindings/app_catalog.rs"
        violations = self.violations(
            relative,
            "use crate::catalog::Alias;\n"
            "fn f(m: Alias) { m.device_registry(); }\n",
        )
        self.assert_violation(violations, relative, 2, "device_registry")

    def test_reverse_local_alias_chain_has_no_four_pass_cutoff(self):
        relative = "cli/src/cli/device.rs"
        violations = self.violations(
            relative,
            "type First = Second; type Second = Third; type Third = Fourth;\n"
            "type Fourth = Fifth; type Fifth = Sixth;\n"
            f"type Sixth = {OPENSCL4_LIB}::DeviceModel;\n"
            "fn f(m: First) { m.device_registry(); }\n",
        )
        self.assert_violation(violations, relative, 4, "device_registry")

    def test_deref_wrapper_of_device_model_receiver_fails(self):
        relative = "cli/src/cli/device.rs"
        violations = self.violations(
            relative,
            f"use {OPENSCL4_LIB}::DeviceModel;\n"
            "struct W(DeviceModel);\n"
            "impl std::ops::Deref for W { type Target = DeviceModel; fn deref(&self) -> &DeviceModel { &self.0 } }\n"
            "fn f(w: W) { let _ = w.device_registry(); }\n",
        )
        self.assert_violation(violations, relative, 4, "device_registry")

    def test_cross_file_deref_wrapper_of_device_model_receiver_fails(self):
        write(
            self.root,
            "lib/src/wrapper.rs",
            f"use {OPENSCL4_LIB}::DeviceModel;\n"
            "pub struct W(DeviceModel);\n"
            "impl std::ops::Deref for W { type Target = DeviceModel; fn deref(&self) -> &DeviceModel { &self.0 } }\n",
        )
        relative = "lib/src/client/user.rs"
        violations = self.violations(
            relative,
            "use crate::wrapper::W;\n"
            "fn f(w: W) { let _ = w.device_registry(); }\n",
        )
        self.assert_violation(violations, relative, 2, "device_registry")

    def test_chained_local_deref_wrappers_of_device_model_fail(self):
        relative = "cli/src/cli/device.rs"
        violations = self.violations(
            relative,
            f"use {OPENSCL4_LIB}::DeviceModel;\n"
            "struct W(DeviceModel);\n"
            "struct W2(W);\n"
            "impl std::ops::Deref for W { type Target = DeviceModel; fn deref(&self) -> &DeviceModel { &self.0 } }\n"
            "impl std::ops::Deref for W2 { type Target = W; fn deref(&self) -> &W { &self.0 } }\n"
            "fn f(w: W2) { let _ = w.device_registry(); }\n",
        )
        self.assert_violation(violations, relative, 6, "device_registry")

    def test_generic_deref_bound_receiver_fails(self):
        relative = "cli/src/cli/device.rs"
        violations = self.violations(
            relative,
            f"use {OPENSCL4_LIB}::DeviceModel;\n"
            "fn f<T: std::ops::Deref<Target = DeviceModel>>(w: &T) { let _ = w.device_registry(); }\n"
            "fn g<T>(w: &T) where T: std::ops::Deref<Target = DeviceModel> { let _ = w.device_registry(); }\n",
        )
        self.assert_violation(violations, relative, 2, "device_registry")
        self.assert_violation(violations, relative, 3, "device_registry")

    def test_dyn_and_impl_trait_factory_receivers_fail(self):
        relative = "cli/src/cli/device.rs"
        violations = self.violations(
            relative,
            "trait Legacy { fn device_registry(&self); }\n"
            "fn f(w: &dyn Legacy) { let _ = w.device_registry(); }\n"
            "fn g(w: impl Legacy) { let _ = w.device_registry(); }\n",
        )
        self.assert_violation(violations, relative, 2, "device_registry")
        self.assert_violation(violations, relative, 3, "device_registry")

    def test_alias_to_reference_of_device_model_receiver_fails(self):
        relative = "cli/src/cli/device.rs"
        violations = self.violations(
            relative,
            f"use {OPENSCL4_LIB}::DeviceModel;\n"
            "type ModelRef = &'static DeviceModel;\n"
            "fn f(m: ModelRef) { let _ = m.device_registry(); }\n",
        )
        self.assert_violation(violations, relative, 3, "device_registry")

    def test_chained_glob_reexports_keep_device_model_alias(self):
        write(
            self.root,
            "lib/src/a.rs",
            "pub use crate::devices::DeviceModel as A1;\n"
            "pub use crate::settings::*;\n",
        )
        write(self.root, "lib/src/b.rs", "pub use crate::a::*;\n")
        write(
            self.root,
            "lib/src/lib.rs",
            "pub mod a;\npub mod b;\npub use b::*;\n",
        )
        relative = "lib/src/client/user.rs"
        violations = self.violations(
            relative,
            "use crate::A1;\n"
            "fn f(m: A1) { let _ = m.device_registry(); }\n",
        )
        self.assert_violation(violations, relative, 2, "device_registry")

    def test_inline_module_glob_reexport_chain_keeps_device_model_alias(self):
        write(
            self.root,
            "lib/src/alias.rs",
            "pub mod deep { pub use crate::devices::DeviceModel as Alias; }\n"
            "pub use crate::settings::*;\n"
            "pub use self::deep::*;\n",
        )
        write(self.root, "lib/src/lib.rs", "pub mod alias;\npub use alias::*;\n")
        relative = "lib/src/client/user.rs"
        violations = self.violations(
            relative,
            "use crate::Alias;\n"
            "fn f(m: Alias) { let _ = m.device_registry(); }\n",
        )
        self.assert_violation(violations, relative, 2, "device_registry")

    def test_three_step_glob_reexports_keep_device_model_alias(self):
        write(
            self.root,
            "lib/src/a.rs",
            "pub use crate::devices::DeviceModel as A1;\n",
        )
        write(self.root, "lib/src/b.rs", "pub use crate::a::*;\n")
        write(self.root, "lib/src/c.rs", "pub use crate::b::*;\n")
        write(
            self.root,
            "lib/src/lib.rs",
            "pub mod a;\npub mod b;\npub mod c;\npub use c::*;\n",
        )
        relative = "lib/src/client/user.rs"
        violations = self.violations(
            relative,
            "use crate::A1;\n"
            "fn f(m: A1) { let _ = m.device_registry(); }\n",
        )
        self.assert_violation(violations, relative, 2, "device_registry")

    def test_chained_glob_reexports_of_controller_are_resolved(self):
        write(
            self.root,
            "desktop/src/reexport.rs",
            "pub use crate::controller::*;\n",
        )
        write(
            self.root,
            "desktop/src/lib.rs",
            "pub mod reexport;\npub use reexport::*;\n",
        )
        relative = "desktop/src/bindings/devices.rs"
        violations = self.violations(relative, "use crate::Failure;\n")
        self.assert_violation(violations, relative, 1, "controller::Failure")

    def test_angle_qualified_self_as_trait_factory_path_fails(self):
        relative = "cli/src/cli/device.rs"
        violations = self.violations(
            relative,
            f"use {OPENSCL4_LIB}::DeviceModel;\n"
            "trait RegistryCall {}\n"
            "impl RegistryCall for DeviceModel {\n"
            "    fn f(m: &DeviceModel) { let _ = <Self as RegistryCall>::device_registry(m); }\n"
            "}\n",
        )
        self.assert_violation(violations, relative, 4, "device_registry")

    def test_renamed_deref_trait_wrapper_receiver_fails(self):
        relative = "cli/src/cli/device.rs"
        violations = self.violations(
            relative,
            f"use {OPENSCL4_LIB}::DeviceModel;\n"
            "use std::ops::Deref as D;\n"
            "struct W(DeviceModel);\n"
            "impl D for W { type Target = DeviceModel; fn deref(&self) -> &DeviceModel { &self.0 } }\n"
            "fn f(w: W) { let _ = w.device_registry(); }\n",
        )
        self.assert_violation(violations, relative, 5, "device_registry")

    def test_cli_integration_test_super_depth_uses_target_crate_root(self):
        cases = (
            ("cli/tests/scenario_a3954.rs", "use super::X;\n"),
            ("cli/tests/scenario_a3954/main.rs", "use super::X;\n"),
            ("cli/tests/scenario_a3954/disconnect.rs", "use super::super::X;\n"),
        )
        for relative, text in cases:
            with self.subTest(path=relative):
                with self.assertRaises(self.check.ConfigError):
                    self.violations(relative, text)

    def test_new_legacy_device_trait_import_fails(self):
        relative = "android/src/modular/service.rs"
        violations = self.violations(
            relative,
            "use openscl4_lib::api::device::OpenSCQ30Device;\n",
        )
        self.assert_violation(violations, relative, 1, "OpenSCQ30Device")

    def test_new_legacy_controller_call_from_desktop_bindings_fails(self):
        relative = "desktop/src/bindings/devices.rs"
        violations = self.violations(
            relative,
            "fn go() { let _ = crate::controller::DeviceSnapshot; }\n"
            "use crate::controller::Command;\n",
        )
        self.assert_violation(violations, relative, 1, "controller::DeviceSnapshot")
        self.assert_violation(violations, relative, 2, "controller::Command")

    def test_renamed_controller_module_is_resolved(self):
        relative = "desktop/src/bindings/lifecycle.rs"
        violations = self.violations(
            relative,
            "use crate::controller as old_controller;\n"
            "fn go() { let _ = old_controller::Command::Connect; }\n",
        )
        self.assert_violation(violations, relative, 1, "controller")
        self.assert_violation(violations, relative, 2, "controller::Command")

    def test_grouped_controller_module_import_is_resolved(self):
        relative = "desktop/src/bindings/banner.rs"
        violations = self.violations(
            relative,
            "use crate::{AppWindow, controller};\n"
            "fn go() { let _ = controller::failure; }\n",
        )
        self.assert_violation(violations, relative, 1, "controller")
        self.assert_violation(violations, relative, 2, "controller::failure")

    def test_new_legacy_connection_backend_from_transport_path_fails(self):
        write(self.root, "transports/mock/Cargo.toml", "[package]\nname = \"mock\"\n")
        relative = "transports/mock/src/lib.rs"
        violations = self.violations(
            relative,
            "use openscl4_lib::ConnectionBackends;\n",
        )
        self.assert_violation(violations, relative, 1, "ConnectionBackends")

    def test_libcosmic_in_a_protected_crate_manifest_fails(self):
        cases = (
            "desktop/Cargo.toml",
            "core/crates/fixture/Cargo.toml",
            "transports/fixture/Cargo.toml",
        )
        for relative in cases:
            with self.subTest(manifest=relative):
                violations = self.violations(
                    relative,
                    "[dependencies]\nlibcosmic = { workspace = true }\n",
                )
                self.assert_violation(violations, relative, 2, "libcosmic")
                message = [v for v in violations if v.path == relative][0].message()
                self.assertNotIn("add a reviewed narrow entry", message)
                self.assertIn("cannot be allowlisted", message)

    def test_empty_retired_feature_fails(self):
        relative = "lib/Cargo.toml"
        violations = self.violations(relative, '[features]\n"legacy-protocol" = []\n')
        self.assert_violation(violations, relative, 2, "legacy-protocol")

    def test_retired_packages_cannot_return_under_dependency_aliases(self):
        cases = (
            ("lib/Cargo.toml", "[dependencies]", "openscq30-lib-has"),
            ("Cargo.toml", "[workspace.dependencies]", "openscq30-lib-macros"),
            ("Cargo.toml", "[workspace.dependencies]", "openscq30-lib"),
            ("desktop/Cargo.toml", "[dependencies]", "openscq30-cli"),
            ("cli/Cargo.toml", "[dependencies]", "openscq30-desktop"),
            ("desktop/Cargo.toml", "[dependencies]", "openscq30-android"),
            ("android/Cargo.toml", "[dependencies]", "openscq30-i18n"),
            ("lib/Cargo.toml", "[dependencies]", "openscq30-i18n-macros"),
            ("desktop/Cargo.toml", "[target.'cfg(windows)'.dev-dependencies]", "openscq30-gui"),
        )
        for relative, section, package in cases:
            with self.subTest(manifest=relative, package=package):
                violations = self.violations(
                    relative, f'{section}\nretired_alias = {{ package = "{package}", path = "../old" }}\n'
                )
                self.assert_violation(violations, relative, 2, package)

    def test_renamed_workspace_member_cannot_restore_a_retired_package(self):
        write(self.root, "Cargo.toml", '[workspace]\nmembers = ["replacements/*"]\n')
        relative = "replacements/helper/Cargo.toml"
        violations = self.violations(relative, '[package]\nname = "openscq30-lib-has"\n')
        self.assert_violation(violations, relative, 2, "openscq30-lib-has")

    def test_relative_super_legacy_driver_path_from_lib_client_fails(self):
        cases = (
            ("lib/src/client/catalog/helpers.rs", "use super::super::super::devices::soundcore::a3954;\n"),
            ("lib/src/client/equalizer.rs", "use super::super::devices::soundcore::a3954;\n"),
        )
        for relative, text in cases:
            with self.subTest(path=relative):
                violations = self.violations(relative, text)
                self.assert_violation(violations, relative, 1, "crate::devices")

    def test_android_modular_using_former_android_adapter_fails(self):
        relative = "android/src/modular/service.rs"
        violations = self.violations(relative, "use crate::api::new_session;\n")
        self.assert_violation(violations, relative, 1, "android::api::new_session")

    def test_glob_import_of_legacy_api_module_fails(self):
        relative = "lib/src/client/catalog/helpers.rs"
        violations = self.violations(relative, "use crate::api::*;\n")
        self.assert_violation(violations, relative, 1, "api::*")

    def test_glob_import_of_openscq30_lib_root_fails(self):
        relative = "cli/src/cli/device.rs"
        violations = self.violations(relative, "use openscl4_lib::*;\n")
        self.assert_violation(violations, relative, 1, "openscl4_lib::*")

    def test_glob_import_of_controller_module_fails(self):
        relative = "desktop/src/bindings/devices.rs"
        violations = self.violations(relative, "use crate::controller::*;\n")
        self.assert_violation(violations, relative, 1, "controller")

    def test_glob_import_of_legacy_device_module_fails(self):
        relative = "lib/src/client/catalog/helpers.rs"
        violations = self.violations(relative, "use crate::api::device::*;\n")
        self.assert_violation(violations, relative, 1, "openscl4_lib::device")

    def test_reexport_outside_protected_path_is_resolved_in_bindings(self):
        write(self.root, "desktop/src/lib.rs", "pub use controller::Failure as BindingFailure;\n")
        relative = "desktop/src/bindings/devices.rs"
        write(self.root, relative, "use crate::BindingFailure;\n")
        violations = self.check.check(self.root).violations
        self.assert_violation(violations, relative, 1, "controller::Failure")

    def test_module_reexport_outside_protected_path_is_resolved(self):
        write(self.root, "desktop/src/lib.rs", "pub use controller as legacy_controller;\n")
        relative = "desktop/src/bindings/devices.rs"
        write(self.root, relative, "use crate::legacy_controller::Command;\n")
        violations = self.check.check(self.root).violations
        self.assert_violation(violations, relative, 1, "controller::Command")

    def test_lib_root_reexport_of_session_is_resolved(self):
        write(
            self.root,
            "lib/src/lib.rs",
            "pub use api::session::OpenSCQ30Session as FormerSession;\n",
        )
        relative = "lib/src/client/session_user.rs"
        write(self.root, relative, "use openscl4_lib::FormerSession;\n")
        violations = self.check.check(self.root).violations
        self.assert_violation(violations, relative, 1, "OpenSCQ30Session")

    def test_retired_driver_path_cannot_hide_a_session_reexport(self):
        write(self.root, "lib/src/lib.rs", "mod devices;\npub use devices::DeviceModel as Model;\n")
        write(
            self.root,
            "lib/src/devices.rs",
            "pub use crate::api::session::OpenSCQ30Session as DeviceModel;\n",
        )
        relative = "lib/src/client/session_user.rs"
        violations = self.violations(relative, "use openscl4_lib::Model;\n")
        self.assert_violation(violations, relative, 1, "OpenSCQ30Session")

    def test_reexport_declared_in_protected_path_is_resolved_for_other_consumers(self):
        write(
            self.root,
            "desktop/src/bindings/app_catalog.rs",
            "pub(super) use crate::controller::Failure as CatalogFailure;\n",
        )
        relative = "desktop/src/bindings/mod.rs"
        violations = self.violations(
            relative,
            "fn record() -> Option<app_catalog::CatalogFailure> { None }\n",
        )
        self.assert_violation(violations, relative, 1, "controller::Failure")

    def test_grouped_controller_import_self_target_is_module_not_self(self):
        relative = "desktop/src/bindings/devices.rs"
        violations = self.violations(
            relative,
            "use crate::controller::{self, Failure};\n",
        )
        targets = {(vio.line, vio.target) for vio in violations}
        self.assertIn((1, "controller"), targets)
        self.assertIn((1, "controller::Failure"), targets)
        self.assertFalse(any(target.endswith("::self") for _, target in targets), targets)

    def test_relative_super_inside_inline_module_is_resolved(self):
        relative = "lib/src/client/equalizer.rs"
        violations = self.violations(
            relative,
            "mod inner {\n"
            "    use super::super::super::devices::soundcore::a3954;\n"
            "}\n",
        )
        self.assert_violation(violations, relative, 2, "crate::devices")

    def test_super_beyond_crate_root_fails_closed(self):
        relative = "lib/src/client/equalizer.rs"
        with self.assertRaises(self.check.ConfigError):
            self.violations(
                relative,
                "use super::super::super::devices::soundcore::a3954;\n",
            )

    def test_reexport_inside_inline_module_is_resolved(self):
        relative = "desktop/src/bindings/devices.rs"
        forms = (
            "pub(crate) use super::controller::Failure as F;",
            "pub(crate) use crate::controller::Failure as F;",
        )
        for form in forms:
            with self.subTest(form=form):
                write(
                    self.root,
                    "desktop/src/lib.rs",
                    f"mod shared {{\n    {form}\n}}\n",
                )
                violations = self.violations(relative, "use crate::shared::F;\n")
                self.assert_violation(violations, relative, 1, "controller::Failure")

    def test_glob_reexport_of_controller_is_resolved(self):
        write(self.root, "desktop/src/lib.rs", "pub use controller::*;\n")
        relative = "desktop/src/bindings/devices.rs"
        violations = self.violations(relative, "use crate::Failure;\n")
        self.assert_violation(violations, relative, 1, "controller::Failure")

    def test_glob_reexport_of_controller_with_known_exports_is_resolved(self):
        write(self.root, "desktop/src/controller.rs", "pub enum Failure { Other }\n")
        write(self.root, "desktop/src/lib.rs", "pub use controller::*;\n")
        relative = "desktop/src/bindings/devices.rs"
        violations = self.violations(relative, "use crate::Failure;\n")
        self.assert_violation(violations, relative, 1, "controller::Failure")

    def test_glob_reexport_of_android_adapter_is_resolved(self):
        write(self.root, "android/src/lib.rs", "pub use api::*;\n")
        relative = "android/src/modular/service.rs"
        violations = self.violations(relative, "use crate::new_session;\n")
        self.assert_violation(violations, relative, 1, "android::api::new_session")

    def test_glob_reexport_of_android_adapter_with_known_exports_is_resolved(self):
        write(self.root, "android/src/api.rs", "pub async fn new_session() {}\n")
        write(self.root, "android/src/lib.rs", "pub use api::*;\n")
        relative = "android/src/modular/service.rs"
        violations = self.violations(relative, "use crate::new_session;\n")
        self.assert_violation(violations, relative, 1, "android::api::new_session")

    def test_import_alias_in_later_use_tree_is_resolved(self):
        relative = "desktop/src/bindings/app_catalog.rs"
        write(self.root, relative, "use crate::controller as c;\nuse c::Command;\n")
        write_allowlist(
            self.root,
            [
                {
                    "path": relative,
                    "rule": "legacy-controller",
                    "target": "controller",
                    "max": 1,
                    "category": "test",
                    "reason": "the module import is the single reviewed reference",
                }
            ],
        )
        violations = self.check.check(self.root).violations
        self.assert_violation(violations, relative, 2, "controller::Command")
        self.assertEqual(1, len(violations))

    def test_import_alias_declared_after_its_use_is_resolved(self):
        relative = "desktop/src/bindings/banner.rs"
        violations = self.violations(
            relative,
            "use c::Command;\nuse crate::controller as c;\n",
        )
        self.assert_violation(violations, relative, 1, "controller::Command")
        self.assert_violation(violations, relative, 2, "controller")

    def test_cyclic_import_aliases_fails_closed(self):
        with self.assertRaises(self.check.ConfigError):
            self.violations("desktop/src/bindings/cycle.rs", "use a as b;\nuse b as a;\n")


class PositiveExamples(Fixture):
    def test_shared_storage_is_allowed(self):
        violations = self.violations(
            "desktop/src/bindings/migration.rs",
            "use openscl4_lib::storage::{\n"
            "    PairedDevice, ProfileMergeOutcome, merge_legacy_profiles, stored_model_code,\n"
            "};\n"
            "fn migration(path: &std::path::Path) { let _ = merge_legacy_profiles(path, path); }\n",
        )
        self.assertEqual([], violations)

    def test_independent_device_model_is_allowed(self):
        violations = self.violations(
            "cli/src/cli/list_models.rs",
            "use openscl4_lib::DeviceModel;\n"
            "use openscl4_models::{ModelDriver, registry};\n"
            "enum LocalDeviceModel { One }\n"
            "fn code(model: DeviceModel) -> &'static str { model.into() }\n"
            "fn driver() -> Option<ModelDriver> { registry::by_code(\"A3954\") }\n",
        )
        self.assertEqual([], violations)

    def test_reading_the_1x_format_is_allowed(self):
        violations = self.violations(
            "android/src/modular/profiles.rs",
            "use openscl4_lib::storage::{ProfileMergeOutcome, merge_legacy_profiles};\n"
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
            "desktop/src/bindings/notes.rs",
            "// use openscl4_lib::OpenSCQ30Session; crate::controller::Command\n"
            "/* crate::devices::soundcore */\n"
            "fn text() -> &'static str { \"OpenSCQ30Session controller::failure\" }\n",
        )
        self.assertEqual([], violations)

    def test_relative_super_non_legacy_path_is_allowed(self):
        violations = self.violations(
            "lib/src/client/sound_mode.rs",
            "use super::SettingMap;\n",
        )
        self.assertEqual([], violations)

    def test_local_variable_named_controller_is_allowed(self):
        violations = self.violations(
            "desktop/src/bindings/devices.rs",
            "fn go() { let controller = 1; let _ = controller + 1; }\n",
        )
        self.assertEqual([], violations)

    def test_struct_field_named_device_registry_is_allowed(self):
        violations = self.violations(
            "cli/src/cli/device.rs",
            "struct Record { device_registry: usize }\n"
            "fn read(record: Record) -> usize { record.device_registry }\n",
        )
        self.assertEqual([], violations)

    def test_same_named_method_on_another_type_is_allowed(self):
        violations = self.violations(
            "cli/src/cli/device.rs",
            "struct R;\n"
            "impl R { fn device_registry(&self) {} }\n"
            "fn f(r: R) { r.device_registry(); }\n",
        )
        self.assertEqual([], violations)

    def test_annotated_non_device_model_binding_is_allowed(self):
        violations = self.violations(
            "cli/src/cli/device.rs",
            "struct Other;\n"
            "fn f(other: Other) { other.device_registry(); }\n",
        )
        self.assertEqual([], violations)

    def test_local_type_with_same_named_impl_method_is_allowed(self):
        violations = self.violations(
            "cli/src/cli/device.rs",
            "struct Other;\n"
            "impl Other { fn device_registry(&self) {} }\n"
            "fn f() { let other = Other; other.device_registry(); }\n",
        )
        self.assertEqual([], violations)

    def test_cli_integration_test_child_module_relative_path_is_allowed(self):
        violations = self.violations(
            "cli/tests/scenario_a3954/disconnect.rs",
            "use super::support::Helper;\n",
        )
        self.assertEqual([], violations)

    def test_turbofish_factory_call_on_proven_other_type_is_allowed(self):
        violations = self.violations(
            "cli/src/cli/device.rs",
            "struct R;\n"
            "impl R { fn device_registry<B>(&self) {} }\n"
            "fn f(r: R) { r.device_registry::<u8>(); }\n",
        )
        self.assertEqual([], violations)

    def test_unrelated_cross_file_type_alias_is_allowed(self):
        write(
            self.root,
            "lib/src/lib.rs",
            "pub type Setting = crate::settings::SettingId;\n",
        )
        relative = "lib/src/client/user.rs"
        violations = self.violations(
            relative,
            "use crate::Setting;\n"
            "fn f(x: Setting) { let _ = x.device_registry(); }\n",
        )
        self.assertEqual([], violations)

    def test_ufcs_factory_call_through_alias_of_other_type_is_allowed(self):
        violations = self.violations(
            "cli/src/cli/device.rs",
            "struct R;\n"
            "type Alias = R;\n"
            "impl R { fn device_registry(&self) {} }\n"
            "fn f(r: Alias) { let _ = Alias::device_registry(&r); }\n",
        )
        self.assertEqual([], violations)

    def test_angle_qualified_factory_call_on_foreign_type_is_allowed(self):
        violations = self.violations(
            "cli/src/cli/device.rs",
            "struct Other;\n"
            "impl Other { fn device_registry(&self) {} }\n"
            "fn f(o: &Other) { let _ = <Other>::device_registry(o); }\n",
        )
        self.assertEqual([], violations)

    def test_self_qualified_factory_call_in_foreign_impl_is_allowed(self):
        violations = self.violations(
            "cli/src/cli/device.rs",
            "struct Other;\n"
            "impl Other {\n"
            "    fn device_registry(&self) {}\n"
            "    fn call() { let _ = Self::device_registry(&Other); let _ = <Self>::device_registry(&Other); }\n"
            "}\n",
        )
        self.assertEqual([], violations)

    def test_cyclic_local_aliases_do_not_block_the_scan(self):
        violations = self.violations(
            "cli/src/cli/device.rs",
            "type First = Second; type Second = First;\n"
            "struct Other; impl Other { fn device_registry(&self) {} }\n"
            "fn f(m: Other) { m.device_registry(); }\n",
        )
        self.assertEqual([], violations)

    def test_shadowing_model_import_does_not_change_absolute_foreign_type(self):
        write(
            self.root, "lib/src/lib.rs",
            "pub struct Other; impl Other { pub fn device_registry(&self) {} } "
            "pub type Alias = Other;\n",
        )
        violations = self.violations(
            "cli/src/cli/device.rs",
            f"use ::{OPENSCL4_LIB}::DeviceModel as {OPENSCL4_LIB};\n"
            f"fn f(m: ::{OPENSCL4_LIB}::Alias) {{\n"
            f"    <::{OPENSCL4_LIB}::Alias>::device_registry(&m);\n"
            "    m.device_registry();\n"
            "}\n",
        )
        self.assertEqual([], violations)

    def test_absolute_non_model_alias_is_still_allowed(self):
        write(self.root, "lib/src/lib.rs", "pub struct Other; impl Other { pub fn device_registry(&self) {} } pub type Alias = Other;\n")
        self.assertEqual([], self.violations(
            "cli/src/cli/device.rs",
            f"fn f(m: ::{OPENSCL4_LIB}::Alias) {{\n"
            f"    <::{OPENSCL4_LIB}::Alias>::device_registry(&m);\n"
            "}\n",
        ))

    def test_deref_wrapper_of_other_type_receiver_is_allowed(self):
        violations = self.violations(
            "cli/src/cli/device.rs",
            "struct Other;\n"
            "impl Other { fn device_registry(&self) {} }\n"
            "struct W(Other);\n"
            "impl std::ops::Deref for W { type Target = Other; fn deref(&self) -> &Other { &self.0 } }\n"
            "fn f(w: W) { let _ = w.device_registry(); }\n",
        )
        self.assertEqual([], violations)

    def test_angle_qualified_non_factory_path_is_allowed(self):
        violations = self.violations(
            "cli/src/cli/device.rs",
            "struct Other;\n"
            "impl Other { fn new() -> Self { Other } }\n"
            "fn f() -> Other { <Other>::new() }\n",
        )
        self.assertEqual([], violations)

    def test_glob_reexport_of_shared_module_is_allowed(self):
        write(self.root, "lib/src/storage.rs", "pub struct PairedDevice;\n")
        write(self.root, "lib/src/lib.rs", "pub use storage::*;\n")
        violations = self.violations(
            "lib/src/client/user.rs",
            "use crate::PairedDevice;\n",
        )
        self.assertEqual([], violations)

    def test_glob_reexport_keeps_declared_module_paths(self):
        write(self.root, "lib/src/lib.rs", "pub use api::*;\n")
        write(self.root, "lib/src/api.rs", "pub mod settings;\n")
        write(self.root, "lib/src/api/settings.rs", "pub struct SettingId;\n")
        write(self.root, "lib/src/devices.rs", "pub mod soundcore {}\n")
        relative = "lib/src/client/user.rs"
        violations = self.violations(
            relative,
            "use crate::settings::SettingId;\n"
            "use crate::devices::soundcore::a3954;\n",
        )
        self.assertEqual(
            [(relative, 2, "crate::devices")],
            [(v.path, v.line, v.target) for v in violations if v.path == relative],
        )
        self.assertIn(("lib/src/lib.rs", "api::*"), {(v.path, v.target) for v in violations})

    def test_historical_package_names_in_manifest_metadata_are_not_dependencies(self):
        violations = self.violations(
            "desktop/Cargo.toml",
            '[package.metadata.history]\nformer-client = "openscq30-gui"\n',
        )
        self.assertEqual([], violations)

    def test_even_unreferenced_sources_in_the_clients_are_scanned(self):
        write(self.root, "gui/Cargo.toml", "[dependencies]\nlibcosmic = { workspace = true }\n")
        write(self.root, "desktop/src/controller.rs", "use openscl4_lib::OpenSCQ30Session;\n")
        write(self.root, "lib/src/devices/mod.rs", "use crate::api::session::OpenSCQ30Session;\n")
        self.assertEqual(
            {"desktop/src/controller.rs", "lib/src/devices/mod.rs"},
            {finding.path for finding in self.check.check(self.root).violations},
        )


class AllowlistRules(Fixture):
    def test_allowlist_is_never_rewritten_by_the_checker(self):
        registry = self.root / "scripts/legacy_boundary_allowlist.json"
        # Noncanonical whitespace exposes even a rewrite with unchanged entries.
        registry.write_bytes(b'{ "schema": 1, "exceptions" : [] }\n\n')
        original = registry.read_bytes()
        for source, expected in (("", 0), ("use openscl4_lib::OpenSCQ30Session;", 1)):
            with self.subTest(expected=expected):
                write(self.root, "cli/src/cli/device.rs", source)
                result = subprocess.run(
                    [sys.executable, "-B", str(SCRIPT), "--root", str(self.root), "--check"],
                    capture_output=True,
                    text=True,
                )
                self.assertEqual(expected, result.returncode, result.stdout + result.stderr)
                self.assertEqual(original, registry.read_bytes())

    def test_unlisted_file_is_rejected_and_listed_file_is_bounded(self):
        relative = "desktop/src/bindings/app_catalog.rs"
        write(self.root, relative, "use openscl4_lib::OpenSCQ30Session;\n")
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
        relative = "desktop/src/bindings/app_catalog.rs"
        write(
            self.root,
            relative,
            "use openscl4_lib::OpenSCQ30Session;\n"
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
        relative = "desktop/src/bindings/app_catalog.rs"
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

    def test_missing_file_with_unused_allowance_does_not_fail(self):
        write_allowlist(
            self.root,
            [
                {
                    "path": "desktop/src/bindings/removed.rs",
                    "rule": "legacy-session",
                    "target": "OpenSCQ30Session",
                    "max": 1,
                    "category": "release-catalog",
                    "reason": "cleanup removed the file and left the allowance for manual pruning",
                }
            ],
        )
        result = self.check.check(self.root)
        self.assertEqual([], result.violations)
        self.assertEqual(1, len(result.unused))

    def test_different_symbol_in_an_allowed_file_fails(self):
        relative = "desktop/src/bindings/app_catalog.rs"
        write(self.root, relative, "use openscl4_lib::OpenSCQ30Device;\n")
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


class AreaCoverage(Fixture):
    def test_file_list_includes_each_checked_source_and_manifest_once(self):
        result = subprocess.run(
            [sys.executable, "-B", str(SCRIPT), "--root", str(self.root), "--check", "--list-files"],
            capture_output=True,
            text=True,
        )
        self.assertEqual(0, result.returncode, result.stderr)
        self.assertEqual(
            sorted([*PROTECTED_FIXTURE_FILES, *PROTECTED_FIXTURE_MANIFESTS]),
            result.stdout.splitlines(),
        )

    def test_missing_bindings_fails_even_with_other_desktop_sources(self):
        write(self.root, "desktop/src/main.rs", "fn main() {}\n")
        (self.root / "desktop/src/bindings").rename(self.root / "desktop/src/other")
        with self.assertRaisesRegex(self.check.ConfigError, "desktop/src/bindings"):
            self.check.check(self.root)

    def test_explicit_path_uses_module_depth_for_relative_controller_import(self):
        relative = "desktop/src/bindings/nested/adapter.rs"
        write(
            self.root, "desktop/src/lib.rs",
            '#[path = "bindings/nested/adapter.rs"]\npub(crate) mod adapter;\n',
        )
        violations = self.violations(relative, "use super::controller::Command;\n")
        self.assert_violation(violations, relative, 1, "controller::Command")

    def test_explicit_module_spelling_cannot_hide_a_relative_controller_import(self):
        relative = "desktop/src/bindings/nested/adapter.rs"
        for declaration in (
            '#[path = "bindings/nested/adapter.rs"] mod r#type;',
            '#[path = "bindings/nested/adapter.rs"] mod λ;',
            '#[path = "bindings/nested/adapter.rs"] pub(crate)mod sample;',
            '#[r#path = "bindings/nested/adapter.rs"] mod x;',
            '#[path = r"bindings/nested/adapter.rs"] mod x;',
            '#[path = r#"bindings/nested/adapter.rs"#] mod x;',
            '#[r#path = r##"bindings/nested/adapter.rs"##] mod r#type;',
        ):
            with self.subTest(declaration=declaration):
                write(self.root, "desktop/src/lib.rs", declaration + "\n")
                violations = self.violations(relative, "use super::controller::Command;\n")
                self.assert_violation(violations, relative, 1, "controller::Command")

    def test_unparsed_path_attribute_fails_closed(self):
        write(self.root, "desktop/src/lib.rs", '#[path = "bindings/nested/adapter.rs"] mod ;\n')
        with self.assertRaisesRegex(self.check.ConfigError, "unresolved.*adapter.rs"):
            self.check.check(self.root)

    def test_explicit_file_loads_its_ordinary_child_from_the_same_directory(self):
        write(
            self.root, "desktop/src/lib.rs",
            '#[path = "bindings/nested/adapter.rs"] mod feature;\n',
        )
        write(self.root, "desktop/src/bindings/nested/adapter.rs", "mod child;\n")
        relative = "desktop/src/bindings/nested/child.rs"
        violations = self.violations(relative, "use super::super::controller::Command;\n")
        self.assert_violation(violations, relative, 1, "controller::Command")

    def test_window_backend_relative_reexport_uses_its_declared_module(self):
        backend = "desktop/src/bindings/window_backend.rs"
        window = "desktop/src/bindings/window.rs"
        write(
            self.root, window,
            '#[path = "window_backend.rs"] mod backend;\n'
            "use self::backend::OldCommand;\n",
        )
        violations = self.violations(
            backend,
            "use super::super::controller::Local;\n"
            "pub use super::super::super::controller::Command as OldCommand;\n",
        )
        self.assert_violation(violations, backend, 2, "controller::Command")
        self.assert_violation(violations, window, 2, "controller::Command")
        self.assertEqual(len(violations), 2)

    def test_explicit_inline_directory_carries_depth_to_nested_test_modules(self):
        write(
            self.root, "desktop/src/bindings/window.rs",
            '#[cfg(test)]\n#[path = "tests"]\nmod tests { mod acceptance; }\n',
        )
        write(self.root, "desktop/src/bindings/tests/acceptance.rs", "mod settings;\n")
        relative = "desktop/src/bindings/tests/acceptance/settings.rs"
        violations = self.violations(
            relative, "use super::super::super::super::super::controller::Command;\n"
        )
        self.assert_violation(violations, relative, 1, "controller::Command")

    def test_unscanned_explicit_file_fails_closed(self):
        write(self.root, "desktop/src/lib.rs", '#[path = "../other.rs"] mod alternate;\n')
        write(self.root, "desktop/other.rs", "use crate::controller::Command;\n")
        with self.assertRaisesRegex(self.check.ConfigError, "other.rs"):
            self.check.check(self.root)

    def test_move_to_another_desktop_module_cannot_hide_a_retired_dependency(self):
        relative = "desktop/src/bindings/renamed.rs"
        write(self.root, relative, "use crate::controller::Command;\n")
        self.assertTrue(any(item.path == relative for item in self.check.check(self.root).violations))

    def test_every_protected_area_is_present_and_scanned(self):
        result = self.check.check(self.root)
        self.assertGreater(result.checked_files, 0)
        self.assertEqual([], result.violations)
        for area in self.check.PROTECTED_AREAS:
            self.assertIn(area.rstrip("/"), result.occurrences_by_area)

    def test_missing_protected_area_fails_closed(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            write_allowlist(root, [])
            populate_workspace(root, skip_areas=("android/src/",))
            with self.assertRaises(self.check.ConfigError):
                self.check.check(root)

    def test_empty_protected_area_fails_closed(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            write_allowlist(root, [])
            populate_workspace(root, skip_areas=("android/src/",))
            (root / "android/src").mkdir(parents=True)
            with self.assertRaises(self.check.ConfigError):
                self.check.check(root)

    def test_missing_protected_manifest_fails_closed(self):
        for manifest in ("desktop/Cargo.toml", "core/crates/fixture/Cargo.toml", "transports/fixture/Cargo.toml"):
            with self.subTest(manifest=manifest):
                with tempfile.TemporaryDirectory() as directory:
                    root = Path(directory)
                    write_allowlist(root, [])
                    populate_workspace(root, skip_manifests=(manifest,))
                    with self.assertRaises(self.check.ConfigError):
                        self.check.check(root)


class RepositoryAndCI(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.module = load_module()

    def test_repository_check_is_green(self):
        result = self.module.check(ROOT)
        self.assertEqual([], result.violations)
        self.assertGreater(result.checked_files, 0)
        for area in self.module.PROTECTED_AREAS:
            self.assertTrue((ROOT / area).is_dir(), area)
            self.assertIn(area.rstrip("/"), result.occurrences_by_area)

    def test_desktop_bindings_crate_app_coupling_is_explicit_review_surface(self):
        docstring = SCRIPT.read_text(encoding="utf-8")
        self.assertIn("crate::app", docstring)
        self.assertTrue(
            any("crate::app" in entry["target"] for entry in self.module.REVIEW_ONLY_DEPENDENCIES)
        )

    def test_repository_has_no_remaining_legacy_exceptions(self):
        data = json.loads(ALLOWLIST.read_text(encoding="utf-8"))
        self.assertEqual(1, data["schema"])
        self.assertEqual([], data["exceptions"])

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

    def test_lint_workflow_runs_the_check_on_all_pull_requests(self):
        workflow = (ROOT / ".github/workflows/lint.yml").read_text(encoding="utf-8")
        self.assertIn("scripts/legacy_boundary_check.py --check", workflow)
        triggers = parse_workflow_triggers(workflow)
        self.assertIn("pull_request", triggers)
        options = triggers["pull_request"]
        self.assertNotIn("paths", options)
        self.assertNotIn("paths-ignore", options)
        branches = options.get("branches")
        if branches is not None:
            self.assertIn('"**"', branches.replace("'", '"'))
        for key in ("paths", "paths-ignore"):
            with self.subTest(filter=key):
                mutated = workflow.replace(
                    '  pull_request:\n    branches: ["**"]',
                    '  pull_request:\n    branches: ["**"]\n    '
                    + key
                    + ': ["scripts/**"]',
                )
                self.assertNotEqual(
                    workflow, mutated, "workflow trigger shape changed; update this test"
                )
                options_mutated = parse_workflow_triggers(mutated)["pull_request"]
                self.assertIn(key, options_mutated)
                self.assertIn('["scripts/**"]', options_mutated[key])


if __name__ == "__main__":
    unittest.main()
