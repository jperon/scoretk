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

"""Force the Leland music fonts in the main score of an .mscx file.

Usage: force_leland.py <input.mscx> <output.mscx>

Only the primary ``museScore/Score/Style`` is touched: ``musicalSymbolFont``
and ``musicalTextFont`` are replaced when present, created when absent, and a
missing ``<Style>`` is inserted after ``<Division>``. Everything else is kept
byte for byte. The standard library only.
"""

from __future__ import annotations

import sys
import xml.parsers.expat as expat
from pathlib import Path

# MuseScore 4.7.4 defaults: `engraving/style/styledef.cpp:590-591`
# (`musicalSymbolFont` Leland, `musicalTextFont` Leland Text), also the 3.02+
# legacy defaults (`engraving/data/styles/legacy-style-defaults-v302.mss:352-353`).
KEYS = (
    (b"musicalSymbolFont", b"Leland"),
    (b"musicalTextFont", b"Leland Text"),
)


def _tag_end(data: bytes, start: int) -> int:
    """Return the index just past the '>' closing the tag at `start`."""
    quote = None
    i = start + 1
    while i < len(data):
        byte = data[i]
        if quote is not None:
            if byte == quote:
                quote = None
        elif byte in (ord('"'), ord("'")):
            quote = byte
        elif byte == ord(">"):
            return i + 1
        i += 1
    raise ValueError(f"unterminated tag at byte {start}")


def _element_end(data: bytes, rec: dict) -> int:
    return rec["open_end"] if rec["self_closing"] else rec["close_end"]


def _line_indent(data: bytes, position: int) -> tuple[int, bytes]:
    """Line start and leading whitespace before `position`, if any."""
    line_start = data.rfind(b"\n", 0, position) + 1
    return line_start, data[line_start:position]


def _eol(data: bytes, position: int) -> bytes:
    return b"\r\n" if data[position:position + 2] == b"\r\n" else b"\n"


def _new_style_block(indent: bytes, eol: bytes) -> bytes:
    # MuseScore writes `<Style>` right after `<Division>` (`engraving/rw/write/writer.cpp:155-160`)
    # and indents the closing tag like its children in the corpus files.
    child = indent + b"  "
    return (
        indent + b"<Style>" + eol
        + b"".join(
            child + b"<" + key + b">" + value + b"</" + key + b">" + eol
            for key, value in KEYS
        )
        + child + b"</Style>" + eol
    )


def transform_bytes(data: bytes) -> bytes:
    """Return `data` with Leland forced in the primary score's `<Style>`."""
    parser = expat.ParserCreate()
    stack: list[tuple[str, dict]] = []
    state: dict = {
        "primary_score": None,
        "primary_score_seen": False,
        "division": None,
        "style": None,
        "keys": {key: [] for key, _ in KEYS},
        "score_start": None,
    }

    def start_element(name: str, _attrs: dict) -> None:
        start = parser.CurrentByteIndex
        open_end = _tag_end(data, start)
        rec = {
            "start": start,
            "open_end": open_end,
            "self_closing": data[open_end - 2] == ord("/"),
            "close_start": None,
            "close_end": None,
        }
        path = tuple(entry[0] for entry in stack) + (name,)
        stack.append((name, rec))

        if path == ("museScore", "Score"):
            state["primary_score_seen"] = True
            state["score_start"] = rec
        elif path == ("museScore", "Score", "Division"):
            if state["division"] is None:
                state["division"] = rec
        elif path == ("museScore", "Score", "Style"):
            if state["style"] is None:
                state["style"] = rec
        elif len(path) == 4 and path[:3] == ("museScore", "Score", "Style"):
            key = name.encode("ascii")
            if key in state["keys"]:
                state["keys"][key].append(rec)

    def end_element(name: str) -> None:
        entry_name, rec = stack.pop()
        if entry_name != name:
            raise ValueError(f"mismatched XML element {entry_name!r} / {name!r}")
        if rec["self_closing"]:
            rec["close_start"] = rec["start"]
            rec["close_end"] = rec["open_end"]
        else:
            close_start = parser.CurrentByteIndex
            rec["close_start"] = close_start
            rec["close_end"] = _tag_end(data, close_start)

    parser.StartElementHandler = start_element
    parser.EndElementHandler = end_element
    parser.Parse(data, True)

    if not state["primary_score_seen"]:
        raise ValueError("no primary museScore/Score element")

    changes: list[tuple[int, int, bytes]] = []
    style = state["style"]

    if style is not None and style["self_closing"]:
        raw_open = data[style["start"]:style["open_end"]]
        open_tag = raw_open[:-2].rstrip() + b">"
        line_start, prefix = _line_indent(data, style["start"])
        if prefix.strip():
            indent = b""
            eol = b"\n"
        else:
            indent = prefix
            eol = _eol(data, style["open_end"])
        child = indent + b"  "
        block = (
            open_tag + eol
            + b"".join(
                child + b"<" + key + b">" + value + b"</" + key + b">" + eol
                for key, value in KEYS
            )
            + child + b"</Style>"
        )
        changes.append((style["start"], style["open_end"], block))
    else:
        present = set()
        for key, value in KEYS:
            records = state["keys"][key]
            if records:
                present.add(key)
            for rec in records:
                tag = b"<" + key + b">" + value + b"</" + key + b">"
                if rec["self_closing"]:
                    changes.append((rec["start"], rec["open_end"], tag))
                else:
                    changes.append((rec["open_end"], rec["close_start"], value))

        missing = [(key, value) for key, value in KEYS if key not in present]
        if style is None:
            if state["division"] is not None:
                anchor = state["division"]
                anchor_end = _element_end(data, anchor)
                line_start, prefix = _line_indent(data, anchor["start"])
                indent = prefix if not prefix.strip() else b"    "
                eol = _eol(data, anchor_end)
                insert_at = anchor_end + len(eol) if data.startswith(eol, anchor_end) else anchor_end
            else:
                anchor = state["score_start"]
                anchor_end = anchor["open_end"]
                line_start, prefix = _line_indent(data, anchor["start"])
                indent = (prefix if not prefix.strip() else b"") + b"  "
                eol = _eol(data, anchor_end)
                insert_at = anchor_end + len(eol) if data.startswith(eol, anchor_end) else anchor_end
            block = _new_style_block(indent, eol)
            if insert_at == anchor_end:
                block = eol + block
            changes.append((insert_at, insert_at, block))
        elif missing:
            line_start, prefix = _line_indent(data, style["close_start"])
            if not prefix.strip():
                insert_at = line_start
                eol = b"\r\n" if data[line_start - 2:line_start] == b"\r\n" else b"\n"
                block = b"".join(
                    prefix + b"<" + key + b">" + value + b"</" + key + b">" + eol
                    for key, value in missing
                )
            else:
                insert_at = style["close_start"]
                block = b"".join(
                    b"<" + key + b">" + value + b"</" + key + b">"
                    for key, value in missing
                )
            changes.append((insert_at, insert_at, block))

    changes.sort(key=lambda change: change[0])
    pieces = []
    position = 0
    for start, end, replacement in changes:
        if start < position:
            raise ValueError("overlapping edits in primary <Style>")
        pieces.append(data[position:start])
        pieces.append(replacement)
        position = end
    pieces.append(data[position:])
    return b"".join(pieces)


def main(argv: list[str]) -> int:
    if len(argv) != 3:
        print("usage: force_leland.py <input.mscx> <output.mscx>", file=sys.stderr)
        return 2
    source = Path(argv[1])
    destination = Path(argv[2])
    destination.write_bytes(transform_bytes(source.read_bytes()))
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
