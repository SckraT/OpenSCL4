import hashlib
import json
import re
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
DATA_DIR = ROOT / "core/data"
README_PATH = DATA_DIR / "README.md"

HASH_PATTERN = re.compile(r"`([0-9a-f]{64})`")
LINK_PATTERN = re.compile(r"\[[^\]]*\]\(([^)\s]+)\)")
SECTION_PATTERN = re.compile(r"^## ", re.MULTILINE)
SENTENCE_BREAK_PATTERN = re.compile(r"[.!?]\s")
# The provenance paragraphs state hashes of upstream SoundcoreNext files that
# this repository does not vendor, so their content cannot be verified here.
UPSTREAM_HASH_PATTERN = re.compile(
    r"\bsource\s+(?:file|JSON)\s+SHA-256 is\s*$", re.IGNORECASE
)
# The README also records decoded frame-body digests next to the fixture that
# carries the frame. A whole-file digest cannot reproduce those, so they are
# documented for the reader and excluded from this file-level check.
BODY_HASH_PATTERN = re.compile(r"\bbody SHA-256\b", re.IGNORECASE)
# Planned write frames and their after-states are built from a fixture and the
# documented write body, so their frame digests are not whole-file hashes of a
# core/data fixture either; they are excluded only when no fixture attribution
# can be found for the value.
FRAME_HASH_PATTERN = re.compile(r"\bframe SHA-256\b", re.IGNORECASE)


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def documented_sha256(path):
    """Hash a fixture's committed content.

    Text fixtures are documented with their LF content, so a checkout that
    converts line endings still verifies the hash the repository records.
    """
    data = path.read_bytes()
    if path.suffix in {".json", ".md", ".txt"}:
        data = data.replace(b"\r\n", b"\n")
    return sha256(data)


def data_file(target):
    """Resolve a Markdown link target that points at a file under core/data."""
    path = (DATA_DIR / target).resolve()
    if not path.is_relative_to(DATA_DIR.resolve()) or not path.is_file():
        return None
    return path


def section_start(text, position):
    """Start of the README section that contains position."""
    start = 0
    for match in SECTION_PATTERN.finditer(text, 0, position):
        start = match.start()
    return start


def clause(text, position):
    """The sentence fragment that introduces the value at position."""
    start = section_start(text, position)
    breaks = list(SENTENCE_BREAK_PATTERN.finditer(text, start, position))
    return text[breaks[-1].end() if breaks else start:position]


def conformance_frames_sha256():
    corpus = json.loads((DATA_DIR / "conformance.json").read_text(encoding="utf-8"))
    frames = b"".join(
        bytes.fromhex(frame["frame_hex"]) for frame in corpus["frames"]
    )
    return sha256(frames)


def expected_hash(text, match):
    """Return the actual (sha256, description) the README hash at match must equal."""
    position = match.start()
    line_number = text.count("\n", 0, position) + 1
    line_start = text.rfind("\n", 0, position) + 1
    line_end = text.find("\n", position)
    line = text[line_start:len(text) if line_end < 0 else line_end]

    same_line = [
        path for path in map(data_file, LINK_PATTERN.findall(line)) if path is not None
    ]
    if len(same_line) == 1:
        return (
            documented_sha256(same_line[0]),
            same_line[0].relative_to(ROOT).as_posix(),
        )

    start = section_start(text, position)
    # A hash documented in the sentence that names one fixture is attributed to
    # that fixture even when the paragraph wraps the link and the value onto
    # different lines.
    breaks = list(SENTENCE_BREAK_PATTERN.finditer(text, start, position))
    clause_start = breaks[-1].end() if breaks else start
    clause_targets = []
    for link in LINK_PATTERN.finditer(text, clause_start, position):
        path = data_file(link.group(1))
        if path is not None:
            clause_targets.append(path)
    if len(clause_targets) == 1:
        return (
            documented_sha256(clause_targets[0]),
            clause_targets[0].relative_to(ROOT).as_posix(),
        )

    targets = []
    for link in LINK_PATTERN.finditer(text, start, position):
        path = data_file(link.group(1))
        if path is not None:
            targets.append(path)

    statement = clause(text, position).lower()
    if not targets:
        if "decoded frames" in statement:
            return (
                conformance_frames_sha256(),
                "the decoded frames of core/data/conformance.json",
            )
        raise AssertionError(
            f"README line {line_number} states a SHA-256 that is not attributable "
            "to a core/data file"
        )
    described = ", ".join(path.relative_to(ROOT).as_posix() for path in targets)
    if "concatenated" in statement and len(targets) > 1:
        return sha256(b"".join(path.read_bytes() for path in targets)), described
    if len(targets) == 1:
        return documented_sha256(targets[0]), described
    raise AssertionError(
        f"README line {line_number} states a single SHA-256 next to several "
        f"core/data files: {described}"
    )


class DataReadmeHashTest(unittest.TestCase):
    def test_documented_sha256_matches_files(self):
        readme = README_PATH.read_text(encoding="utf-8")
        verified = 0
        for match in HASH_PATTERN.finditer(readme):
            position = match.start()
            line_number = readme.count("\n", 0, position) + 1
            if UPSTREAM_HASH_PATTERN.search(clause(readme, position)) or (
                BODY_HASH_PATTERN.search(clause(readme, position))
            ):
                continue
            with self.subTest(line=line_number):
                line_start = readme.rfind("\n", 0, position) + 1
                line_end = readme.find("\n", position)
                line = readme[line_start:len(readme) if line_end < 0 else line_end]
                same_line = [
                    path
                    for path in map(data_file, LINK_PATTERN.findall(line))
                    if path is not None
                ]
                if not same_line and FRAME_HASH_PATTERN.search(
                    readme[section_start(readme, position) : position]
                ):
                    # A planned write frame or a synthetic identity frame is
                    # built from a fixture; its digest is not the whole-file
                    # hash of a core/data file, so no attribution is expected.
                    continue
                expected, described = expected_hash(readme, match)
                self.assertEqual(
                    expected,
                    match.group(1),
                    f"core/data/README.md:{line_number} states a stale SHA-256 for "
                    f"{described}; update the documented value",
                )
            verified += 1
        self.assertGreater(verified, 0, "No documented SHA-256 values were verified")
