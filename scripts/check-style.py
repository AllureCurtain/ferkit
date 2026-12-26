#!/usr/bin/env python3
"""Flag nested paths in grouped Rust imports across the workspace."""

from __future__ import annotations

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CRATES_DIR = ROOT / "crates"

# Ignore examples in comments and string literals, including multiline raw strings.
COMMENT_OR_LITERAL_RE = re.compile(
    r'//[^\n]*|/\*.*?\*/'
    r'|\b[bc]?r(?P<hashes>\#*)".*?"(?P=hashes)'
    r'|"(?:[^"\\]|\\.)*"'
    r"|'(?:[^'\\]|\\.)'",
    re.DOTALL,
)
USE_STMT_RE = re.compile(
    r"(?m)^[ \t]*(?:pub(?:\([^)]*\))?\s+)?use\s+(?P<body>[^;]+);"
)


def mask_literal_or_comment(match: re.Match[str]) -> str:
    """Preserve token separation and source line numbers for diagnostics."""
    return " " + "\n" * match.group().count("\n")


def check_file(path: Path) -> list[tuple[int, str]]:
    raw = path.read_text(encoding="utf-8")
    cleaned = COMMENT_OR_LITERAL_RE.sub(mask_literal_or_comment, raw)
    violations: list[tuple[int, str]] = []
    for m in USE_STMT_RE.finditer(cleaned):
        body = m.group("body")
        if "::" in body.partition("{")[2]:
            line_no = cleaned.count("\n", 0, m.start()) + 1
            snippet = " ".join(m.group(0).split())
            if len(snippet) > 100:
                snippet = snippet[:97] + "..."
            violations.append((line_no, snippet))
    return violations


def main() -> int:
    violations_total = 0
    rs_files = sorted(CRATES_DIR.rglob("*.rs"))
    for path in rs_files:
        if "target" in path.parts:
            continue
        file_violations = check_file(path)
        for line_no, snippet in file_violations:
            rel = path.relative_to(ROOT)
            print(
                f"{rel}:{line_no}: nested path inside `use {{...}}` "
                f"(split into one `use` per module per docs/RUST_STYLE_GUIDE.md): {snippet}"
            )
            violations_total += 1

    if violations_total:
        print(
            f"\nStyle check failed: {violations_total} nested `use` violation(s) found.",
            file=sys.stderr,
        )
        return 1

    print(f"Style check passed ({len(rs_files)} Rust files checked).")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
