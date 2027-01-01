"""Contract checks for the active client names and visible profile exchange."""

import re
import unittest
from pathlib import Path
from xml.etree import ElementTree

ROOT = Path(__file__).resolve().parents[2]
ANDROID = ROOT / "android/app/src/main"
PACKAGE = ANDROID / "java/io/github/sckrat/openscl4"
DESKTOP = ROOT / "desktop"
PROFILE_FILE = "openscl4-equalizer-profiles.json"


def android_value(locale, resource_file, name):
    directory = "values" if locale == "en" else f"values-{locale}"
    root = ElementTree.parse(ANDROID / "res" / directory / resource_file).getroot()
    return root.find(f"./*[@name='{name}']")


class ClientSurfaceNamesTest(unittest.TestCase):
    def test_android_user_text_uses_current_name_except_upstream_attribution(self):
        for path in (ANDROID / "res").glob("values*/*.xml"):
            for resource in ElementTree.parse(path).getroot():
                name = resource.get("name")
                if name == "upstream_project_link":
                    self.assertIn("https://github.com/Oppzippy/OpenSCQ30", "".join(resource.itertext()))
                    continue
                text = "".join(resource.itertext())
                with self.subTest(path=path.name, name=name):
                    self.assertNotRegex(text, r"(?i)OpenSCQ30|OpenSCQ4|\bpilot\b")

    def test_update_notice_preserves_all_existing_locales_and_changelog(self):
        filenames = (ANDROID / "res").glob("values*/strings.xml")
        notices = {}
        for file in filenames:
            node = ElementTree.parse(file).getroot().find("./string[@name='version_2_breaking_changes']")
            if node is not None:
                notices[file.parent.name] = "".join(node.itertext())
        self.assertEqual(set(notices), {
            "values", "values-arz", "values-de", "values-es", "values-in", "values-iw",
            "values-ko", "values-pt-rBR", "values-ru", "values-tr", "values-uk",
        })
        for locale, notice in notices.items():
            with self.subTest(locale=locale):
                self.assertRegex(notice, r"<h1>[^<]*OpenSCL4[^<]*</h1>")
                self.assertIn("https://github.com/SckraT/OpenSCL4/blob/master/CHANGELOG.md", notice)
                self.assertNotIn("<ul>", notice, "obsolete instructions on lost presets and removed detection")
        self.assertNotIn("must be re-created", notices["values"])
        self.assertNotIn("создать заново", notices["values-ru"])

    def test_profile_suggestion_is_the_same_in_both_clients(self):
        android = (PACKAGE / "ui/sound/SoundEqualizerProfiles.kt").read_text(encoding="utf-8")
        desktop = (DESKTOP / "src/bindings/app_transfer.rs").read_text(encoding="utf-8")
        self.assertIn(f'EXPORT_FILE_NAME = "{PROFILE_FILE}"', android)
        self.assertIn(f'EXPORT_FILE_NAME: &str = "{PROFILE_FILE}"', desktop)
        self.assertIn('openLauncher.launch(arrayOf("*/*"))', android)
        self.assertIn('.add_filter("*", &["*"])', desktop)

    def test_notification_and_widget_use_the_renamed_icon(self):
        icon = ANDROID / "res/drawable/openscl4_logo_foreground.xml"
        self.assertTrue(icon.is_file())
        ElementTree.parse(icon)
        for relative in (
            "features/autoconnect/AutoConnectService.kt",
            "features/modular/ModularDeviceNotification.kt",
            "widget/SettingWidget.kt",
        ):
            with self.subTest(relative=relative):
                self.assertIn("R.drawable.openscl4_logo_foreground", (PACKAGE / relative).read_text(encoding="utf-8"))
        self.assertFalse((ANDROID / "res/drawable/openscq30_logo_foreground.xml").exists())

    def test_shared_setting_names_are_consistent_in_en_and_ru(self):
        expected = {
            "en": {
                "ambient-sound-mode": "Sound mode",
                "preset-profile": "Factory presets",
                "dual-connections": "Multipoint",
                "dual-connections-devices": "Sources",
            },
            "ru": {
                "ambient-sound-mode": "Режим звука",
                "preset-profile": "Заводские пресеты",
                "dual-connections": "Многоточечное подключение",
                "dual-connections-devices": "Источники",
            },
        }
        for locale, settings in expected.items():
            catalog = (ROOT / f"lib/i18n/{locale}/openscl4-lib.ftl").read_text(encoding="utf-8")
            for key, label in settings.items():
                with self.subTest(locale=locale, key=key):
                    self.assertRegex(catalog, rf"(?m)^{re.escape(key)} = {re.escape(label)}$")

    def test_profile_and_applied_preset_labels_are_distinct(self):
        for locale, profile_label, applied_label, match_label in (
            ("en", "Equalizer profiles", "Last applied preset", "Matches current settings"),
            ("ru", "Профили эквалайзера", "Последний применённый пресет", "Совпадает с текущими настройками"),
        ):
            with self.subTest(locale=locale):
                self.assertEqual(android_value(locale, "sound_profile_strings.xml", "sound_profile_saved_profiles").text, profile_label)
                self.assertEqual(android_value(locale, "sound_preset_strings.xml", "sound_preset_last_applied").text, applied_label)
                self.assertEqual(android_value(locale, "sound_preset_strings.xml", "sound_preset_matches").text, match_label)
        for path in (DESKTOP / "translations").glob("*/LC_MESSAGES/*.po"):
            text = path.read_text(encoding="utf-8")
            self.assertIn('msgid "Last applied preset"', text, path)
            self.assertIn('msgid "Equalizer profiles"', text, path)
        for locale, expected_forms in (("en", {"one", "other"}), ("ru", {"one", "few", "many", "other"})):
            node = android_value(locale, "sound_profile_strings.xml", "sound_profile_legacy_found")
            self.assertEqual({item.get("quantity") for item in node}, expected_forms)
            for item in node:
                self.assertIn("%d", item.text)
