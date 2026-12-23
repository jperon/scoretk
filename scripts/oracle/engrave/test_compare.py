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

"""Tests of parse_svg in compare.py, with the Python standard library only.

Usage: python3 -m unittest scripts/oracle/engrave/test_compare.py
"""

from __future__ import annotations

import sys
import tempfile
import unittest
from pathlib import Path

# compare.py is a script next to this test, not an installed module.
sys.path.insert(0, str(Path(__file__).resolve().parent))
from compare import (  # noqa: E402
    compare,
    exact_bbox_of_path,
    lyric_collision_pairs,
    parse_svg,
)

HEADER = (
    '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1000 100">'
)

# One five-line staff system, 10 units per staff space, from x=0 to x=1000.
STAFF_LINES = "".join(
    f'<polyline class="StaffLines" stroke-width="1" points="0,{y} 1000,{y}" />'
    for y in (0, 10, 20, 30, 40)
)


def barline(centre: float) -> str:
    """A bar-line rectangle whose centre is at x=centre (parse_svg's x)."""
    return f'<rect class="BarLine" x="{centre - 1}" y="0" width="2" height="40" />'


def svg(barlines: list[float]) -> str:
    body = "".join(barline(x) for x in barlines)
    return f"{HEADER}{STAFF_LINES}{body}</svg>"


def rest(x: float, y: float, width: float = 10, height: float = 10) -> str:
    """A Rest path whose box is (x, y, x + width, y + height), in SVG units."""
    return (
        f'<path class="Rest" transform="translate({x},{y})" '
        f'd="M0,0 L{width},0 L{width},{height} L0,{height} Z" />'
    )


def svg_with_body(body: str) -> str:
    return f"{HEADER}{STAFF_LINES}{body}</svg>"


def lyric_text(
    x: float, y: float, content: str, size: float = 20, weight: int = 400
) -> str:
    """A scoretk-style lyric `<text>` run at pen x, baseline y."""
    return (
        f'<text class="Lyrics" font-family="Edwin" font-size="{size}" '
        f'font-weight="{weight}" x="{x}" y="{y}">{content}</text>'
    )


def parse(content: str) -> dict:
    with tempfile.TemporaryDirectory() as directory:
        path = Path(directory) / "page.svg"
        path.write_text(content, encoding="utf-8")
        return parse_svg(path)


def compare_svgs(reference: str, ours: str) -> dict:
    with tempfile.TemporaryDirectory() as directory:
        paths = []
        for name, content in (("ref.svg", reference), ("ours.svg", ours)):
            path = Path(directory) / name
            path.write_text(content, encoding="utf-8")
            paths.append(path)
        return compare(parse_svg(paths[0]), parse_svg(paths[1]))


class ParseSvgTest(unittest.TestCase):
    def test_start_barline_does_not_shift_measure_widths(self) -> None:
        # MuseScore draws a start bar line at the staff's left edge
        # (local x about 0.1 sp here); scoretk does not draw it on
        # ungrouped staves.
        with_start = parse(svg([1, 200, 500, 900]))
        without_start = parse(svg([200, 500, 900]))
        self.assertEqual(with_start["measure_widths"], without_start["measure_widths"])
        self.assertEqual(with_start["measure_widths"], [20.0, 30.0, 40.0])

    def test_start_barline_still_counts_as_an_element(self) -> None:
        with_start = parse(svg([1, 200, 500, 900]))
        without_start = parse(svg([200, 500, 900]))
        self.assertEqual(len(with_start["BarLine"]), 4)
        self.assertEqual(len(without_start["BarLine"]), 3)


