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

"""Tests of force_leland.py, with the Python standard library only.

Usage: python3 -I scripts/oracle/engrave/test_force_leland.py
"""

from __future__ import annotations

import sys
import unittest
from pathlib import Path

# force_leland.py is a script next to this test, not an installed module.
sys.path.insert(0, str(Path(__file__).resolve().parent))
from force_leland import transform_bytes  # noqa: E402

HEADER = '<?xml version="1.0" encoding="UTF-8"?>\n<museScore version="3.01">\n'
SCORE_OPEN = '  <Score>\n'
SCORE_CLOSE = '  </Score>\n</museScore>\n'

LELAND_KEYS = (
    '      <musicalSymbolFont>Leland</musicalSymbolFont>\n'
    '      <musicalTextFont>Leland Text</musicalTextFont>\n'
)


def transform(text: str) -> str:
    return transform_bytes(text.encode("utf-8")).decode("utf-8")


class ForceLelandTest(unittest.TestCase):
    def test_missing_style_is_created_after_division(self) -> None:
        source = (
            HEADER + SCORE_OPEN
            + '    <Division>480</Division>\n'
            + '    <showInvisible>1</showInvisible>\n'
            + SCORE_CLOSE
        )
        expected = (
            HEADER + SCORE_OPEN
            + '    <Division>480</Division>\n'
            + '    <Style>\n'
            + LELAND_KEYS
            + '      </Style>\n'
            + '    <showInvisible>1</showInvisible>\n'
            + SCORE_CLOSE
        )
        self.assertEqual(transform(source), expected)

    def test_style_without_font_keys_keeps_its_bytes(self) -> None:
        source = (
            HEADER + SCORE_OPEN
            + '    <Division>480</Division>\n'
            + '    <Style>\n'
            + '      <Spatium>1.76389</Spatium>\n'
            + '      <hideEmptyStaves>1</hideEmptyStaves>\n'
            + '      </Style>\n'
            + '    <showInvisible>1</showInvisible>\n'
            + SCORE_CLOSE
        )
        expected = (
            HEADER + SCORE_OPEN
            + '    <Division>480</Division>\n'
            + '    <Style>\n'
            + '      <Spatium>1.76389</Spatium>\n'
            + '      <hideEmptyStaves>1</hideEmptyStaves>\n'
            + LELAND_KEYS
            + '      </Style>\n'
            + '    <showInvisible>1</showInvisible>\n'
            + SCORE_CLOSE
        )
        self.assertEqual(transform(source), expected)

    def test_emmentaler_style_replaces_only_the_two_values(self) -> None:
        source = (
            HEADER + SCORE_OPEN
            + '    <Division>480</Division>\n'
            + '    <Style>\n'
            + '      <hideEmptyStaves>1</hideEmptyStaves>\n'
            + '      <musicalSymbolFont>Emmentaler</musicalSymbolFont>\n'
            + '      <musicalTextFont>MScore Text</musicalTextFont>\n'
            + '      <Spatium>1.76389</Spatium>\n'
            + '      </Style>\n'
            + '    <showInvisible>1</showInvisible>\n'
            + SCORE_CLOSE
        )
        expected = source.replace("Emmentaler", "Leland").replace(
            "MScore Text", "Leland Text"
        )
        self.assertEqual(transform(source), expected)

    def test_one_missing_key_is_added_and_the_other_replaced(self) -> None:
        source = (
            HEADER + SCORE_OPEN
            + '    <Division>480</Division>\n'
            + '    <Style>\n'
            + '      <musicalSymbolFont>Emmentaler</musicalSymbolFont>\n'
            + '      <Spatium>1.76389</Spatium>\n'
            + '      </Style>\n'
            + SCORE_CLOSE
        )
        expected = (
            HEADER + SCORE_OPEN
            + '    <Division>480</Division>\n'
            + '    <Style>\n'
            + '      <musicalSymbolFont>Leland</musicalSymbolFont>\n'
            + '      <Spatium>1.76389</Spatium>\n'
            + '      <musicalTextFont>Leland Text</musicalTextFont>\n'
            + '      </Style>\n'
            + SCORE_CLOSE
        )
        self.assertEqual(transform(source), expected)

    def test_nested_part_score_is_untouched(self) -> None:
        source = (
            HEADER + SCORE_OPEN
            + '    <Division>480</Division>\n'
            + '    <Style>\n'
            + '      <musicalSymbolFont>Emmentaler</musicalSymbolFont>\n'
            + '      </Style>\n'
            + '    <Excerpt>\n'
            + '      <Score>\n'
            + '        <Style>\n'
            + '          <musicalSymbolFont>Emmentaler</musicalSymbolFont>\n'
            + '          <musicalTextFont>MScore Text</musicalTextFont>\n'
            + '          </Style>\n'
            + '        <Division>480</Division>\n'
            + '        </Score>\n'
            + '      </Excerpt>\n'
            + SCORE_CLOSE
        )
        expected = (
            HEADER + SCORE_OPEN
            + '    <Division>480</Division>\n'
            + '    <Style>\n'
            + '      <musicalSymbolFont>Leland</musicalSymbolFont>\n'
            + '      <musicalTextFont>Leland Text</musicalTextFont>\n'
            + '      </Style>\n'
            + '    <Excerpt>\n'
            + '      <Score>\n'
            + '        <Style>\n'
            + '          <musicalSymbolFont>Emmentaler</musicalSymbolFont>\n'
            + '          <musicalTextFont>MScore Text</musicalTextFont>\n'
            + '          </Style>\n'
            + '        <Division>480</Division>\n'
            + '        </Score>\n'
            + '      </Excerpt>\n'
            + SCORE_CLOSE
        )
        self.assertEqual(transform(source), expected)

    def test_rest_of_file_is_identical_to_the_byte(self) -> None:
        source = (
            HEADER + SCORE_OPEN
            + '    <Division>480</Division>\n'
            + '    <Style>\n'
            + '      <musicalSymbolFont>Emmentaler</musicalSymbolFont>\n'
            + '      <Spatium>1.76389</Spatium>\n'
            + '      </Style>\n'
            + '    <!-- commentaire à garder -->\n'
            + '    <metaTag name="workTitle">éàü</metaTag>\n'
            + '    <Part id="1">\n'
            + '      <trackName>Flûte</trackName>\n'
            + '      </Part>\n'
            + SCORE_CLOSE
        )
        expected = source.replace(
            '<musicalSymbolFont>Emmentaler</musicalSymbolFont>',
            '<musicalSymbolFont>Leland</musicalSymbolFont>',
        ).replace(
            '      </Style>',
            '      <musicalTextFont>Leland Text</musicalTextFont>\n'
            '      </Style>',
        )
        self.assertEqual(transform(source), expected)

    def test_transform_is_idempotent(self) -> None:
        source = (
            HEADER + SCORE_OPEN
            + '    <Division>480</Division>\n'
            + SCORE_CLOSE
        )
        once = transform_bytes(source.encode("utf-8"))
        self.assertEqual(transform_bytes(once), once)


if __name__ == "__main__":
    unittest.main()
