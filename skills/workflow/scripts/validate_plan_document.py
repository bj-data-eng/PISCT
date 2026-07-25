#!/usr/bin/env python3
"""Validate canonical Surgeist planning-document structure and references."""

from __future__ import annotations

import argparse
import hashlib
import re
import sys
from pathlib import Path


HEADING_RE = re.compile(r"^(#{1,6})[ \t]+(.+?)[ \t]*$")
NUMBERED_HEADING_RE = re.compile(r"^([0-9]+(?:\.[0-9]+)*)[ \t]+(.+)$")
IDENTITY_RE = re.compile(
    r"^(P(\d{2,})(?:-I(\d{2,}))?(?:-S(\d{2,}))?"
    r"(?:-C(\d{2,}))?(?:-T(\d{2,}))?)-"
    r"([a-z0-9]+(?:-[a-z0-9]+)*)$"
)
PLAN_PATH_RE = re.compile(r"plans/[A-Za-z0-9_.<>/-]+\.md")
DIGEST_RE = re.compile(r"sha256:([0-9a-f]{64})")
FENCE_RE = re.compile(r"^[ ]{0,3}(`{3,}|~{3,})(.*)$")


def unfenced_lines(text: str) -> list[tuple[int, str]]:
    """Return source lines outside backtick or tilde fenced code blocks."""
    result: list[tuple[int, str]] = []
    fence_char: str | None = None
    fence_length = 0
    for line_number, line in enumerate(text.splitlines(), 1):
        match = FENCE_RE.match(line)
        if fence_char is None:
            if match:
                fence_char = match.group(1)[0]
                fence_length = len(match.group(1))
            else:
                result.append((line_number, line))
            continue
        if match and match.group(1)[0] == fence_char and len(match.group(1)) >= fence_length:
            fence_char = None
            fence_length = 0
    return result


def document_identity(path: Path) -> tuple[str | None, list[str]]:
    """Resolve and validate the flattened canonical owner identity."""
    errors: list[str] = []
    match = IDENTITY_RE.fullmatch(path.stem)
    if not match:
        return None, [f"{path}: filename lacks a canonical flattened P/I/S/C/T identity"]
    identity = match.group(1)
    if any(int(value) == 0 for value in match.groups()[1:6] if value is not None):
        errors.append(f"{path}: identity ordinals must be greater than zero")
    hierarchy = match.groups()[2:6]
    for index, value in enumerate(hierarchy):
        if value is not None and any(parent is None for parent in hierarchy[:index]):
            errors.append(f"{path}: identity components must follow P/I/S/C/T order")
            break
    project_code = identity.split("-", 1)[0]
    packet = next(
        (parent for parent in path.parents if parent.name.startswith(f"{project_code}-")),
        None,
    )
    if packet is None:
        errors.append(f"{path}: path is not inside the {project_code} project packet")
    canonical_directory = None
    if "-C" in identity:
        canonical_directory = "cycles"
    elif "-S" in identity:
        canonical_directory = "sequences"
    elif "-I" in identity:
        canonical_directory = "initiatives"
    if canonical_directory and path.parent.name != canonical_directory:
        errors.append(
            f"{path}: {identity} planning document must be under {canonical_directory}/"
        )
    return identity, errors


def validate_headings(path: Path, text: str) -> list[str]:
    """Validate one unnumbered H1 and ISO 2145 body-heading hierarchy."""
    identity, errors = document_identity(path)
    headings: list[tuple[int, int, str]] = []
    for line_number, line in unfenced_lines(text):
        match = HEADING_RE.match(line)
        if match:
            title = re.sub(r"[ \t]+#+[ \t]*$", "", match.group(2))
            headings.append((line_number, len(match.group(1)), title))
    if not headings:
        return errors + [f"{path}: document has no headings"]
    h1_headings = [heading for heading in headings if heading[1] == 1]
    if len(h1_headings) != 1 or headings[0][1] != 1:
        errors.append(f"{path}: document must have exactly one first-position H1")
    elif identity is not None:
        h1_title = h1_headings[0][2]
        if not h1_title.startswith(f"{identity} ") or h1_title == identity:
            errors.append(
                f"{path}:{h1_headings[0][0]}: H1 identity must be exactly {identity}"
            )

    current: dict[int, tuple[int, ...]] = {}
    last_child: dict[tuple[int, ...], int] = {}
    for line_number, level, title in headings[1:]:
        if level == 1:
            errors.append(f"{path}:{line_number}: additional H1 is forbidden")
            continue
        match = NUMBERED_HEADING_RE.match(title)
        if not match:
            errors.append(f"{path}:{line_number}: body heading lacks an ISO 2145 clause")
            continue
        raw_parts = match.group(1).split(".")
        if any(len(part) > 1 and part.startswith("0") for part in raw_parts):
            errors.append(f"{path}:{line_number}: clause numbers cannot have leading zeroes")
        parts = tuple(int(part) for part in raw_parts)
        depth = level - 1
        if len(parts) != depth:
            errors.append(
                f"{path}:{line_number}: heading depth H{level} requires {depth} clause components"
            )
            continue
        parent = () if depth == 1 else current.get(depth - 1)
        if parent is None or parts[:-1] != parent:
            errors.append(f"{path}:{line_number}: clause has no active numbered parent")
            continue
        expected = last_child.get(parent, 0) + 1
        if parts[-1] != expected:
            errors.append(
                f"{path}:{line_number}: clause sibling is {parts[-1]}, expected {expected}"
            )
        last_child[parent] = parts[-1]
        current[depth] = parts
        for deeper in [key for key in current if key > depth]:
            del current[deeper]
    return errors


