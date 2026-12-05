#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
#
# Copyright (C) 2026 jperon
#
# Ce fichier est original : validation RelaxNG des 56 exportations MEI du
# corpus MuseScore avec l'unique mode du writer.
#
# This program is free software: you can redistribute it and/or modify it
# under the terms of the GNU General Public License version 3 as published by
# the Free Software Foundation.
#
# This program is distributed in the hope that it will be useful, but WITHOUT
# ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or
# FITNESS FOR A PARTICULAR PURPOSE. See the GNU General Public License for
# more details.
#
# You should have received a copy of the GNU General Public License along with
# this program. If not, see the LICENSE file at the root of this repository or
# <https://www.gnu.org/licenses/gpl-3.0.html>.

"""Validate the 56 MuseScore corpus exports against MEI 5.1 with jing.

MEI is the pivot format: the writer always emits the complete 5.1 carriers and
declares ``mei-all.rng``. There is no parity mode left to validate, so the exit
status tracks this single mode.

Usage (see ``valide-corpus.sh`` for the nix-shell wrapper):
  valide-corpus.py --cli target/debug/scoretk --out /tmp/mei-xsd
"""

from __future__ import annotations

import argparse
from collections import Counter
import os
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[3]
SPECS = Path(
    os.environ.get("SCORETK_SPECS_DIR", "/home/jacques/programmes/musique/specs")
)


def corpus_scores() -> list[Path]:
    scores: list[Path] = []
    for version in ("v3", "v4"):
        scores.extend(sorted((ROOT / "tests" / "corpus" / version).glob("*.mscx")))
    return scores


def validate(schema: Path, paths: list[Path]) -> tuple[int, list[str], Counter]:
    valid = 0
    invalid: list[str] = []
    messages: Counter[str] = Counter()
    for path in paths:
        result = subprocess.run(
            ["jing", str(schema), str(path)],
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            check=False,
            timeout=120,
        )
        report = result.stdout.decode("utf-8", "replace")
        if result.returncode == 0 and not report.strip():
            valid += 1
            continue
        invalid.append(path.stem)
        lines = [line.split(": error: ", 1)[-1].strip() for line in report.splitlines()]
        messages.update(lines[:6])
    return valid, invalid, messages


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", required=True, help="path to the scoretk binary")
    parser.add_argument(
        "--out",
        default="",
        help="working directory (default: temporary directory, removed on exit)",
    )
    args = parser.parse_args()
    cli = Path(args.cli).resolve()
    if not cli.is_file():
        parser.error(f"scoretk binary not found: {cli}")

    temporary = None
    if args.out:
        out = Path(args.out).resolve()
        out.mkdir(parents=True, exist_ok=True)
    else:
        temporary = tempfile.TemporaryDirectory(prefix="scoretk-mei-rng-")
        out = Path(temporary.name)
    exports = out / "corpus"
    exports.mkdir(exist_ok=True)

    schema = SPECS / "mei" / "mei-all-5.1.rng"
    if not schema.is_file():
        parser.error(f"MEI 5.1 schema not found: {schema}")

    scores = corpus_scores()
    for score in scores:
        written = exports / f"{score.parent.name}_{score.stem}.mei"
        result = subprocess.run(
            [
                str(cli),
                str(score),
                "-o",
                str(written),
                "--from",
                "mscx",
                "--to",
                "mei",
            ],
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            check=False,
        )
        if result.returncode != 0 or not written.is_file():
            parser.error(f"MEI export failed for {score}: {result.stdout.decode()}")

    paths = sorted(exports.glob("*.mei"))
    valid, invalid, messages = validate(schema, paths)
    print(f"MEI 5.1 (mei-all): {valid}/{len(paths)} valid, {len(invalid)} invalid")
    for name in invalid:
        print(f"  INVALID  {name}")
    for message, count in sorted(messages.items(), key=lambda pair: -pair[1]):
        print(f"  {count:5d}  {message}")

    print(f"Schema: {schema}")
    print(f"Working directory: {out}")
    if temporary is not None:
        temporary.cleanup()
    sys.exit(0 if not invalid and valid == len(scores) else 1)


if __name__ == "__main__":
    main()
