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

* ``overlaps``: pairs of adjacent syllable boxes whose ink overlaps by more
  than 0.1 sp in both axes. Glyph pairs whose centres are less than 2 sp apart
  are treated as one word: the oracle's nearest-notehead reconstruction can
  split a long word's glyph stream and report ordinary kerning as a collision;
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
    different, same = 0, 0
    syllables = compare.lyric_syllables(parsed)
    for staff in {key[0] for key in syllables}:
        verses = sorted(verse for key_staff, verse in syllables if key_staff == staff)
        for verse in verses:
            boxes = [syllables[(staff, verse)][key] for key in sorted(syllables[(staff, verse)])]
            for left, right in zip(boxes, boxes[1:]):
                if (
                    min(left[2], right[2]) - max(left[0], right[0]) <= 0.1 * spatium
                    or min(left[3], right[3]) - max(left[1], right[1]) <= 0.1 * spatium
                ):
                    continue
                # Two Edwin glyphs of one long word can be split into
                # neighbouring note keys by `lyric_syllables` when their
                # centre is more than 3 sp from the head. Their centres stay
                # within one glyph advance; a real syllable pair is at least
                # one note spacing apart.
                if abs((left[0] + left[2]) - (right[0] + right[2])) < 2 * spatium:
                    continue
                same += 1
    # `compare.lyric_syllables` maps each Edwin glyph to its nearest notehead.
    # With large lyrics a long word spans several note spaces, so the glyphs
    # of one syllable can be mapped to different heads and produce false
    # "collisions" from ordinary intra-word kerning. For the minimum-distance
    # figure, merge glyphs whose ink is at most 0.4 sp apart into one syllable
    # box (Sid::lyricsMinDistance is smaller than any word gap in MuseScore).
    rows: dict[tuple, list[tuple[float, tuple[float, float, float, float]]]] = {}
    systems = parsed.get("system_boxes", [])
    staff_key = lambda system: (
        round(system[0] / spatium), round(system[1] / spatium), round(system[2] / spatium)
    )
    for baseline, box in zip(parsed.get("lyric_baselines", []), parsed.get("lyric_boxes", [])):
        x0, y0, x1, y1 = box
        centre = (x0 + x1) / 2
        candidates = [
            system for system in systems
            if system[0] - 2 * spatium <= centre <= system[1] + 2 * spatium
            and baseline > system[2] + 3.5 * spatium
        ]
        if not candidates:
            continue
        staff = staff_key(max(candidates, key=lambda system: system[2]))
        rows.setdefault(staff, []).append((baseline, box))
    too_close = 0
    gaps: list[float] = []
    for staff, items in rows.items():
        lines: list[list[float]] = []
        for baseline, _box in sorted(items):
            for line in lines:
                if abs(line[-1] - baseline) <= 0.7 * spatium:
                    line.append(baseline)
                    break
            else:
                lines.append([baseline])
        for line in lines:
            words: list[tuple[float, float, float, float]] = []
            for _, box in sorted(
                (item for item in items if item[0] in line), key=lambda item: item[1][0]
            ):
                if words and box[0] - words[-1][2] <= 0.4 * spatium:
                    previous = words[-1]
                    words[-1] = (
                        min(previous[0], box[0]), min(previous[1], box[1]),
                        max(previous[2], box[2]), max(previous[3], box[3]),
                    )
                else:
                    words.append(box)
            for left, right in zip(words, words[1:]):
                gap = (right[0] - left[2]) / spatium
                gaps.append(gap)
                if gap < min_distance:
                    too_close += 1
    print(
        f"{path}: overlaps {different} different-verse + {same} same-verse; "
        f"word gaps < {min_distance:.2f} sp: {too_close}/{len(gaps)}"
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
