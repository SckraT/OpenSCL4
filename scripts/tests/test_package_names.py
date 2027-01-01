"""Negative cases for packaged resources, native strings, command output and paths."""

import sys
import tempfile
import unittest
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import check_package_names as check


class PackageNamesTest(unittest.TestCase):
    def test_binary_names_and_wide_strings(self):
        for word in check.NAMES:
            for enc in check.ENCODINGS:
                with self.subTest(word=word, encoding=enc), self.assertRaises(ValueError):
                    check.check_bytes("app", b"\xff\0" + word.upper().encode(enc) + b"\0\xff")

    def test_credit_is_case_sensitive_and_cannot_cover_a_second_hit(self):
        for bad in (check.URL.lower(), check.URL * 2, check.URL + " " + check.NAMES[1]):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                check.check_bytes("app", bad.encode(), (check.URL,))
        check.check_bytes("app", check.URL.encode(), (check.URL,))

    def test_payload_cannot_reuse_a_credit_in_a_new_location(self):
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work)
            program = folder / "openscl4.exe"
            for bad in (f"{check.UPSTREAM}ActiveSetting", f"Error: {check.UPSTREAM}Database not found",
                        f"Old{check.UPSTREAM}", f"{check.URL}Renamed"):
                program.write_bytes(bad.encode())
                with self.assertRaises(ValueError):
                    check.check_files(folder)
            program.write_bytes(" ".join(check.DESKTOP_CREDITS).encode())
            check.check_files(folder)
            (folder / "log").write_bytes(check.URL.encode())
            with self.assertRaises(ValueError):
                check.check_files(folder)

    def test_only_the_installer_copyright_record_is_allowed(self):
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work)
            program = folder / "unins000.exe"
            credit = f"LegalCopyright\0Based on {check.UPSTREAM}, © Kyle Scheuing and contributors"
            program.write_bytes((credit + "   \0").encode("utf-16-le"))
            check.check_files(folder)
            for bad in (credit + "Renamed\0", credit + " \0" + check.UPSTREAM, credit.replace("LegalCopyright", "Title")):
                program.write_bytes(bad.encode("utf-16-le"))
                with self.assertRaises(ValueError):
                    check.check_files(folder)

    def test_compressed_apk_entries_are_checked_in_context(self):
        with tempfile.TemporaryDirectory() as work:
            apk = Path(work) / "app.apk"
            content = {
                "AndroidManifest.xml": b"id",
                "classes.dex": (check.EXPORT + "\0\x38" + check.CHANNELS[0] + "\0").encode(),
                "resources.arsc": f"<a href={check.URL}>{check.UPSTREAM}</a>".encode("utf-16-le"),
                "lib/x86/libopenscl4_android.so": (check.DATABASE + "openscl4.sqlite").encode(),
            }
            for mutation in (
                {}, {f"res/{check.NAMES[0].upper()}.png": b""},
                {"res/text": check.DATABASE.encode()},
                {"classes2.dex": check.NAMES[0].encode()},
                {"classes2.dex": (check.CHANNELS[0] + "Renamed").encode()},
                {"classes2.dex": ("Prefix" + check.CHANNELS[0]).encode()},
                {"lib/x86/libopenscl4_android.so": (check.DATABASE + ".log").encode()},
                {"AndroidManifest.xml": check.NAMES[1].encode("utf-16-le")},
                {"resources.arsc": check.URL.encode()}, {"classes.dex": b"no export"},
            ):
                with self.subTest(mutation=mutation):
                    with zipfile.ZipFile(apk, "w", zipfile.ZIP_DEFLATED) as out:
                        for name, data in (content | mutation).items():
                            out.writestr(name, data)
                    if mutation:
                        with self.assertRaises(ValueError):
                            check.check_apk(apk)
                    else:
                        check.check_apk(apk)
