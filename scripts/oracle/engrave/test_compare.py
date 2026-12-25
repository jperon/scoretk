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

"""Tests of compare.py, with the Python standard library only.

Usage: python3 -m unittest scripts/oracle/engrave/test_compare.py
"""

from __future__ import annotations

import contextlib
import io
import json
import sys
import tempfile
import unittest
import xml.etree.ElementTree as ET
from pathlib import Path
from unittest import mock

# compare.py is a script next to this test, not an installed module.
sys.path.insert(0, str(Path(__file__).resolve().parent))
from compare import (  # noqa: E402
    compare,
    compare_signs,
    element_box,
    exact_bbox_of_path,
    lyric_collision_pairs,
    main,
    pages,
    parse_signs,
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

    def test_bar_line_drawn_in_one_stroke_a_staff_counts_once(self) -> None:
        # MuseScore draws a grand-staff bar line as one stroke from a staff
        # to the next one, then one stroke for the last staff.
        lower = "".join(
            f'<polyline class="StaffLines" stroke-width="1" points="0,{y} 1000,{y}" />'
            for y in (100, 110, 120, 130, 140)
        )
        strokes = "".join(
            f'<rect class="BarLine" x="{x - 1}" y="0" width="2" height="100" />'
            f'<rect class="BarLine" x="{x - 1}" y="100" width="2" height="40" />'
            for x in (200, 500)
        )
        parsed = parse(f"{HEADER}{STAFF_LINES}{lower}{strokes}</svg>")
        self.assertEqual(parsed["measure_widths"], [20.0, 30.0])

    def test_start_barline_still_counts_as_an_element(self) -> None:
        with_start = parse(svg([1, 200, 500, 900]))
        without_start = parse(svg([200, 500, 900]))
        self.assertEqual(len(with_start["BarLine"]), 4)
        self.assertEqual(len(without_start["BarLine"]), 3)

    def test_superposed_and_double_barlines_count_once(self) -> None:
        # Two strokes at x=700 are superposed; x=505 is 0.5 sp after x=500,
        # like a double bar line (MuseScore 0.6-1.1 sp, scoretk 0.37 sp).
        parsed = parse(svg([200, 500, 505, 700, 700, 900]))
        self.assertEqual(
            parsed["barlines_by_system"], [[0.0, 20.0, 50.0, 70.0, 90.0]]
        )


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


def sign(name: str, x: float, y: float, width: float = 10, height: float = 10) -> str:
    """A rectangular glyph path of class `name` with top left corner (x, y)."""
    right, bottom = x + width, y + height
    return (
        f'<path class="{name}" d="M{x},{y} L{right},{y} L{right},{bottom}'
        f' L{x},{bottom} Z" />'
    )


def line(name: str, points: str) -> str:
    return f'<polyline class="{name}" points="{points}" />'


@contextlib.contextmanager
def pages_of(*bodies: str):
    with tempfile.TemporaryDirectory() as directory:
        paths = [Path(directory) / f"page-{i}.svg" for i in range(len(bodies))]
        for path, body in zip(paths, bodies):
            path.write_text(svg_with_body(body), encoding="utf-8")
        yield paths


def signs_of(body: str) -> dict:
    with pages_of(body) as paths:
        return parse_signs(paths[0])


def measure(reference: str, ours: str) -> dict:
    with pages_of(reference, ours) as paths:
        return compare_signs(paths[:1], paths[1:])


class StemPairingTest(unittest.TestCase):
    def test_same_height_stems_are_paired_by_both_axes(self) -> None:
        # Two stems share a centre y but have different lengths, and each
        # side lists them in a different order. Pairing by y alone swaps
        # them and reports both lengths as wrong; pairing by both axes
        # matches each stem with itself.
        def stem(x: float, length: float) -> str:
            return (
                f'<rect class="Stem" x="{x - 1}" y="{20 - length / 2}" '
                f'width="2" height="{length}" />'
            )

        reference = svg_with_body(stem(100, 40) + stem(200, 20))
        ours = svg_with_body(stem(200, 20) + stem(100, 40))
        result = compare_svgs(reference, ours)
        self.assertEqual(result["matched_stems"], 2)
        self.assertEqual(result["stem_length"], 1.0)


class SignBoxTest(unittest.TestCase):
    def box(self, element: str) -> tuple:
        return element_box(ET.fromstring(element))

    def test_rotated_matrix(self) -> None:
        # MuseScore rotates its arpeggio glyphs by a quarter turn.
        box = self.box('<path d="M0,0 L10,0 L10,2 Z" transform="matrix(0,-1,1,0,100,50)" />')
        self.assertEqual(box, (100.0, 40.0, 102.0, 50.0))

    def test_rotated_curve_uses_its_extremum(self) -> None:
        box = self.box('<path d="M0,0 Q10,20 20,0" transform="matrix(0,1,-1,0,0,0)" />')
        self.assertEqual(box, (-10.0, 0.0, 0.0, 20.0))

    def test_translate_then_scale(self) -> None:
        box = self.box('<path d="M0,0 L10,10" transform="translate(5,7) scale(0.5)" />')
        self.assertEqual(box, (5.0, 7.0, 10.0, 12.0))

    def test_polyline_rect_and_line(self) -> None:
        self.assertEqual(self.box('<polyline points="1,2 5,9" />'), (1.0, 2.0, 5.0, 9.0))
        self.assertEqual(
            self.box('<rect x="1" y="2" width="3" height="4" />'), (1.0, 2.0, 4.0, 6.0))
        self.assertEqual(self.box('<line x1="5" y1="9" x2="1" y2="2" />'), (1.0, 2.0, 5.0, 9.0))

    def test_unknown_element_raises(self) -> None:
        with self.assertRaises(ValueError):
            self.box('<circle r="3" />')


class SignGroupTest(unittest.TestCase):
    def count(self, name: str, *elements: str) -> int:
        return len(signs_of("".join(elements))[name])

    def test_stacked_fingerings_stay_apart(self) -> None:
        self.assertEqual(self.count(
            "Fingering", sign("Fingering", 100, 60), sign("Fingering", 100, 71)), 2)

    def test_trill_glyphs_make_one_sign(self) -> None:
        self.assertEqual(self.count(
            "TrillSegment", sign("TrillSegment", 100, -20), sign("TrillSegment", 112, -20),
            sign("TrillSegment", 124, -20), sign("TrillSegment", 200, -20)), 2)

    def test_broken_hairpin_lines_make_one_sign(self) -> None:
        name = "HairpinSegment"
        self.assertEqual(self.count(
            name, line(name, "100,60 200,55"), line(name, "100,70 200,75")), 1)

    def test_successive_hairpins_stay_apart(self) -> None:
        name = "HairpinSegment"
        self.assertEqual(self.count(
            name, line(name, "100,60 200,55 300,60"), line(name, "301,60 400,55 500,60")), 2)


class SignMeasureTest(unittest.TestCase):
    def test_height_error_is_signed_and_counted(self) -> None:
        # Ten units are one staff space; ours is 5 units too low.
        values = measure(sign("Articulation", 100, 60), sign("Articulation", 100, 65))
        values = values["Articulation"]
        self.assertEqual((values["expected"], values["drawn"], values["matched"]), (1, 1, 1))
        self.assertEqual((values["within_y"], values["within_both"]), (0, 0))
        self.assertAlmostEqual(values["error_sum"], 0.5)

    def test_x_error_only_fails_both_axes(self) -> None:
        values = measure(sign("Ornament", 100, 60), sign("Ornament", 105, 60))["Ornament"]
        self.assertEqual((values["within_y"], values["within_both"]), (1, 0))

    def test_missing_sign_counts(self) -> None:
        values = measure(sign("Fingering", 100, 60), "")["Fingering"]
        self.assertEqual((values["total"], values["unmatched"]), (1, 1))

    def test_glyphs_of_different_shape_are_not_paired(self) -> None:
        values = measure(
            sign("Articulation", 100, 60), sign("Articulation", 100, 60, width=20)
        )["Articulation"]
        self.assertEqual((values["matched"], values["unmatched"]), (0, 2))

    def test_stretched_lines_are_paired_whatever_their_length(self) -> None:
        values = measure(
            line("HairpinSegment", "100,60 200,55"), line("HairpinSegment", "100,60 300,55")
        )["HairpinSegment"]
        self.assertEqual(values["matched"], 1)

    def test_collision_with_notehead_beyond_a_fifth_of_a_space(self) -> None:
        head = sign("Note", 100, 60)
        touching = measure(head + sign("Articulation", 108, 60), "")["Articulation"]
        overlapping = measure(head + sign("Articulation", 107, 60), "")["Articulation"]
        self.assertEqual((touching["hits_ref"], overlapping["hits_ref"]), (0, 1))

    def test_two_colliding_signs_both_count(self) -> None:
        body = sign("Fingering", 100, 60) + sign("Ornament", 105, 65)
        values = measure("", body)
        self.assertEqual(
            (values["Fingering"]["hits_ours"], values["Ornament"]["hits_ours"]), (1, 1))

    def test_the_parts_of_one_sign_do_not_collide(self) -> None:
        body = sign("TrillSegment", 100, 60) + sign("TrillSegment", 105, 60)
        self.assertEqual(measure(body, "")["TrillSegment"]["hits_ref"], 0)


class PagesTest(unittest.TestCase):
    def test_different_breaks_on_page_2_with_same_system_count(self) -> None:
        page_1 = barline(200) + barline(500) + barline(800)
        ref_page_2 = barline(200) + barline(500) + barline(800)
        our_page_2 = barline(300) + barline(600)
        with pages_of(page_1, ref_page_2) as references, \
                pages_of(page_1, our_page_2) as ours:
            values = pages(references, ours)
        self.assertEqual(values["breaks_equal"], 1)
        self.assertEqual(values["system_counts_equal"], 2)
        self.assertFalse(values["all_breaks_equal"])
        self.assertEqual(
            values["break_diffs"],
            [{"page": 2, "reference": [4], "ours": [3]}],
        )

    def test_missing_page_counts_as_different_breaks(self) -> None:
        body = barline(200) + barline(500) + barline(800)
        with pages_of(body, body) as references, pages_of(body) as ours:
            values = pages(references, ours)
        self.assertEqual(values["page_count_equal"], 0)
        self.assertEqual(values["breaks_equal"], 1)
        self.assertEqual(values["system_counts_equal"], 1)
        self.assertEqual(values["pages_total"], 2)
        self.assertEqual(values["pages_common"], 1)
        self.assertFalse(values["all_breaks_equal"])
        self.assertEqual(
            values["break_diffs"],
            [{"page": 2, "reference": [4], "ours": None}],
        )

    def test_identical_pages_have_identical_breaks(self) -> None:
        body = barline(200) + barline(500) + barline(800)
        with pages_of(body, body) as references, pages_of(body, body) as ours:
            values = pages(references, ours)
        self.assertEqual(values["page_count_equal"], 1)
        self.assertEqual(values["breaks_equal"], 2)
        self.assertEqual(values["system_counts_equal"], 2)
        self.assertEqual(values["pages_total"], 2)
        self.assertEqual(values["pages_common"], 2)
        self.assertTrue(values["all_breaks_equal"])
        self.assertEqual(values["break_diffs"], [])


class SignTotalsTest(unittest.TestCase):
    def test_synthetic_files_are_totalled_apart(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            out = Path(directory)
            for name in ("lots", "refs", "ours"):
                (out / name).mkdir()
            (out / "lots/corpus.txt").write_text("/a/plain.mscx\n/a/signe-x.mscx\n")
            for identifier in ("plain", "signe-x"):
                for side in ("refs", "ours"):
                    (out / side / f"{identifier}-1.svg").write_text(
                        svg_with_body(sign("Articulation", 100, 60)))
            with mock.patch.object(sys, "argv", ["compare.py", directory]):
                with contextlib.redirect_stdout(io.StringIO()):
                    main()
            summary = (out / "resume.md").read_text()
            rows = [json.loads(row) for row in (out / "raw.jsonl").read_text().splitlines()]
        self.assertIn("| Files measured | 1 |", summary.split("## Signs")[0])
        self.assertIn("## Signs, `signe-*` files", summary)
        self.assertEqual([row["signs"]["Articulation"]["matched"] for row in rows], [1, 1])


if __name__ == "__main__":
    unittest.main()
