"""Check the line icon catalog shared by Slint windows and the tray."""

import re
import unittest
from pathlib import Path


UI = Path(__file__).resolve().parents[2] / "desktop/ui"


class IconTests(unittest.TestCase):
    def test_icon_catalog_and_svg_files_have_consumers(self):
        catalog = (UI / "icons.slint").read_text(encoding="utf-8")
        properties = set(re.findall(r"property\s*<image>\s+([\w-]+)", catalog))
        sources = "\n".join(path.read_text(encoding="utf-8") for path in UI.rglob("*.slint"))
        used = set(re.findall(r"\bIcons\.([\w-]+)", sources))
        self.assertSetEqual(properties, used)

        # The application icon also has direct consumers outside the line icon catalog.
        assets = set(re.findall(r'@image-url\("(?:\.\./)*icons/([^"]+\.svg)"\)', sources))
        self.assertSetEqual({path.name for path in (UI / "icons").glob("*.svg")}, assets)
