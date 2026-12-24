#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
#
# Copyright (C) 2026 jperon
#
# Données de `fonts/edwin/` de MuseScore Studio 4.7.4 (tag v4.7.4, commit
# 7688c005ad963ba09ee715aae53dbc7e8c9d5ef8), Copyright (C) MuseScore Limited,
# sous SIL Open Font License 1.1, converties en Rust (fichier généré) en 2026.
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

"""Génère le sous-ensemble de police de texte Edwin (fichier généré).

Usage : python3 -I scripts/gen-edwin-subset.py <dossier-fonts> <dst.rs>

`<dossier-fonts>` contient `Edwin-Roman.otf`, `Edwin-Bold.otf`,
`Edwin-Italic.otf` et `Edwin-BdIta.otf` tels que
livrés par MuseScore 4.7.4 dans `fonts/edwin/`. Comme `gen-smufl-subset.py`,
le script n'utilise que la bibliothèque standard Python : il réutilise son
lecteur CFF/Type2 (cmap, hmtx, charstrings) et sa conversion cubique →
quadratique à 0.5 font unit. Seuls les codepoints réellement utilisés par les
textes du corpus (ASCII étendu et quelques signes typographiques) sont
conservés. La police n'est jamais exécutée, seulement lue.
"""

from __future__ import annotations

import importlib.util
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
SPEC = importlib.util.spec_from_file_location(
    "gen_smufl_subset", os.path.join(HERE, "gen-smufl-subset.py")
)
GEN = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(GEN)

# ASCII imprimable, espace insécable, guillemets et tireurs typographiques,
# signes trouvés dans les paroles/acords du corpus.
CODEPOINTS = frozenset(
    list(range(0x20, 0x7F))
    + list(range(0xA0, 0x100))  # Latin-1 Supplement (incl. Æ, æ, «, », etc.)
    + list(range(0x100, 0x180))  # Latin Extended-A (incl. Œ, œ, Š, etc.)
    + [
        0x0192, 0x01FA, 0x01FB, 0x01FC, 0x01FD, 0x01FE, 0x01FF,
        0x0218, 0x0219, 0x021A, 0x021B,
        0x0237,
        0x02BB, 0x02BC,
        0x02C6, 0x02C7, 0x02C9, 0x02D8, 0x02D9, 0x02DA, 0x02DB, 0x02DC, 0x02DD,
        0x1E80, 0x1E81, 0x1E82, 0x1E83, 0x1E84, 0x1E85,
        0x1EF2, 0x1EF3,
        0x2013, 0x2014, 0x2018, 0x2019, 0x201C, 0x201D, 0x2026, 0x266D,
        0xFB00, 0xFB01, 0xFB02, 0xFB03, 0xFB04,
    ]
)