class TextMetricsTest(unittest.TestCase):
    def test_one_known_character_box(self) -> None:
        # Edwin Roman 'A': advance 722, bbox [-8, 0, 731, 736], em 1000.
        parsed = parse(svg_with_body(lyric_text(100, 50, "A")))
        self.assertEqual(len(parsed["lyric_boxes"]), 1)
        for actual, expected in zip(parsed["lyric_boxes"][0], (99.84, 35.28, 114.62, 50.0)):
            self.assertAlmostEqual(actual, expected)
        self.assertEqual(parsed["lyric_baselines"], [50.0])
        self.assertEqual(parsed["missing_text_chars"], [])

    def test_two_characters_accumulate_advances(self) -> None:
        # 'A' advances 722 font units, so 'B' starts at 100 + 14.44 = 114.44.
        parsed = parse(svg_with_body(lyric_text(100, 50, "AB")))
        for actual, expected in zip(parsed["lyric_boxes"][0], (99.84, 35.28, 127.84, 50.0)):
            self.assertAlmostEqual(actual, expected)

    def test_bold_uses_the_bold_table(self) -> None:
        # Edwin Bold 'A': advance 759, bbox [-18, 0, 778, 737].
        parsed = parse(svg_with_body(lyric_text(100, 50, "A", weight=700)))
        for actual, expected in zip(parsed["lyric_boxes"][0], (99.64, 35.26, 115.56, 50.0)):
            self.assertAlmostEqual(actual, expected)

    def test_missing_character_is_counted(self) -> None:
        # Snowman: absent from the generated Edwin subset.
        parsed = parse(svg_with_body(lyric_text(100, 50, "\u2603")))
        self.assertEqual(parsed["missing_text_chars"], ["\u2603"])
        self.assertEqual(parsed["lyric_boxes"], [])


class LyricCollisionTest(unittest.TestCase):
    def test_two_overlapping_syllables(self) -> None:
        body = lyric_text(100, 50, "A", size=50) + lyric_text(110, 50, "A", size=50)
        self.assertEqual(lyric_collision_pairs(parse(svg_with_body(body))), (0, 1))
        # A second verse (baseline 20 units lower) is counted separately.
        body = lyric_text(100, 50, "A", size=50) + lyric_text(110, 70, "A", size=50)
        self.assertEqual(lyric_collision_pairs(parse(svg_with_body(body))), (1, 0))


class ExactBboxTest(unittest.TestCase):
    def test_quadratic_uses_the_curve_extremum(self) -> None:
        # The curve peaks at y=10 (t=0.5), not at the control point y=20.
        self.assertEqual(exact_bbox_of_path("M0,0 Q10,20 20,0"), (0.0, 0.0, 20.0, 10.0))

    def test_cubic_uses_the_curve_extremum(self) -> None:
        # Both control points sit at y=20 but the curve peaks at y=15.
        self.assertEqual(
            exact_bbox_of_path("M0,0 C0,20 20,20 20,0"), (0.0, 0.0, 20.0, 15.0)
        )

    def test_unsupported_command_raises(self) -> None:
        with self.assertRaises(ValueError):
            exact_bbox_of_path("M0,0 l10,10")


class RestCompareTest(unittest.TestCase):
    def test_rest_1_5_sp_too_low_is_out_of_tolerance_and_positive(self) -> None:
        # The staff is 10 SVG units per space, so 15 units is 1.5 sp.
        result = compare_svgs(
            svg_with_body(rest(100, 15)),
            svg_with_body(rest(100, 30)),
        )
        self.assertEqual((result["rests_ref"], result["rests_ours"]), (1, 1))
        self.assertEqual(result["rests_matched"], 1)
        self.assertEqual(result["rests_within"], 0)
        self.assertAlmostEqual(result["rests_error"], 1.5)

    def test_rest_1_5_sp_too_high_is_negative(self) -> None:
        result = compare_svgs(
            svg_with_body(rest(100, 30)),
            svg_with_body(rest(100, 15)),
        )
        self.assertEqual(result["rests_within"], 0)
        self.assertAlmostEqual(result["rests_error"], -1.5)

    def test_different_shapes_are_not_paired(self) -> None:
        result = compare_svgs(
            svg_with_body(rest(100, 15, width=10)),
            svg_with_body(rest(100, 15, width=30)),
        )
        self.assertEqual(result["rests_matched"], 0)
        self.assertEqual(result["rests_unmatched"], 2)


if __name__ == "__main__":
    unittest.main()
