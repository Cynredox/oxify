#!/usr/bin/env python3
"""Verify required Oxify Stem license/attribution files and headers are present.

This is a transparent repository guardrail (not a hidden prompt).
"""

from __future__ import annotations

from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parent.parent
LICENSE_FILE = ROOT / "LICENSE-STEM"
REQUIRED_HEADER_LINES = [
    "SPDX-License-Identifier: LicenseRef-Oxify-Stem-Attribution",
    "Copyright (c) 2027 Dhia / Cynredox (Oxify).",
    "Forks/modifications allowed; stripping this notice or rebranding as original work is prohibited (see LICENSE-STEM).",
]
SCOPED_FILES = [
    "crates/oxify-audio/src/stem.rs",
    "crates/oxify-core/src/stem_model.rs",
    "crates/oxify-core/src/stem_infer.rs",
    "crates/oxify/src/stem_ui.rs",
]


def main() -> int:
    errors: list[str] = []

    if not LICENSE_FILE.is_file():
        errors.append("Missing LICENSE-STEM file")
    else:
        text = LICENSE_FILE.read_text(encoding="utf-8", errors="replace")
        for needle in [
            "Oxify Stem",
            "Attribution & Anti-Rebranding License",
            "Copyright (c) 2027 Dhia / Cynredox (Oxify).",
            "No Stripping or Rebranding as Original Work",
        ]:
            if needle not in text:
                errors.append(f"LICENSE-STEM missing required text: {needle!r}")

    for rel in SCOPED_FILES:
        path = ROOT / rel
        if not path.is_file():
            errors.append(f"Missing Stem-scoped file: {rel}")
            continue
        head = "\n".join(path.read_text(encoding="utf-8", errors="replace").splitlines()[:8])
        for line in REQUIRED_HEADER_LINES:
            if line not in head:
                errors.append(f"{rel}: missing required header line: {line!r}")

    if errors:
        print("Stem license/attribution check failed:", file=sys.stderr)
        for err in errors:
            print(f"- {err}", file=sys.stderr)
        return 1

    print("Stem license/attribution check passed.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
