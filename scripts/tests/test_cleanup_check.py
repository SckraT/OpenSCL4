"""Exercise the change gate on two independent snapshots, including binary paths."""

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import cleanup_check as check
from dedup_metrics import AREAS


class CleanupCheckTest(unittest.TestCase):
    def setUp(self):
        self.files = {f"{area}/source{suffix}": b"// content\n" for area, suffix in AREAS.items()}

    def test_inventory_counts_a_path_once_and_checks_binary_metadata(self):
        first, second = check.NAMES
        data = {
            f"docs/{first.upper()}.md": second.upper().encode(),
            "binary.png": b"\x00" + first.encode(),
            f"tests/{second}.bin": b"\xff",
        }
        report = check.snapshot(self.files | data)
        self.assertEqual(report.counts(), {first: 2, second: 2, "union": 3})
        self.assertEqual(report.counts("docs")["union"], 1)
        self.assertEqual(report.counts("tests")["union"], 1)
        self.assertEqual(report.counts("active")["union"], 1)

    def test_new_path_and_added_line_fail_even_when_total_drops(self):
        word = check.NAMES[0]
        before = self.files | {"old.txt": (word + "\n").encode() * 2, "gone.txt": word.encode()}
        for additions in ({f"{word}.bin": b"\x00"}, {"old.txt": f"new {word}".encode()}):
            with self.subTest(additions=additions):
                after = self.files | additions
                self.assertTrue(check.violations(check.snapshot(before), check.snapshot(after)))

    def test_existing_references_do_not_become_a_permanent_baseline(self):
        for word in check.NAMES:
            for path, contents in (
                (f"assets/{word.upper()}.png", b"\0"),
                ("values/strings.xml", f"<string>{word.upper()}</string>".encode("utf-16")),
                ("custom.rc", word.encode("utf-16-le")),
                ("custom.rc", word.encode("utf-16-be")),
                ("custom.rc", b"\xff" + word.encode()),
                ("custom.rc", b"\x00" + word.encode()),
                ("Cargo.toml", f'path = "../{word}"'.encode()),
                ("src/widget.kt", f"val {word.title()}Name = 1".encode()),
            ):
                with self.subTest(path=path):
                    tree = check.snapshot(self.files | {path: contents})
                    self.assertTrue(check.violations(tree, tree))

    def test_a_forbidden_path_cannot_be_approved_as_attribution(self):
        path = f"doc/{check.NAMES[1]}.md"
        tree = check.snapshot(self.files | {path: b"origin"})
        tree.exceptions[path] = dict(owner="docs", reason="credit", review="on removal",
                                     sha256=tree.digest(path))
        self.assertTrue(check.name_errors(tree))

    def test_reviewed_test_literal_cannot_move_into_live_code_in_the_same_file(self):
        path = "desktop/src/entry.rs"
        body = f'fn example() {{ run("{check.NAMES[0]}") }}'
        before = check.snapshot(self.files | {path: ("#[cfg(test)]\n" + body).encode()})
        after = check.snapshot(self.files | {path: body.encode()})
        before.exceptions[path] = dict(owner="tests", reason="negative", review="on removal",
                                       sha256=before.digest(path))
        after.exceptions = before.exceptions
        self.assertEqual(check.name_errors(before), [])
        self.assertTrue(check.name_errors(after))

    def test_move_outside_the_counted_sources_is_not_a_reduction(self):
        before = self.files | {"desktop/src/window.rs": b"fn window() {}"}
        after = self.files | {"outside/window.rs": b"fn window() {}"}
        self.assertTrue(check.violations(check.snapshot(before), check.snapshot(after)))

    def test_move_into_unmeasured_test_or_build_code_is_reported(self):
        for src, dst in [
            ("desktop/src/win.rs", "desktop/tests/win.rs"),
            ("cli/src/scenario.rs", "cli/tests/scenario.rs"),
            ("desktop/src/win.rs", "android/buildSrc/src/win.rs"),
            ("android/app/src/main/Win.kt", "android/app/src/test/foo/Win.kt"),
            ("lib/src/worker.rs", "lib/tests/worker.rs"),
            ("lib/src/worker.rs", "lib/shared/worker.rs"),
        ]:
            with self.subTest(dst=dst):
                body = b"// previously measured source"
                before = check.snapshot(self.files | {src: body})
                moved = check.snapshot(self.files | {dst: body})
                self.assertTrue(check.violations(before, moved))

    def test_a_runtime_module_cannot_hide_behind_an_include_or_an_edited_move_to_tests(self):
        body = b'pub fn title() -> &\'static str { "A // B" }\n'
        before = check.snapshot(self.files | {
            "desktop/src/lib.rs": b"pub mod inventory;\n",
            "desktop/src/inventory.rs": body,
        })
        for path, moved in [
            ("support/inventory.inc", body),
            ("support/inventory", body + b"\n"),
            ("tests/inventory.rs", b"// moved\n" + body),
            ("tests/inventory.rs", body.replace(b"title()", b"title ( /* note */ )")),
        ]:
            with self.subTest(path=path, moved=moved):
                after = check.snapshot(self.files | {
                    "desktop/src/lib.rs": f'#[path = "../{path}"] pub mod inventory;\n'.encode(),
                    f"desktop/{path}": moved,
                })
                self.assertEqual(check.violations(before, after), [
                    f"Product source moved out of coverage: desktop/src/inventory.rs -> desktop/{path}"
                ])

    def test_original_path_can_remain_as_a_stub_after_a_move(self):
        source = "desktop/src/inventory.rs"
        body = b"pub fn inventory() -> usize { 42 }\n"
        before = check.snapshot(self.files | {source: body})
        for stub in (b'include!("../support/inventory.inc");\n', b"", b"pub mod replacement;\n"):
            with self.subTest(stub=stub):
                after = check.snapshot(self.files | {
                    source: stub, "desktop/support/inventory.inc": body,
                })
                self.assertEqual(check.violations(before, after), [
                    f"Product source moved out of coverage: {source} -> desktop/support/inventory.inc"
                ])

    def test_reformatting_a_live_source_and_adding_a_fixture_is_not_a_move(self):
        source = "desktop/src/inventory.rs"
        body = b"pub fn inventory() -> usize { 42 }\n"
        before = check.snapshot(self.files | {source: body})
        after = check.snapshot(self.files | {
            source: b"// still here\n" + body, "fixtures/example.inc": body,
        })
        self.assertEqual(check.violations(before, after), [])

    def test_unrelated_test_or_existing_copy_does_not_count_as_a_move(self):
        body = b'pub fn title() -> &\'static str { "A // B" }\n'
        existing = self.files | {"fixtures/example.inc": body}
        before = check.snapshot(existing | {"desktop/src/inventory.rs": body})
        after = check.snapshot(existing | {
            "desktop/tests/inventory.rs": body.replace(b"A // B", b"A // C"),
            "desktop/tests/another.rs": body.replace(b"A // B", b"A//B"),
        })
        self.assertEqual(check.violations(before, after), [])

    def test_genuinely_new_test_stays_allowed(self):
        for path in ("desktop/tests/check.rs", "cli/tests/scenario_check.rs", "cli/tests/scenario_check/disconnect.rs"):
            with self.subTest(path=path):
                after = self.files | {path: b"#[test]\nfn works() {}"}
                self.assertEqual(check.violations(check.snapshot(self.files), check.snapshot(after)), [])

    def test_exception_accepts_only_reviewed_lines_in_the_named_file(self):
        name = "docs/history.md"
        word = check.NAMES[1].encode()
        current = check.snapshot(self.files | {name: word})
        current.exceptions[name] = dict(owner="docs", reason="credit", review="on removal",
                                        sha256=current.digest(name))
        base = check.snapshot(self.files)
        self.assertEqual(check.violations(base, current), [])
        current.matches[name][word.decode()] += 1
        self.assertTrue(check.violations(base, current))
        del current.matches[name]
        self.assertTrue(check.violations(base, current))

    def test_no_source_files_in_an_area_is_an_error(self):
        del self.files["cli/src/source.rs"]
        with self.assertRaisesRegex(ValueError, "cli/src"):
            check.snapshot(self.files)
