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
from compare import parse_svg  # noqa: E402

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


class ParseSvgTest(unittest.TestCase):
    def parse(self, content: str) -> dict:
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "page.svg"
            path.write_text(content, encoding="utf-8")
            return parse_svg(path)

    def test_start_barline_does_not_shift_measure_widths(self) -> None:
        # MuseScore draws a start bar line at the staff's left edge
        # (local x about 0.1 sp here); scoretk does not draw it on
        # ungrouped staves.
        with_start = self.parse(svg([1, 200, 500, 900]))
        without_start = self.parse(svg([200, 500, 900]))
        self.assertEqual(with_start["measure_widths"], without_start["measure_widths"])
        self.assertEqual(with_start["measure_widths"], [20.0, 30.0, 40.0])

    def test_start_barline_still_counts_as_an_element(self) -> None:
        with_start = self.parse(svg([1, 200, 500, 900]))
        without_start = self.parse(svg([200, 500, 900]))
        self.assertEqual(len(with_start["BarLine"]), 4)
        self.assertEqual(len(without_start["BarLine"]), 3)


if __name__ == "__main__":
    unittest.main()
