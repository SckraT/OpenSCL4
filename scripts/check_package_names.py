"""Check the unpacked release payload, APK entries and observable command output."""

import argparse
import json
import os
import re
import subprocess
import tempfile
import zipfile
from pathlib import Path

from cleanup_check import NAMES

UPSTREAM = "OpenSCQ30"
URL = f"https://github.com/Oppzippy/{UPSTREAM}"
DESKTOP_CREDITS = (URL + "/", f"“{UPSTREAM}”")
ENCODINGS = ("utf-8", "utf-16-le", "utf-16-be")
# One occurrence per literal, per payload. Never strip a pattern from a whole file.
OLD_PACKAGE = f"com.oppzippy.{UPSTREAM.lower()}"
CHANNELS = (
    f"{OLD_PACKAGE}.notification.DeviceServiceChannel",
    f"{OLD_PACKAGE}.notification.AutoConnectChannel",
    f"{OLD_PACKAGE}.widget.InitializePinnedSettingWidget",
)
DATABASE = f"{UPSTREAM.lower()}_lib.sqlite"
EXPORT = "openscl4-equalizer-profiles.json"


def clean_name(path: str):
    if any(word in path.lower() for word in NAMES):
        raise ValueError(f"Retired name in path: {path}")


def check_bytes(label: str, data: bytes, exceptions=()):
    clean_name(label)
    folded = data.lower()
    needles = [word.encode(enc) for word in NAMES for enc in ENCODINGS]
    if not any(token in folded for token in needles):
        return
    for literal in exceptions:
        for enc in ENCODINGS:
            token = literal.encode(enc)
            if token in data:
                data = data.replace(token, b" ", 1)
                break
    folded = data.lower()
    if any(token in folded for token in needles):
        raise ValueError(f"Retired name in {label}")


# A short ASCII DEX string_data_item starts with a single ULEB128 length byte
# and ends with a zero. Do not waive a channel ID inside another class name.
DEX_INPUTS = tuple(chr(len(value)) + value + "\0" for value in CHANNELS)


def check_apk(path: Path):
    clean_name(path.name)
    with zipfile.ZipFile(path) as apk:
        members = apk.namelist()
        if len(set(members)) != len(members) or not {"AndroidManifest.xml", "classes.dex", "resources.arsc"} <= set(members):
            raise ValueError("Missing or duplicate APK entries")
        found_export = False
        for entry in apk.infolist():
            name = entry.filename
            data = apk.read(entry)
            allowed = ()
            if name == "resources.arsc":
                allowed = (f"<a href={URL}>{UPSTREAM}</a>",)
            elif re.fullmatch(r"classes\d*\.dex", name):
                allowed = DEX_INPUTS
                found_export |= EXPORT.encode() in data
            elif re.fullmatch(r"lib/(?:arm64-v8a|armeabi-v7a|x86|x86_64)/libopenscl4_android\.so", name):
                # The pinned Rust build pools the previous and current filenames.
                allowed = (DATABASE + "openscl4.sqlite",)
            check_bytes(name, data, allowed)
        if not found_export:
            raise ValueError("Missing profile export filename in Android code")


def check_inno(path: Path):
    # Inno copies the padded VERSIONINFO field into its uninstaller too.
    credit = f"LegalCopyright\0Based on {UPSTREAM}, © Kyle Scheuing and contributors"
    data = path.read_bytes()
    record = credit.encode("utf-16-le")
    tail = data.partition(record)[2]
    if not tail or not re.match(rb"(?: \x00)*\x00\x00", tail):
        raise ValueError(f"Unexpected installer credit in {path.name}")
    check_bytes(path.name, data.replace(record, b" ", 1))


def check_files(root: Path):
    clean_name(root.name)
    for path in root.rglob("*"):
        name = path.relative_to(root).as_posix()
        clean_name(name)
        if path.is_symlink():
            clean_name(os.readlink(path))
            continue
        if not path.is_file():
            continue
        allowed = ()
        if name == "unins000.exe":
            check_inno(path)
            continue
        if name in ("openscl4.exe", "usr/bin/openscl4"):
            allowed = DESKTOP_CREDITS
        elif name == "usr/share/doc/openscl4/README.md":
            allowed = (f"Based on {UPSTREAM} by Kyle Scheuing and contributors: {URL}",)
        elif name == "DEBIAN/control":
            allowed = (f" It is based on {UPSTREAM} and uses a shared Rust device library.",)
        check_bytes(name, path.read_bytes(), allowed)


def check_command(path: Path, desktop: bool):
    data = path.read_bytes()
    check_bytes(path.name, data, DESKTOP_CREDITS if desktop else ())
    if desktop and EXPORT.encode() not in data:
        raise ValueError("Missing profile export filename in Desktop")
    with tempfile.TemporaryDirectory() as work:
        env = dict(os.environ, OPENSCL4_CONFIG_DIR=work, OPENSCL4_DATABASE_PATH=str(Path(work) / "cli.sqlite"))
        commands = [["--help"], ["scenario", "--help"], ["list-models", "--json"],
                    ["scenario", "--mock-model", "A3954"]]
        commands.extend(["completions", "--shell", shell] for shell in ("bash", "zsh", "fish", "powershell", "elvish"))
        for args in commands:
            result = subprocess.run([path.resolve(), *args], env=env, cwd=work, capture_output=True,
                                    timeout=60, check=True)
            label = " ".join(args)
            check_bytes(label, result.stdout)
            check_bytes(label + " diagnostics", result.stderr)
            if not result.stdout:
                raise ValueError(f"No output for {label}")
            if args[0] == "scenario" and "--mock-model" in args and json.loads(result.stdout)["model"] != "A3954":
                raise ValueError("Unexpected scenario response")
        print(f"Checked {path.name} and {len(commands)} commands")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kind", choices=("apk", "installer", "tree", "desktop", "cli", "file"))
    parser.add_argument("path", type=Path)
    args = parser.parse_args()
    if args.kind == "apk":
        check_apk(args.path)
    elif args.kind == "installer":
        check_inno(args.path)
    elif args.kind == "tree":
        if not args.path.is_dir() or not any(args.path.iterdir()):
            parser.error("Expected a non-empty package tree")
        check_files(args.path)
    elif args.kind == "file":
        check_bytes(args.path.name, args.path.read_bytes())
    else:
        check_command(args.path, args.kind == "desktop")
    print(f"Checked {args.kind} {args.path.name}")


if __name__ == "__main__":
    main()