def validate_references(path: Path, text: str, repository: Path) -> list[str]:
    """Validate unfenced local plan paths and adjacent SHA-256 references."""
    errors: list[str] = []
    last_reference: Path | None = None
    last_reference_line = 0
    for line_number, line in unfenced_lines(text):
        paths = [value for value in PLAN_PATH_RE.findall(line) if "<" not in value]
        for value in paths:
            last_reference = repository / value
            last_reference_line = line_number
            if not last_reference.is_file():
                errors.append(f"{path}:{line_number}: referenced path does not exist: {value}")
        for expected in DIGEST_RE.findall(line):
            if (
                last_reference is None
                or not last_reference.is_file()
                or line_number - last_reference_line > 3
            ):
                errors.append(f"{path}:{line_number}: digest has no resolvable preceding path")
                continue
            actual = hashlib.sha256(last_reference.read_bytes()).hexdigest()
            if actual != expected:
                errors.append(
                    f"{path}:{line_number}: digest mismatch for "
                    f"{last_reference.relative_to(repository)}"
                )
    return errors


def validate_document(path: Path, repository: Path, check_references: bool = True) -> list[str]:
    try:
        text = path.read_text(encoding="utf-8")
    except (OSError, UnicodeError) as error:
        return [f"{path}: cannot read UTF-8 document: {error}"]
    errors = validate_headings(path, text)
    if check_references:
        errors.extend(validate_references(path, text, repository))
    return errors


def run_self_test() -> list[str]:
    root = Path("/tmp/plans/P01-demo")
    path = root / "initiatives/P01-I01-example.md"
    cases = {
        "fenced heading": (
            "# P01-I01 Example\n\n```text\n### not a heading\n```\n\n## 1 First\n### 1.1 Child\n",
            True,
            path,
        ),
        "malformed depth": ("# P01-I01 Example\n\n## 1 First\n#### 1.1.1 Too Deep\n", False, path),
        "malformed order": ("# P01-I01 Example\n\n## 1 First\n## 3 Third\n", False, path),
        "malformed identity": (
            "# P01-I02 Wrong\n\n## 1 First\n",
            False,
            path,
        ),
        "malformed identity hierarchy": (
            "# P01-S01 Wrong\n\n## 1 First\n",
            False,
            root / "sequences/P01-S01-wrong.md",
        ),
        "leading zero": ("# P01-I01 Example\n\n## 01 First\n", False, path),
        "terminal full stop": ("# P01-I01 Example\n\n## 1. First\n", False, path),
    }
    failures: list[str] = []
    for name, (text, expected_valid, case_path) in cases.items():
        actual_valid = not validate_headings(case_path, text)
        if actual_valid != expected_valid:
            failures.append(f"self-test {name!r}: expected valid={expected_valid}")
    return failures


def repository_root(start: Path) -> Path:
    for candidate in (start, *start.parents):
        if (candidate / ".git").exists():
            return candidate
    raise ValueError("run inside a Git worktree")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("documents", nargs="*", type=Path)
    arguments = parser.parse_args()
    if not arguments.self_test and not arguments.documents:
        parser.error("provide at least one planning document or --self-test")
    errors = run_self_test() if arguments.self_test else []
    repository = repository_root(Path.cwd().resolve())
    for document in arguments.documents:
        path = document.resolve()
        document_errors = validate_document(path, repository)
        errors.extend(document_errors)
        if not document_errors:
            print(f"VALID {path.relative_to(repository)}")
    for error in errors:
        print(error, file=sys.stderr)
    if arguments.self_test and not errors:
        print("VALID self-test")
    return int(bool(errors))


if __name__ == "__main__":
    raise SystemExit(main())
