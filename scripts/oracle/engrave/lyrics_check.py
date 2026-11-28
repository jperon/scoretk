#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
#
# Copyright (C) 2026 jperon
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

"""Count unreadable lyric syllables in engraved SVGs.

The geometric oracle (`compare.py`) already reconstructs one syllable per
glyph stream and groups them by system, staff and verse. This helper reports
the two figures that matter for horizontal spacing:

* ``overlaps``: pairs of adjacent syllables whose ink boxes overlap by more
  than 0.1 sp in both axes (the existing oracle definition);
* ``too_close``: pairs whose horizontal ink gap is below ``--min-distance``
  (0.25 sp in the 4.7.4 style, ``Sid::lyricsMinDistance``), whether they
  overlap or not.

Both figures are counted on the same side of the comparison: no syllable,
system or file is excluded. The SVG scale comes from its own staff lines, so
the scoretk and MuseScore SVGs can be checked with the same threshold.

Usage: python3 -I scripts/oracle/engrave/lyrics_check.py [--min-distance 0.25] SVG…
"""

from __future__ import annotations

import argparse
import importlib.util
import statistics
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
_spec = importlib.util.spec_from_file_location("engrave_compare", HERE / "compare.py")
compare = importlib.util.module_from_spec(_spec)
assert _spec.loader is not None
_spec.loader.exec_module(compare)


def check(path: Path, min_distance: float) -> tuple[int, int, list[float]]:
    parsed = compare.parse_svg(path)
    spatium = parsed.get("spatium", 1.0)
    different, same = compare.lyric_collision_pairs(parsed)
    too_close = 0
    gaps: list[float] = []
    for key, syllables in compare.lyric_syllables(parsed).items():
        boxes = [syllables[index] for index in sorted(syllables)]
        for left, right in zip(boxes, boxes[1:]):
            gap = (right[0] - left[2]) / spatium
            gaps.append(gap)
            if gap < min_distance:
                too_close += 1
    print(
        f"{path}: overlaps {different} different-verse + {same} same-verse; "
        f"gaps < {min_distance:.2f} sp: {too_close}/{len(gaps)}"
    )
    return different + same, too_close, gaps


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--min-distance", type=float, default=0.25)
    parser.add_argument("svgs", nargs="+", type=Path)
    args = parser.parse_args(argv)
    overlaps = too_close = 0
    gaps: list[float] = []
    for path in args.svgs:
        file_overlaps, file_close, file_gaps = check(path, args.min_distance)
        overlaps += file_overlaps
        too_close += file_close
        gaps.extend(file_gaps)
    if gaps:
        gaps.sort()
        print(
            f"TOTAL: overlaps {overlaps}; gaps < {args.min_distance:.2f} sp: "
            f"{too_close}/{len(gaps)}; median gap {statistics.median(gaps):.2f} sp"
        )
    return 0 if overlaps == 0 and too_close == 0 else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