def parse_font(path: str) -> dict:
    """Lit une OTF CFF : (codepoint → avance, contours, arêtes)."""
    font = open(path, "rb").read()
    tables = GEN.sfnt_tables(font)
    cff = tables["CFF "][0]
    names, pos = GEN.read_index(font, cff + 4)
    names = [name.decode("latin-1") for name in names]
    tops, pos = GEN.read_index(font, pos)
    strings, pos = GEN.read_index(font, pos)
    strings = [value.decode("latin-1") for value in strings]
    glob_subrs, _ = GEN.read_index(font, pos)
    top = GEN.read_dict(tops[0], strings)
    charstrings, _ = GEN.read_index(font, cff + int(top.get(17, [0])[0]))
    count = len(charstrings)
    charset_offset = int(top.get(15, [0])[0])
    fmt = GEN.u8(font, cff + charset_offset)
    charset = []
    pos = cff + charset_offset + 1
    if fmt == 0:
        for _ in range(count - 1):
            charset.append(GEN.sid_name(GEN.u16(font, pos), strings))
            pos += 2
    elif fmt in (1, 2):
        while len(charset) < count - 1:
            sid = GEN.u16(font, pos)
            pos += 2
            n_left = GEN.u8(font, pos) if fmt == 1 else GEN.u16(font, pos)
            pos += 1 if fmt == 1 else 2
            charset.extend(
                GEN.sid_name(sid + offset, strings) for offset in range(n_left + 1)
            )
    else:
        raise ValueError("format de charset CFF inconnu : %d" % fmt)
    glyph_names = [".notdef"] + charset
    private_size = int(top.get(18, [0, 0])[0])
    private_offset = int(top.get(18, [0, 0])[1])
    private_start = cff + private_offset
    private = GEN.read_dict(font[private_start:private_start + private_size], strings)
    local_offset = int(private.get(19, [0])[0])
    local_subrs = []
    if local_offset:
        local_subrs, _ = GEN.read_index(font, private_start + local_offset)
    by_name = GEN.read_cmap(font, tables["cmap"][0], glyph_names)
    reverse = {code: name for name, code in by_name.items()}
    advances = GEN.read_advances(font, tables["hmtx"][0], len(glyph_names))

    result = {}
    for cp in sorted(CODEPOINTS):
        name = reverse.get(cp)
        if name is None or name not in by_name:
            continue
        index = glyph_names.index(name)
        outline = GEN.Outline(local_subrs, glob_subrs)
        outline.run(charstrings[index])
        edges = GEN.glyph_edges(outline.contours)
        points = []
        for contour in outline.contours:
            points.extend((item[1], item[2]) for item in contour)
        for item in edges:
            if item[0] == "M":
                points.append(tuple(item[1]))
            else:
                points.append(tuple(item[-1]))
        if not points:
            continue
        bbox = (
            round(min(point[0] for point in points)),
            round(min(point[1] for point in points)),
            round(max(point[0] for point in points)),
            round(max(point[1] for point in points)),
        )
        result[cp] = (advances[index], bbox, edges)
    return result


# (table name, font file), in emission order.
FACES = [
    ("EDWIN_ROMAN", "Edwin-Roman.otf"),
    ("EDWIN_BOLD", "Edwin-Bold.otf"),
    ("EDWIN_ITALIC", "Edwin-Italic.otf"),
    ("EDWIN_BOLD_ITALIC", "Edwin-BdIta.otf"),
]


def space_advance(path: str) -> int:
    """`hmtx` advance of U+0020, whose glyph has no outline to subset."""
    font = open(path, "rb").read()
    tables = GEN.sfnt_tables(font)
    cff = tables["CFF "][0]
    _, pos = GEN.read_index(font, cff + 4)
    tops, pos = GEN.read_index(font, pos)
    strings, _ = GEN.read_index(font, pos)
    strings = [value.decode("latin-1") for value in strings]
    top = GEN.read_dict(tops[0], strings)
    charstrings, _ = GEN.read_index(font, cff + int(top.get(17, [0])[0]))
    charset_offset = int(top.get(15, [0])[0])
    names = [".notdef"]
    pos = cff + charset_offset + 1
    fmt = GEN.u8(font, cff + charset_offset)
    while len(names) < len(charstrings):
        sid = GEN.u16(font, pos)
        pos += 2
        n_left = 0
        if fmt:
            n_left = GEN.u8(font, pos) if fmt == 1 else GEN.u16(font, pos)
            pos += 1 if fmt == 1 else 2
        names.extend(GEN.sid_name(sid + i, strings) for i in range(n_left + 1))
    by_name = GEN.read_cmap(font, tables["cmap"][0], names)
    name = next(n for n, code in by_name.items() if code == 0x20)
    return GEN.read_advances(font, tables["hmtx"][0], len(names))[names.index(name)]


def esc(text):
    return text.replace("\\", "\\\\").replace('"', '\\"')


