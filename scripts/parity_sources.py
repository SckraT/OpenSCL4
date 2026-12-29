"""Recognize Rust test definitions in current source files for all client matrices."""

import re
from functools import lru_cache

RUST_TEST_ATTRIBUTE = re.compile(
    r"#\[\s*(?:[A-Za-z_][A-Za-z0-9_]*::)*(?:test|rstest)\b"
)
RUST_TEST_FN = re.compile(
    r"\s*(?:pub(?:\s*\([^)]*\))?\s+)?(?:default\s+)?(?:const\s+)?(?:async\s+)?"
    r"(?:unsafe\s+)?(?:extern\s+)?fn\s+([A-Za-z_][A-Za-z0-9_]*)\s*[<(]"
)


def skip_balanced(text: str, start: int, opening: str, closing: str) -> int:
    """Returns the offset just after a balanced group, or the text length."""
    depth = 0
    index = start
    while index < len(text):
        if text[index] == opening:
            depth += 1
        elif text[index] == closing:
            depth -= 1
            if depth == 0:
                return index + 1
        index += 1
    return len(text)


@lru_cache(maxsize=48)
def mask_test_source(text: str, language: str, *, keep_strings: bool = False) -> str:
    """Blanks comments and literals of a test source while keeping offsets.

    A `test:` reference has to resolve to a real declaration, never to a word
    that merely occurs in a comment, a doc line or a string literal.
    """
    chars = list(text)
    length = len(text)

    def blank(start: int, end: int) -> None:
        for position in range(start, min(end, length)):
            if chars[position] not in "\r\n":
                chars[position] = " "

    def block_comment_end(start: int) -> int:
        depth = 0
        index = start
        while index < length:
            if text.startswith("/*", index):
                depth += 1
                index += 2
            elif text.startswith("*/", index):
                depth -= 1
                index += 2
                if depth == 0:
                    return index
            else:
                index += 1
        return length

    index = 0
    while index < length:
        char = text[index]
        if text.startswith("//", index):
            end = text.find("\n", index)
            end = length if end == -1 else end
            blank(index, end)
            index = end
            continue
        if text.startswith("/*", index):
            end = block_comment_end(index)
            blank(index, end)
            index = end
            continue
        if language == "rust" and char in "rbc":
            raw = re.match(r"(?:b|c)?r(#*)\"", text[index:])
            if raw is not None and (
                index == 0 or not (text[index - 1].isalnum() or text[index - 1] == "_")
            ):
                closing = '"' + raw.group(1)
                end = text.find(closing, index + raw.end())
                end = length if end == -1 else end + len(closing)
                if not keep_strings:
                    blank(index, end)
                index = end
                continue
        if language == "kotlin" and text.startswith('"""', index):
            end = text.find('"""', index + 3)
            end = length if end == -1 else end + 3
            if not keep_strings:
                blank(index, end)
            index = end
            continue
        if char in ('"', "'"):
            if language == "rust" and char == "'":
                literal = re.match(
                    r"'(?:\\(?:x[0-9A-Fa-f]{2}|u\{[0-9A-Fa-f]+\}|.)|[^'\\\n])'",
                    text[index:],
                )
                if literal is None:
                    index += 1
                    continue
                end = index + literal.end()
            else:
                end = index + 1
                while end < length:
                    if text[end] == "\\":
                        end += 2
                        continue
                    if text[end] == char:
                        end += 1
                        break
                    if text[end] in "\r\n":
                        break
                    end += 1
            if not keep_strings:
                blank(index, end)
            index = end
            continue
        index += 1
    return "".join(chars)


@lru_cache(maxsize=32)
def rust_test_names(text: str) -> frozenset[str]:
    """Names of Rust functions that carry a literal `#[test]`/`#[tokio::test]`."""
    masked = mask_test_source(text, "rust")
    names: set[str] = set()
    for attribute in RUST_TEST_ATTRIBUTE.finditer(masked):
        opening = masked.find("#[", attribute.start())
        end = skip_balanced(masked, opening + 1, "[", "]")
        while True:
            while end < len(masked) and masked[end].isspace():
                end += 1
            if not masked.startswith("#[", end):
                break
            end = skip_balanced(masked, end + 1, "[", "]")
        function = RUST_TEST_FN.match(masked, end)
        if function is not None:
            names.add(function.group(1))
    return frozenset(names)
