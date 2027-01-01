"""Check the product-line counter referenced by `docs/history/archive.md#deduplication`.

The baseline numbers are only comparable between waves while the counting rules stay the same, so the
rules of `scripts/dedup_metrics.py` are pinned here: what counts as a product line, how a test module
is excluded, and which files the areas cover.
"""

import contextlib
import importlib.util
import io
import sys
import tempfile
import unittest
import unittest.mock
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "scripts/dedup_metrics.py"

SPEC = importlib.util.spec_from_file_location("dedup_metrics", SCRIPT)
dedup_metrics = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = dedup_metrics
SPEC.loader.exec_module(dedup_metrics)


def write(root: Path, relative: str, text: str) -> Path:
    path = root / relative
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")
    return path


class ProductLineTest(unittest.TestCase):
    def test_expanded_report_covers_all_clients_without_overlap(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for path in ("core/crates/x.rs", "lib/src/lib.rs", "desktop/src/main.rs",
                         "desktop/src/bindings/window.rs", "desktop/src/bindings/window_backend.rs",
                         "desktop/ui/app.slint", "android/src/lib.rs",
                         "android/app/src/main/App.kt", "cli/src/main.rs", "transports/mock/a.rs"):
                write(root, path, "// product\n\n")
            write(root, "desktop/src/bindings/tests/acceptance.rs", "fn test() {}\n")
            report = dedup_metrics.measure(root)
            self.assertEqual(len(report), 8)
            self.assertEqual(sum(area.product_lines for area in report.values()), 20)
            self.assertEqual(report["desktop/src"].source_files, 4)
            self.assertEqual(report["desktop/src"].test_files, 1)
            (root / "desktop/src/bindings").rename(root / "desktop/src/other")
            with self.assertRaisesRegex(ValueError, "desktop/src/bindings"):
                dedup_metrics.measure(root)
            (root / "desktop/src").rename(root / "desktop/other")
            with self.assertRaisesRegex(ValueError, "desktop/src"):
                dedup_metrics.measure(root)

    def test_blank_and_comment_lines_count_as_physical_product_lines(self):
        with tempfile.TemporaryDirectory() as directory:
            path = write(
                Path(directory),
                "source.rs",
                "fn product() {}\n\n// a line comment\n/* a block comment */\n",
            )
            self.assertEqual(dedup_metrics.product_line_count(path), 4)

    def test_an_inline_cfg_test_module_is_excluded_with_its_attribute(self):
        text = (
            "fn product() {}\n"
            "\n"
            "#[cfg(test)]\n"
            "mod tests {\n"
            "    #[test]\n"
            "    fn check() {}\n"
            "}\n"
            "\n"
            "fn after() {}\n"
        )
        with tempfile.TemporaryDirectory() as directory:
            path = write(Path(directory), "source.rs", text)
            flags = dedup_metrics.product_line_flags(text)
            self.assertEqual(len(flags), len(text.splitlines()))
            self.assertEqual(dedup_metrics.product_line_count(path), 4)
            self.assertTrue(flags[0])
            self.assertFalse(flags[2])
            self.assertFalse(flags[6])
            self.assertTrue(flags[8])

    def test_a_cfg_test_item_that_ends_with_a_semicolon_is_excluded(self):
        text = (
            "fn product() {}\n"
            "#[cfg(test)]\n"
            "use std::sync::Arc;\n"
            "fn after() {}\n"
        )
        with tempfile.TemporaryDirectory() as directory:
            path = write(Path(directory), "source.rs", text)
            self.assertEqual(dedup_metrics.product_line_count(path), 2)

    def test_a_conditional_test_attribute_stays_product_code(self):
        text = (
            '#[cfg(any(target_os = "linux", test))]\n'
            "fn platform() {}\n"
            "fn later() {}\n"
        )
        with tempfile.TemporaryDirectory() as directory:
            path = write(Path(directory), "source.rs", text)
            self.assertEqual(dedup_metrics.product_line_count(path), 3)

    def test_a_test_module_body_is_matched_through_literals(self):
        # A stray brace in a string, a raw string, a char literal or a lifetime must not end the module
        # early; otherwise the lines after the real close brace would be counted as product code.
        text = (
            "fn product() {}\n"
            "#[cfg(test)]\n"
            "mod tests {\n"
            "    fn check<'a>(value: &'a str) {\n"
            "        let close = '}';\n"
            "        let text = format!(\"{value}\");\n"
            "        let raw = r#\"a } brace\"#;\n"
            "        assert!(!text.is_empty() && raw.is_empty() == false);\n"
            "    }\n"
            "}\n"
        )
        with tempfile.TemporaryDirectory() as directory:
            path = write(Path(directory), "source.rs", text)
            self.assertEqual(dedup_metrics.product_line_count(path), 1)

    def test_module_candidates_follow_rust_module_layout(self):
        candidates = dedup_metrics.module_candidates(Path("crate/src/mod.rs"), "tests")
        self.assertEqual(
            [path.as_posix() for path in candidates],
            ["crate/src/tests.rs", "crate/src/tests/mod.rs"],
        )
        candidates = dedup_metrics.module_candidates(Path("crate/src/feature.rs"), "fixture")
        self.assertEqual(
            [path.as_posix() for path in candidates],
            ["crate/src/feature/fixture.rs", "crate/src/feature/fixture/mod.rs"],
        )


class AreaMetricsTest(unittest.TestCase):
    def test_tests_directory_and_external_test_modules_are_not_product_files(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            write(root, "core/crates/product.rs", "fn product() {}\n")
            write(root, "core/crates/mod.rs", "#[cfg(test)]\nmod fixture;\n")
            write(root, "core/crates/fixture.rs", "fn fixture() {}\n")
            write(root, "core/crates/tests/integration.rs", "fn integration() {}\n")
            metrics = dedup_metrics.area_metrics(root, "core/crates", (".rs",))
            self.assertEqual(metrics.source_files, 4)
            self.assertEqual(metrics.product_files, 1)
            self.assertEqual(metrics.test_files, 3)
            self.assertEqual(metrics.files, {"core/crates/product.rs": 1})
            self.assertEqual(metrics.physical_lines, 5)
            self.assertEqual(metrics.product_lines, 1)

    def test_the_report_covers_every_documented_area(self):
        metrics = dedup_metrics.measure(ROOT)
        self.assertEqual(set(metrics), set(dedup_metrics.AREAS))
        for name, area in metrics.items():
            with self.subTest(area=name):
                self.assertGreater(area.source_files, 0)
                self.assertGreater(area.product_files, 0)
                self.assertGreater(area.product_lines, 0)
                self.assertEqual(area.product_files + area.test_files, area.source_files)

    def test_the_command_line_prints_every_area_and_the_total(self):
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            with unittest.mock.patch.object(sys, "argv", ["dedup_metrics"]):
                self.assertEqual(dedup_metrics.main(), 0)
        report = output.getvalue()
        for name in dedup_metrics.AREAS:
            self.assertIn(name, report)
        self.assertIn("total", report)


if __name__ == "__main__":
    unittest.main()