def main():
    if len(sys.argv) != 3:
        sys.exit("usage : gen-edwin-subset.py <dossier-fonts> <dst.rs>")
    font_dir, destination = sys.argv[1], sys.argv[2]
    faces = [
        (name, parse_font(os.path.join(font_dir, file)))
        for name, file in FACES
    ]

    edge_lines = []
    edge_start = 0

    def emit(style):
        nonlocal edge_start
        lines = []
        for cp, (advance, bbox, edges) in style.items():
            start = edge_start
            cx = cy = 0
            for op in edges:
                if op[0] == "M":
                    cx, cy = round(op[1][0]), round(op[1][1])
                    edge_lines.append("    Edge::Move(%d, %d)," % (cx, cy))
                elif op[0] == "L":
                    x, y = round(op[1][0]), round(op[1][1])
                    edge_lines.append("    Edge::Line(%d, %d)," % (x - cx, y - cy))
                    cx, cy = x, y
                else:
                    q1, q2 = op[1], op[2]
                    qx, qy = round(q1[0]), round(q1[1])
                    x, y = round(q2[0]), round(q2[1])
                    edge_lines.append(
                        "    Edge::Quad(%d, %d, %d, %d),"
                        % (qx - cx, qy - cy, x - cx, y - cy)
                    )
                    cx, cy = x, y
            edge_start += len(edges)
            lines.append(
                '    TextGlyph { codepoint: 0x%04X, advance: %d, bbox: [%d, %d, %d, %d], '
                'edges: (%d, %d) },'
                % (cp, advance, *bbox, start, len(edges))
            )
        return lines

    # Roman and Bold come first, so that their tables and edge offsets do
    # not depend on the italic faces appended after them.
    tables = [(name, style, emit(style)) for name, style in faces]
    spaces = [
        space_advance(os.path.join(font_dir, file)) for _, file in FACES
    ]

    header = '''// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Données de `fonts/edwin/` de MuseScore Studio 4.7.4, Copyright (C)
// MuseScore Limited, sous SIL Open Font License 1.1, converties en Rust
// (fichier généré) en 2026.
//
// This program is free software: you can redistribute it and/or modify it
// under the terms of the GNU General Public License version 3 as published by
// the Free Software Foundation.
//
// This program is distributed in the hope that it will be useful, but WITHOUT
// ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or
// FITNESS FOR A PARTICULAR PURPOSE. See the GNU General Public License for
// more details.
//
// You should have received a copy of the GNU General Public License along with
// this program. If not, see the LICENSE file at the root of this repository or
// <https://www.gnu.org/licenses/gpl-3.0.html>.

//! Sous-ensemble de police de texte Edwin — **fichier généré, ne pas éditer à
//! la main**.
//!
//! Régénéré par `python3 -I scripts/gen-edwin-subset.py
//! crates/scoretk-smufl/fonts/edwin crates/scoretk-smufl/src/text.rs`.
//! Coordonnées en font units (em = 1000, une portée = 250 unités), telles que
//! `scoretk_smufl::Edge` les interprète pour la police Leland.

use crate::Edge;

/// Un glyphe de texte Edwin : avance, boîte et arêtes dans `TEXT_EDGES`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextGlyph {
    pub codepoint: u16,
    /// Avance horizontale en font units.
    pub advance: i16,
    /// Boîte englobante en font units (x_min, y_min, x_max, y_max).
    pub bbox: [i16; 4],
    /// (première arête, nombre d'arêtes) dans `TEXT_EDGES`.
    pub edges: (u16, u16),
}

'''
    with open(destination, "w", encoding="utf-8") as out:
        out.write(header)
        for (name, style, lines), space in zip(tables, spaces):
            out.write("/// Space advance of the face, in font units.\n")
            out.write("pub const %s_SPACE: i32 = %d;\n\n" % (name, space))
            out.write("#[rustfmt::skip]\n")
            out.write("pub const %s: [TextGlyph; %d] = [\n" % (name, len(style)))
            out.write("\n".join(lines) + "\n];\n\n")
        out.write("#[allow(clippy::large_const_arrays)]\n#[rustfmt::skip]\n")
        out.write("pub const TEXT_EDGES: [Edge; %d] = [\n" % len(edge_lines))
        out.write("\n".join(edge_lines) + "\n];\n")
    print(
        "Edwin : %s, %d arêtes"
        % (
            ", ".join("%s %d glyphes" % (n, len(t)) for n, t in faces),
            len(edge_lines),
        )
    )


if __name__ == "__main__":
    main()
