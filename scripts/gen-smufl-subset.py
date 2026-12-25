#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
#
# Copyright (C) 2026 jperon
#
# Données de `fonts/leland/` de MuseScore Studio 4.7.4 (tag v4.7.4, commit
# 7688c005ad963ba09ee715aae53dbc7e8c9d5ef8), Copyright (C) MuseScore BVBA and
# Klaus Rettinghaus, sous SIL Open Font License 1.1, et des glyphes de tête de
# note et de respiration de `fonts/bravura/` (même étiquette), Copyright © 2015
# Steinberg Media Technologies GmbH, sous SIL Open Font License 1.1, convertis
# en Rust (fichier généré) en 2026.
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

"""Génère le sous-ensemble SMuFL de `scoretk-smufl` (fichier généré).

Usage : python3 -I scripts/gen-smufl-subset.py <dossier-fonts> <dst.rs>

`<dossier-fonts>` contient `Leland.otf` et `leland_metadata.json` tels que
livrés par MuseScore 4.7.4 dans `fonts/leland/`. Le script n'utilise que la
bibliothèque standard Python : il analyse lui-même la table CFF (TYPE2
charstrings), la table `cmap` et `hmtx`, puis convertit les cubiques en
quadratiques avec une tolérance d'un demi font unit (em = 1000, 1 portée =
250 unités), plus stricte que le seuil d'un unité proposé en P0. Il est donc reproductible sous `python3 -I`, sans fontTools ni
dépendance tierce ; la police n'est jamais exécutée, seulement lue.

La sortie contient : les contours (Move/Line/Quad en coordonnées relatives),
l'avance et la bbox de chaque glyphe, les ancres SMuFL et les
`engravingDefaults` (fixed point 1/1024 portée).

Le dossier voisin `bravura/` (à côté de `<dossier-fonts>`) fournit `Bravura.otf`
et `bravura_metadata.json` : seuls les glyphes de la table `noteHeads`
(`dom/note.cpp:89-318`) et les respirations/césures de `Breath::BREATH_LIST`
(`dom/breath.cpp:39-50`) absents de Leland sont lus dans Bravura, d'après la
liste explicite `BRAVURA_GLYPHS` ci-dessous (leurs codepoints SMuFL).
"""

from __future__ import annotations

import json
import os
import struct
import sys

UPEM = 1000
SPATIUM_UNITS = UPEM // 4  # SMuFL : une portée = 1/4 de l'em
TOLERANCE = 0.5            # erreur maximale de Cu2Qu, en font units

# Lesfamilles que l'engraver est susceptible d'émettre (§ 9.4 de
# docs/agents/engraving.md). Les clefs nommées `gClef`/`fClef`/`cClef` et le
# point d'augmentation sont ajoutés explicitement : ils ne commencent pas par
# `clef`/`dot`.
FAMILIES = (
    "notehead", "clef", "accidental", "rest", "flag", "beam", "dot",
    "dynamic", "artic", "slur", "tie", "fermata", "trill", "turn",
    "breath", "caesura", "timeSig", "barline", "bracket", "brace",
    "pedal", "hairpin", "ornament", "fingering", "harmonic", "mordent",
    "arpeggio", "glissando", "repeat", "met",
)
EXPLICIT = frozenset((
    "augmentationDot", "metAugmentationDot",
    # Repeat markers: SMuFL keeps them outside the `repeat` family.
    "segno", "segnoSerpent1", "segnoSerpent2", "coda", "codaSquare",
    # Articulations outside the `artic` family (bowings, mutes, snap pizzicato).
    "stringsUpBow", "stringsUpBowTurned", "stringsDownBow",
    "stringsDownBowTurned", "brassMuteOpen", "brassMuteClosed",
    "pluckedSnapPizzicatoAbove", "pluckedSnapPizzicatoBelow",
    "stringsHarmonic",
    # Line symbols (ottava, pedal, trill).
    "ottava", "quindicesima",
    "keyboardPedalPed", "keyboardPedalUp",
    "keyboardPedalParensLeft", "keyboardPedalParensRight",
    # Trill line.
    "wiggleTrill",
    # Arpeggios.
    "wiggleArpeggiatoUp", "wiggleArpeggiatoUpArrow",
    # Buzz roll (unmeasured tremolo).
    "buzzRoll",
    # Composite, triple and bracketed accidentals (dom/accidental.cpp:58-61,
    # rendering/score/tlayout.cpp:553-558; § 94 de
    # docs/agents/engraving.md). They also match the `accidental` family;
    # listed here so the subset keeps them if that family is narrowed.
    "accidentalNaturalFlat", "accidentalNaturalSharp",
    "accidentalTripleFlat", "accidentalTripleSharp",
    "accidentalParensLeft", "accidentalParensRight",
    "accidentalBracketLeft", "accidentalBracketRight",
))

# Glyphes absents de Leland : table `noteHeads[2][group][type]`
# (`engraving/dom/note.cpp:89-318`) et `Breath::BREATH_LIST`
# (`engraving/dom/breath.cpp:39-50`). Nom SMuFL → codepoint (SMuFL
# `fonts/smufl/glyphnames.json`). Aucun autre glyphe de Bravura n'est embarqué.
BRAVURA_GLYPHS = {
    "breathMarkSalzedo": 0xE4D5,
    "breathMarkTick": 0xE4CF,
    "breathMarkUpbow": 0xE4D0,
    "caesuraThick": 0xE4D2,
    "noteABlack": 0xE197,
    "noteAFlatBlack": 0xE196,
    "noteAFlatHalf": 0xE17F,
    "noteAFlatWhole": 0xE168,
    "noteAHalf": 0xE180,
    "noteASharpBlack": 0xE198,
    "noteASharpHalf": 0xE181,
    "noteASharpWhole": 0xE16A,
    "noteAWhole": 0xE169,
    "noteBBlack": 0xE19A,
    "noteBFlatBlack": 0xE199,
    "noteBFlatHalf": 0xE182,
    "noteBFlatWhole": 0xE16B,
    "noteBHalf": 0xE183,
    "noteBSharpBlack": 0xE19B,
    "noteBSharpHalf": 0xE184,
    "noteBSharpWhole": 0xE16D,
    "noteBWhole": 0xE16C,
    "noteCBlack": 0xE19D,
    "noteCFlatBlack": 0xE19C,
    "noteCFlatHalf": 0xE185,
    "noteCFlatWhole": 0xE16E,
    "noteCHalf": 0xE186,
    "noteCSharpBlack": 0xE19E,
    "noteCSharpHalf": 0xE187,
    "noteCSharpWhole": 0xE170,
    "noteCWhole": 0xE16F,
    "noteDBlack": 0xE1A0,
    "noteDFlatBlack": 0xE19F,
    "noteDFlatHalf": 0xE188,
    "noteDFlatWhole": 0xE171,
    "noteDHalf": 0xE189,
    "noteDSharpBlack": 0xE1A1,
    "noteDSharpHalf": 0xE18A,
    "noteDSharpWhole": 0xE173,
    "noteDWhole": 0xE172,
    "noteDiBlack": 0xEEF2,
    "noteDiHalf": 0xEEE9,
    "noteDiWhole": 0xEEE0,
    "noteDoBlack": 0xE160,
    "noteDoHalf": 0xE158,
    "noteDoWhole": 0xE150,
    "noteEBlack": 0xE1A3,
    "noteEFlatBlack": 0xE1A2,
    "noteEFlatHalf": 0xE18B,
    "noteEFlatWhole": 0xE174,
    "noteEHalf": 0xE18C,
    "noteESharpBlack": 0xE1A4,
    "noteESharpHalf": 0xE18D,
    "noteESharpWhole": 0xE176,
    "noteEWhole": 0xE175,
    "noteFBlack": 0xE1A6,
    "noteFFlatBlack": 0xE1A5,
    "noteFFlatHalf": 0xE18E,
    "noteFFlatWhole": 0xE177,
    "noteFHalf": 0xE18F,
    "noteFSharpBlack": 0xE1A7,
    "noteFSharpHalf": 0xE190,
    "noteFSharpWhole": 0xE179,
    "noteFWhole": 0xE178,
    "noteFaBlack": 0xE163,
    "noteFaHalf": 0xE15B,
    "noteFaWhole": 0xE153,
    "noteFiBlack": 0xEEF6,
    "noteFiHalf": 0xEEED,
    "noteFiWhole": 0xEEE4,
    "noteGBlack": 0xE1A9,
    "noteGFlatBlack": 0xE1A8,
    "noteGFlatHalf": 0xE191,
    "noteGFlatWhole": 0xE17A,
    "noteGHalf": 0xE192,
    "noteGSharpBlack": 0xE1AA,
    "noteGSharpHalf": 0xE193,
    "noteGSharpWhole": 0xE17C,
    "noteGWhole": 0xE17B,
    "noteHBlack": 0xE1AB,
    "noteHHalf": 0xE194,
    "noteHSharpBlack": 0xE1AC,
    "noteHSharpHalf": 0xE195,
    "noteHSharpWhole": 0xE17E,
    "noteHWhole": 0xE17D,
    "noteLaBlack": 0xE165,
    "noteLaHalf": 0xE15D,
    "noteLaWhole": 0xE155,
    "noteLeBlack": 0xEEF9,
    "noteLeHalf": 0xEEF0,
    "noteLeWhole": 0xEEE7,
    "noteLiBlack": 0xEEF8,
    "noteLiHalf": 0xEEEF,
    "noteLiWhole": 0xEEE6,
    "noteMeBlack": 0xEEF5,
    "noteMeHalf": 0xEEEC,
    "noteMeWhole": 0xEEE3,
    "noteMiBlack": 0xE162,
    "noteMiHalf": 0xE15A,
    "noteMiWhole": 0xE152,
    "noteRaBlack": 0xEEF4,
    "noteRaHalf": 0xEEEB,
    "noteRaWhole": 0xEEE2,
    "noteReBlack": 0xE161,
    "noteReHalf": 0xE159,
    "noteReWhole": 0xE151,
    "noteRiBlack": 0xEEF3,
    "noteRiHalf": 0xEEEA,
    "noteRiWhole": 0xEEE1,
    "noteSeBlack": 0xEEF7,
    "noteSeHalf": 0xEEEE,
    "noteSeWhole": 0xEEE5,
    "noteShapeArrowheadLeftBlack": 0xE1C9,
    "noteShapeArrowheadLeftDoubleWhole": 0xECDC,
    "noteShapeArrowheadLeftWhite": 0xE1C8,
    "noteShapeDiamondBlack": 0xE1B9,
    "noteShapeDiamondDoubleWhole": 0xECD4,
    "noteShapeDiamondWhite": 0xE1B8,
    "noteShapeIsoscelesTriangleBlack": 0xE1C5,
    "noteShapeIsoscelesTriangleDoubleWhole": 0xECDA,
    "noteShapeIsoscelesTriangleWhite": 0xE1C4,
    "noteShapeKeystoneBlack": 0xE1C1,
    "noteShapeKeystoneDoubleWhole": 0xECD8,
    "noteShapeKeystoneWhite": 0xE1C0,
    "noteShapeMoonBlack": 0xE1BD,
    "noteShapeMoonDoubleWhole": 0xECD6,
    "noteShapeMoonLeftBlack": 0xE1C7,
    "noteShapeMoonLeftDoubleWhole": 0xECDB,
    "noteShapeMoonLeftWhite": 0xE1C6,
    "noteShapeMoonWhite": 0xE1BC,
    "noteShapeQuarterMoonBlack": 0xE1C3,
    "noteShapeQuarterMoonDoubleWhole": 0xECD9,
    "noteShapeQuarterMoonWhite": 0xE1C2,
    "noteShapeRoundBlack": 0xE1B1,
    "noteShapeRoundDoubleWhole": 0xECD0,
    "noteShapeRoundWhite": 0xE1B0,
    "noteShapeSquareBlack": 0xE1B3,
    "noteShapeSquareDoubleWhole": 0xECD1,
    "noteShapeSquareWhite": 0xE1B2,
    "noteShapeTriangleLeftBlack": 0xE1B7,
    "noteShapeTriangleLeftDoubleWhole": 0xECD3,
    "noteShapeTriangleLeftWhite": 0xE1B6,
    "noteShapeTriangleRightBlack": 0xE1B5,
    "noteShapeTriangleRightDoubleWhole": 0xECD2,
    "noteShapeTriangleRightWhite": 0xE1B4,
    "noteShapeTriangleRoundBlack": 0xE1BF,
    "noteShapeTriangleRoundDoubleWhole": 0xECD7,
    "noteShapeTriangleRoundLeftBlack": 0xE1CB,
    "noteShapeTriangleRoundLeftDoubleWhole": 0xECDD,
    "noteShapeTriangleRoundLeftWhite": 0xE1CA,
    "noteShapeTriangleRoundWhite": 0xE1BE,
    "noteShapeTriangleUpBlack": 0xE1BB,
    "noteShapeTriangleUpDoubleWhole": 0xECD5,
    "noteShapeTriangleUpWhite": 0xE1BA,
    "noteSiBlack": 0xE167,
    "noteSiHalf": 0xE15F,
    "noteSiWhole": 0xE157,
    "noteSoBlack": 0xE164,
    "noteSoHalf": 0xE15C,
    "noteSoWhole": 0xE154,
    "noteTeBlack": 0xEEFA,
    "noteTeHalf": 0xEEF1,
    "noteTeWhole": 0xEEE8,
    "noteTiBlack": 0xE166,
    "noteTiHalf": 0xE15E,
    "noteTiWhole": 0xE156,
    "noteheadCircleXDoubleWhole": 0xE0B0,
    "noteheadCircleXHalf": 0xE0B2,
    "noteheadCircleXWhole": 0xE0B1,
    "noteheadCircledBlack": 0xE0E4,
    "noteheadCircledBlackLarge": 0xE0E8,
    "noteheadCircledDoubleWhole": 0xE0E7,
    "noteheadCircledDoubleWholeLarge": 0xE0EB,
    "noteheadCircledHalf": 0xE0E5,
    "noteheadCircledHalfLarge": 0xE0E9,
    "noteheadCircledWhole": 0xE0E6,
    "noteheadCircledWholeLarge": 0xE0EA,
    "noteheadDiamondBlackOld": 0xE0E2,
    "noteheadDiamondDoubleWholeOld": 0xE0DF,
    "noteheadDiamondHalfOld": 0xE0E1,
    "noteheadDiamondWholeOld": 0xE0E0,
    "noteheadDoubleWholeWithX": 0xE0B4,
    "noteheadHalfWithX": 0xE0B6,
    "noteheadHeavyX": 0xE0F8,
    "noteheadHeavyXHat": 0xE0F9,
    "noteheadLargeArrowDownBlack": 0xE0F4,
    "noteheadLargeArrowDownDoubleWhole": 0xE0F1,
    "noteheadLargeArrowDownHalf": 0xE0F3,
    "noteheadLargeArrowDownWhole": 0xE0F2,
    "noteheadLargeArrowUpBlack": 0xE0F0,
    "noteheadLargeArrowUpDoubleWhole": 0xE0ED,
    "noteheadLargeArrowUpHalf": 0xE0EF,
    "noteheadLargeArrowUpWhole": 0xE0EE,
    "noteheadPlusDoubleWhole": 0xE0AC,
    "noteheadPlusHalf": 0xE0AE,
    "noteheadPlusWhole": 0xE0AD,
    "noteheadSlashDiamondWhite": 0xE104,
    "noteheadSlashHorizontalEnds": 0xE101,
    "noteheadSlashWhiteDoubleWhole": 0xE10A,
    "noteheadSlashWhiteHalf": 0xE103,
    "noteheadSlashWhiteWhole": 0xE102,
    "noteheadTriangleDownBlack": 0xE0C7,
    "noteheadTriangleDownDoubleWhole": 0xE0C3,
    "noteheadTriangleDownHalf": 0xE0C5,
    "noteheadTriangleDownWhole": 0xE0C4,
    "noteheadTriangleUpDoubleWhole": 0xE0BA,
    "noteheadTriangleUpHalf": 0xE0BC,
    "noteheadTriangleUpWhole": 0xE0BB,
    "noteheadVoidWithX": 0xE0B7,
    "noteheadWholeWithX": 0xE0B5,
    "noteheadXDoubleWhole": 0xE0A6,
    "noteheadXHalf": 0xE0A8,
    "noteheadXWhole": 0xE0A7,
    "swissRudimentsNoteheadBlackDouble": 0xEE72,
    "swissRudimentsNoteheadBlackFlam": 0xEE70,
    "swissRudimentsNoteheadHalfDouble": 0xEE73,
    "swissRudimentsNoteheadHalfFlam": 0xEE71,
}


def keep(name: str) -> bool:
    return name.startswith(FAMILIES) or "Clef" in name or name in EXPLICIT


# ---------------------------------------------------------------------------
# Lecture SFNT (std only)
# ---------------------------------------------------------------------------

def u8(buf: bytes, pos: int) -> int:
    return buf[pos]


def u16(buf: bytes, pos: int) -> int:
    return struct.unpack_from(">H", buf, pos)[0]


def i16(buf: bytes, pos: int) -> int:
    return struct.unpack_from(">h", buf, pos)[0]


def u32(buf: bytes, pos: int) -> int:
    return struct.unpack_from(">I", buf, pos)[0]


def sfnt_tables(buf: bytes) -> dict[str, tuple[int, int]]:
    tables = {}
    for index in range(u16(buf, 4)):
        start = 12 + 16 * index
        tag = buf[start:start + 4].decode("latin-1")
        tables[tag] = (u32(buf, start + 8), u32(buf, start + 12))
    return tables


def read_index(buf: bytes, pos: int) -> tuple[list[bytes], int]:
    """INDEX CFF : (éléments, position juste après l'INDEX)."""
    count = u16(buf, pos)
    pos += 2
    if count == 0:
        return [], pos
    off_size = u8(buf, pos)
    pos += 1
    offsets = []
    for _ in range(count + 1):
        value = 0
        for byte in buf[pos:pos + off_size]:
            value = (value << 8) | byte
        pos += off_size
        offsets.append(value)
    start = pos + offsets[0] - 1
    items = [
        buf[start + offsets[i] - 1:start + offsets[i + 1] - 1]
        for i in range(count)
    ]
    return items, pos + offsets[-1] - 1


def read_dict(raw: bytes, strings: list[str]) -> dict[int, list[float]]:
    result: dict[int, list[float]] = {}
    stack: list[float] = []
    pos = 0
    while pos < len(raw):
        byte = raw[pos]
        pos += 1
        if byte <= 21:
            operator = 1200 + raw[pos] if byte == 12 else byte
            if byte == 12:
                pos += 1
            result.setdefault(operator, []).extend(stack)
            stack = []
            if operator == 19:  # Subrs : l'INDEX suit, ce n'est plus un DICT
                break
        elif byte == 28:
            stack.append(i16(raw, pos))
            pos += 2
        elif byte == 29:
            stack.append(struct.unpack_from(">i", raw, pos)[0])
            pos += 4
        elif byte == 30:
            # Nombre réel CFF (BlueValues, StdHW…) : lu pour avancer, puis
            # ignoré — les DICT ne servent ici qu'à trouver les INDEX.
            done = False
            while not done and pos < len(raw):
                pair = raw[pos]
                pos += 1
                for nibble in (pair >> 4, pair & 0x0F):
                    if nibble == 0x0F:
                        done = True
                        break
            stack.append(0.0)
        elif 32 <= byte <= 246:
            stack.append(byte - 139)
        elif 247 <= byte <= 250:
            stack.append((byte - 247) * 256 + raw[pos] + 108)
            pos += 1
        elif 251 <= byte <= 254:
            stack.append(-(byte - 251) * 256 - raw[pos] - 108)
            pos += 1
        elif byte == 255:
            stack.append(struct.unpack_from(">i", raw, pos)[0] / 65536.0)
            pos += 4
    return result


def sid_name(sid: int, strings: list[str]) -> str:
    # Les noms standard SIDs ne font pas partie du sous-ensemble notationnel
    # (vérifié sur la police 4.7.4) : un nom factice suffit à les ignorer.
    if sid < 391:
        return "std%d" % sid
    return strings[sid - 391]


def read_cmap(buf: bytes, start: int, glyph_names: list[str]) -> dict[str, int]:
    """Table cmap (format 4 ou 12) : nom de glyphe → codepoint Unicode."""
    result: dict[str, int] = {}
    for index in range(u16(buf, start + 2)):
        record = start + 4 + 8 * index
        platform, encoding, offset = (
            u16(buf, record), u16(buf, record + 2), u32(buf, record + 4)
        )
        pos = start + offset
        fmt = u16(buf, pos)
        if fmt == 4:
            seg_count = u16(buf, pos + 6) // 2
            ends = pos + 14
            starts = ends + seg_count * 2 + 2
            deltas = starts + seg_count * 2
            ranges = deltas + seg_count * 2
            for seg in range(seg_count):
                end = u16(buf, ends + 2 * seg)
                first = u16(buf, starts + 2 * seg)
                delta = struct.unpack_from(">h", buf, deltas + 2 * seg)[0]
                roffset = u16(buf, ranges + 2 * seg)
                if first == 0xFFFF:
                    continue
                for code in range(first, end + 1):
                    if roffset == 0:
                        glyph = (code + delta) & 0xFFFF
                    else:
                        addr = ranges + 2 * seg + roffset + 2 * (code - first)
                        glyph = u16(buf, addr)
                        if glyph:
                            glyph = (glyph + delta) & 0xFFFF
                    if 0 < glyph < len(glyph_names):
                        result.setdefault(glyph_names[glyph], code)
        elif fmt == 12:
            groups = u32(buf, pos + 12)
            for group in range(groups):
                entry = pos + 16 + 12 * group
                first, last, glyph = (
                    u32(buf, entry), u32(buf, entry + 4), u32(buf, entry + 8)
                )
                if last - first > 0x10000:
                    continue
                for code in range(first, last + 1):
                    index = glyph + code - first
                    if 0 < index < len(glyph_names):
                        result.setdefault(glyph_names[index], code)
    return result


def read_advances(buf: bytes, start: int, count: int) -> list[int]:
    """hmtx : `numHMetrics` avances complètes, puis des lsb seuls."""
    hhea = sfnt_tables(buf)["hhea"][0]
    number = u16(buf, hhea + 34)
    number = min(number, count)
    advances = [u16(buf, start + 4 * i) for i in range(number)]
    if not advances:
        advances = [0]
    return advances + [advances[-1]] * (count - number)


# ---------------------------------------------------------------------------
# Type2 charstrings (std only)
# ---------------------------------------------------------------------------

def number(byte: int, code: bytes, pos: int) -> tuple[float, int]:
    if byte == 28:
        return i16(code, pos), pos + 2
    if byte == 29:
        return struct.unpack_from(">i", code, pos)[0], pos + 4
    if 32 <= byte <= 246:
        return byte - 139, pos
    if 247 <= byte <= 250:
        return (byte - 247) * 256 + code[pos] + 108, pos + 1
    if 251 <= byte <= 254:
        return -(byte - 251) * 256 - code[pos] - 108, pos + 1
    if byte == 255:
        return struct.unpack_from(">i", code, pos)[0] / 65536.0, pos + 4
    raise ValueError("byte de charstring inattendu : %d" % byte)


def bias(count: int) -> int:
    if count < 1240:
        return 107
    if count < 33900:
        return 1131
    return 32768


class Outline:
    """Interpréteur TYPE2 : contours en coordonnées absolues (font units)."""

    def __init__(self, local: list[bytes], glob_: list[bytes]):
        self.local = local
        self.global_ = glob_
        self.stack: list[float] = []
        self.x = self.y = 0.0
        self.start_x = self.start_y = 0.0
        self.contours: list[list[tuple]] = []
        self.current: list[tuple] = []
        self.hints = 0
        self.mask_bytes: int | None = None
        self.width_taken = False
        self.depth = 0

    def width(self, extra: int) -> list[float]:
        """Retire l'avance éventuelle en tête de la pile (Type2 §4)."""
        args = self.stack
        if not self.width_taken and len(args) > extra:
            args = args[1:]
        self.width_taken = True
        self.stack = []
        return args

    def pop(self) -> float:
        value = self.stack.pop()
        return value

    def end_path(self) -> None:
        if self.current:
            if (self.current[-1][-2], self.current[-1][-1]) != (self.start_x, self.start_y):
                self.current.append(("L", self.start_x, self.start_y))
            self.contours.append(self.current)
            self.current = []

    def move(self, dx: float, dy: float) -> None:
        self.end_path()
        self.x += dx
        self.y += dy
        self.start_x, self.start_y = self.x, self.y
        self.width_taken = True

    def line(self, dx: float, dy: float) -> None:
        x, y = self.x + dx, self.y + dy
        self.current.append(("L", x, y))
        self.x, self.y = x, y

    def curve(self, dx1: float, dy1: float, dx2: float, dy2: float,
              dx3: float, dy3: float) -> None:
        # TYPE2 : chaque delta de courbe est relatif au point précédent,
        # pas toujours au point de départ (CFF §4, rrcurveto).
        c1 = (self.x + dx1, self.y + dy1)
        c2 = (c1[0] + dx2, c1[1] + dy2)
        end = (c2[0] + dx3, c2[1] + dy3)
        self.current.append(("C", self.x, self.y, *c1, *c2, *end))
        self.x, self.y = end

    def vcurve(self, args: list[float]) -> list[float]:
        dya, dxb, dyb, dxc = args[:4]
        rest = args[4:]
        dyc = rest[0] if len(rest) == 1 else 0.0
        self.curve(0, dya, dxb, dyb, dxc, dyc)
        return rest[1:] if len(rest) == 1 else rest

    def hcurve(self, args: list[float]) -> list[float]:
        dxa, dxb, dyb, dyc = args[:4]
        rest = args[4:]
        dxc = rest[0] if len(rest) == 1 else 0.0
        self.curve(dxa, 0, dxb, dyb, dxc, dyc)
        return rest[1:] if len(rest) == 1 else rest

    def run(self, code: bytes) -> None:
        pos = 0
        while pos < len(code):
            byte = code[pos]
            pos += 1
            if byte == 12:  # escape : hflex/flex, absents de Leland
                pos += 1
                self.stack = []
                continue
            if byte == 28 or byte >= 32:  # 29 = callgsubr, 30/31 = courbes
                value, pos = number(byte, code, pos)
                self.stack.append(value)
                continue
            if byte in (1, 3, 18, 23):  # hstem, vstem, hstemhm, vstemhm
                if not self.width_taken and len(self.stack) % 2:
                    self.stack.pop(0)
                self.width_taken = True
                self.hints += len(self.stack) // 2
                self.stack = []
            elif byte in (19, 20):  # hintmask / cntrmask
                if self.mask_bytes is None:
                    if not self.width_taken and len(self.stack) % 2:
                        self.stack.pop(0)
                    self.width_taken = True
                    self.hints += len(self.stack) // 2
                    self.stack = []
                    self.mask_bytes = (self.hints + 7) // 8
                else:
                    self.stack = []
                pos += self.mask_bytes
            elif byte == 4:  # vmoveto
                args = self.width(1)
                self.move(0, args[0])
            elif byte == 21:  # rmoveto
                args = self.width(2)
                self.move(args[0], args[1])
            elif byte == 6:  # hlineto
                for i, value in enumerate(self.stack):
                    if i % 2 == 0:
                        self.line(value, 0)
                    else:
                        self.line(0, value)
                self.stack = []
            elif byte == 7:  # vlineto
                for i, value in enumerate(self.stack):
                    if i % 2 == 0:
                        self.line(0, value)
                    else:
                        self.line(value, 0)
                self.stack = []
            elif byte == 5:  # rlineto
                args = self.stack
                for i in range(0, len(args) - 1, 2):
                    self.line(args[i], args[i + 1])
                self.stack = []
            elif byte == 8:  # rrcurveto
                args = self.stack
                for i in range(0, len(args) - 5, 6):
                    self.curve(*args[i:i + 6])
                self.stack = []
            elif byte == 22:  # hmoveto
                args = self.width(1)
                self.move(args[0], 0)
            elif byte == 27:  # hhcurveto
                args = self.stack
                if len(args) % 2:
                    dy1 = args[0]
                    args = args[1:]
                else:
                    dy1 = 0
                for i in range(0, len(args) - 3, 4):
                    dxa, dxb, dyb, dxc = args[i:i + 4]
                    self.curve(dxa, dy1, dxb, dyb, dxc, 0)
                    dy1 = 0
                self.stack = []
            elif byte == 31:  # hvcurveto : alterne horizontale / verticale
                args = self.stack
                while args:
                    args = self.hcurve(args)
                    if args:
                        args = self.vcurve(args)
                self.stack = []
            elif byte == 30:  # vhcurveto : alterne verticale / horizontale
                args = self.stack
                while args:
                    args = self.vcurve(args)
                    if args:
                        args = self.hcurve(args)
                self.stack = []
            elif byte == 26:  # vvcurveto
                args = self.stack
                if len(args) % 2:
                    dx1 = args[0]
                    args = args[1:]
                else:
                    dx1 = 0
                for i in range(0, len(args) - 3, 4):
                    dya, dxb, dyb, dyc = args[i:i + 4]
                    self.curve(dx1, dya, dxb, dyb, 0, dyc)
                    dx1 = 0
                self.stack = []
            elif byte == 25:  # rlinecurve
                args = self.stack
                for i in range(0, len(args) - 6, 2):
                    self.line(args[i], args[i + 1])
                self.curve(*args[-6:])
                self.stack = []
            elif byte == 24:  # rcurveline
                args = self.stack
                for i in range(0, len(args) - 2, 6):
                    self.curve(*args[i:i + 6])
                self.line(args[-2], args[-1])
                self.stack = []
            elif byte == 14:  # endchar
                args = self.stack
                if len(args) == 4:
                    raise ValueError("charstring seac (composite) non géré")
                self.width(0)
                self.end_path()
                return
            elif byte in (10, 29):  # callsubr / callgsubr
                if self.depth > 8:
                    raise ValueError("récursion de sous-routine trop profonde")
                index = int(self.pop()) + bias(len(self.local if byte == 10 else self.global_))
                subrs = self.local if byte == 10 else self.global_
                if not 0 <= index < len(subrs):
                    raise ValueError("index de sous-routine hors limites")
                # La pile est partagée avec la sous-routine (TYPE2 §4) : les
                # arguments déjà empilés restent disponibles au retour.
                self.depth += 1
                self.run(subrs[index])
                self.depth -= 1
            elif byte == 11:  # return
                return
            else:
                raise ValueError("opérateur TYPE2 inattendu : %d" % byte)
        self.end_path()


def bezier(p0, p1, p2, p3, t):
    u = 1.0 - t
    return (
        u * u * u * p0[0] + 3 * u * u * t * p1[0] + 3 * u * t * t * p2[0] + t * t * t * p3[0],
        u * u * u * p0[1] + 3 * u * u * t * p1[1] + 3 * u * t * t * p2[1] + t * t * t * p3[1],
    )


def quad(p0, p1, p2, t):
    u = 1.0 - t
    return (
        u * u * p0[0] + 2 * u * t * p1[0] + t * t * p2[0],
        u * u * p0[1] + 2 * u * t * p1[1] + t * t * p2[1],
    )


def to_quads(p0, p1, p2, p3, depth=0):
    """Cu2Qu simple : un point de contrôle ajusté, subdivision si besoin."""
    q1 = ((3 * p1[0] + 3 * p2[0] - p0[0] - p3[0]) / 4.0,
          (3 * p1[1] + 3 * p2[1] - p0[1] - p3[1]) / 4.0)
    rounded = (round(q1[0]), round(q1[1]))
    error = 0.0
    for step in range(1, 8):
        t = step / 8.0
        c = bezier(p0, p1, p2, p3, t)
        q = quad(p0, rounded, p3, t)
        error = max(error, abs(c[0] - q[0]), abs(c[1] - q[1]))
    if error <= TOLERANCE or depth >= 12:
        return [("Q", rounded, p3)]
    a = ((p0[0] + p1[0]) / 2, (p0[1] + p1[1]) / 2)
    b = ((p1[0] + p2[0]) / 2, (p1[1] + p2[1]) / 2)
    c = ((p2[0] + p3[0]) / 2, (p2[1] + p3[1]) / 2)
    d = ((a[0] + b[0]) / 2, (a[1] + b[1]) / 2)
    e = ((b[0] + c[0]) / 2, (b[1] + c[1]) / 2)
    mid = ((d[0] + e[0]) / 2, (d[1] + e[1]) / 2)
    return to_quads(p0, a, d, mid, depth + 1) + \
           to_quads(mid, e, c, p3, depth + 1)


def on_segment(p0, point, p1):
    """Vrai si `point` est à moins d'un font unit du segment p0→p1."""
    dx, dy = p1[0] - p0[0], p1[1] - p0[1]
    length = max(1.0, (dx * dx + dy * dy) ** 0.5)
    if abs(dx * (point[1] - p0[1]) - dy * (point[0] - p0[0])) / length > TOLERANCE:
        return False
    projection = (dx * (point[0] - p0[0]) + dy * (point[1] - p0[1])) / (length * length)
    return -0.01 <= projection <= 1.01


def glyph_edges(contours):
    """Aplatit en commandes Move / Line / Quad relatives au point courant."""
    ops = []
    for contour in contours:
        start = contour[0][1:3]
        ops.append(("M", start))
        cx, cy = start
        segments = []
        # Le premier élément d'un contour CFF est déjà un segment (avec son
        # point initial), pas seulement le point de départ : l'omettre
        # remplace le premier arc par une corde droite (le « o » d'Edwin
        # apparaissait barré).
        for item in contour:
            if item[0] == "L":
                p1 = (round(item[1]), round(item[2]))
                if p1 != (cx, cy):
                    segments.append(("L", p1))
                cx, cy = p1
            else:
                _, x0, y0, c1x, c1y, c2x, c2y, x1, y1 = item
                p0 = (round(x0), round(y0))
                c1 = (round(c1x), round(c1y))
                c2 = (round(c2x), round(c2y))
                p1 = (round(x1), round(y1))
                if on_segment(p0, c1, p1) and on_segment(p0, c2, p1):
                    if p1 != (cx, cy):
                        segments.append(("L", p1))
                else:
                    for _, q1, q2 in to_quads(p0, c1, c2, p1):
                        segments.append(("Q", q1, q2))
                cx, cy = p1
        if segments:
            ops.extend(segments)
    return ops


# ---------------------------------------------------------------------------
# Génération du fichier Rust
# ---------------------------------------------------------------------------

def esc(text):
    return text.replace("\\", "\\\\").replace('"', '\\"')


def read_outlines(path: str):
    """Lit les contours CFF, le cmap et les avances d'une police OTF."""
    font = open(path, "rb").read()
    tables = sfnt_tables(font)

    cff_start = tables["CFF "][0]
    names, pos = read_index(font, cff_start + 4)
    names = [name.decode("latin-1") for name in names]
    tops, pos = read_index(font, pos)
    strings, pos = read_index(font, pos)
    strings = [value.decode("latin-1") for value in strings]
    glob_subrs, _ = read_index(font, pos)  # GlobalSubr INDEX
    top = read_dict(tops[0], strings)
    charstrings, _ = read_index(font, cff_start + int(top.get(17, [0])[0]))
    glyph_count = len(charstrings)
    charset_offset = int(top.get(15, [0])[0])
    # CFF Top DICT : l'opérateur Private porte (size, offset) dans cet ordre.
    private_size = int(top.get(18, [0, 0])[0])
    private_offset = int(top.get(18, [0, 0])[1])
    fmt = u8(font, cff_start + charset_offset)
    charset = []
    pos = cff_start + charset_offset + 1
    if fmt == 0:
        for _ in range(glyph_count - 1):
            charset.append(sid_name(u16(font, pos), strings))
            pos += 2
    elif fmt in (1, 2):
        while len(charset) < glyph_count - 1:
            sid = u16(font, pos)
            pos += 2
            n_left = u8(font, pos) if fmt == 1 else u16(font, pos)
            pos += 1 if fmt == 1 else 2
            for offset in range(n_left + 1):
                charset.append(sid_name(sid + offset, strings))
    else:
        raise ValueError("format de charset CFF inconnu : %d" % fmt)
    # Le glyphe 0 (`.notdef`) n'est pas dans le charset CFF.
    glyph_names = [".notdef"] + charset
    assert len(glyph_names) == glyph_count, (len(glyph_names), glyph_count)

    private_start = cff_start + private_offset
    private = read_dict(font[private_start:private_start + private_size], strings)
    local_offset = int(private.get(19, [0])[0])
    local_subrs = []
    if local_offset:
        local_subrs, _ = read_index(font, private_start + local_offset)

    codepoints = read_cmap(font, tables["cmap"][0], glyph_names)
    advances = read_advances(font, tables["hmtx"][0], len(glyph_names))
    return glyph_names, charstrings, local_subrs, glob_subrs, codepoints, advances


def glyph_records(glyph_names, charstrings, local_subrs, glob_subrs, codepoints,
                  advances, selected, bboxes=None, anchors_meta=None, prefix="",
                  alias=None):
    """Un enregistrement par glyphe : nom, métriques, arêtes et ancres.

    `bboxes`/`anchors_meta` viennent de `leland_metadata.json` pour la police
    de notation ; sans métadonnées (Leland Text) la bbox est calculée sur le
    contour et le glyphe n'a pas d'ancre. `prefix` distingue les variantes
    texte dans la table `GLYPHS` unique (triée par nom). `alias` renomme un
    glyphe CFF (`uniE0A4`) vers son nom SMuFL dans les métadonnées et la sortie
    (police Bravura).
    """
    records = []
    for index in selected:
        name = glyph_names[index]
        out_name = alias.get(name, name) if alias is not None else name
        outline = Outline(local_subrs, glob_subrs)
        if index >= len(charstrings):
            raise ValueError("charstring absente pour %s" % name)
        outline.run(charstrings[index])
        ops = glyph_edges(outline.contours)
        edges: list[str] = []
        points: list[tuple[int, int]] = []
        for op in ops:
            if op[0] == "M":
                CURRENT[0], CURRENT[1] = round(op[1][0]), round(op[1][1])
                points.append((CURRENT[0], CURRENT[1]))
                edges.append("    Edge::Move(%d, %d)," % (CURRENT[0], CURRENT[1]))
            elif op[0] == "L":
                x, y = round(op[1][0]), round(op[1][1])
                edges.append("    Edge::Line(%d, %d)," % (
                    x - CURRENT[0], y - CURRENT[1]))
                CURRENT[0], CURRENT[1] = x, y
                points.append((x, y))
            else:
                q1, q2 = op[1], op[2]
                x, y = round(q2[0]), round(q2[1])
                edges.append("    Edge::Quad(%d, %d, %d, %d)," % (
                    round(q1[0]) - CURRENT[0], round(q1[1]) - CURRENT[1],
                    x - CURRENT[0], y - CURRENT[1]))
                CURRENT[0], CURRENT[1] = x, y
                points.append((round(q1[0]), round(q1[1])))
                points.append((x, y))
        # remise à zéro du point courant à chaque glyphe
        CURRENT[0] = CURRENT[1] = 0
        anchors = []
        for anchor_name, value in sorted(
                ({} if anchors_meta is None else anchors_meta.get(out_name, {})).items()):
            anchors.append((anchor_name, round(value[0] * SPATIUM_UNITS),
                            round(value[1] * SPATIUM_UNITS)))
        if bboxes is not None:
            box = bboxes.get(out_name, {"bBoxSW": [0, 0], "bBoxNE": [0, 0]})
            bbox = (
                round(box["bBoxSW"][0] * SPATIUM_UNITS),
                round(box["bBoxSW"][1] * SPATIUM_UNITS),
                round(box["bBoxNE"][0] * SPATIUM_UNITS),
                round(box["bBoxNE"][1] * SPATIUM_UNITS),
            )
        else:
            xs = [point[0] for point in points] or [0]
            ys = [point[1] for point in points] or [0]
            bbox = (min(xs), min(ys), max(xs), max(ys))
        records.append({
            "name": prefix + out_name,
            "codepoint": codepoints.get(name, 0),
            "advance": advances[index],
            "bbox": bbox,
            "edges": edges,
            "anchors": anchors,
        })
    return records


def format_records(records, initial_anchor_names=()):
    """Lignes Rust de GLYPHS/EDGES/ANCHORS pour des enregistrements triés."""
    glyph_lines: list[str] = []
    edge_lines: list[str] = []
    anchor_lines: list[str] = []
    # Les noms d'ancres déjà présents (Leland, texte, MScoreBC) gardent leur
    # index : les nouvelles ancres de Bravura sont ajoutées à la fin.
    anchor_names: list[str] = list(initial_anchor_names)
    edge_start = 0
    anchor_start = 0
    for record in records:
        for anchor_name, x, y in record["anchors"]:
            if anchor_name not in anchor_names:
                anchor_names.append(anchor_name)
            anchor_lines.append("    Anchor { name: %d, x: %d, y: %d }," % (
                anchor_names.index(anchor_name), x, y))
        glyph_lines.append(
            '    Glyph { name: "%s", codepoint: 0x%04X, advance: %d, bbox: [%d, %d, %d, %d], '
            'edges: (%d, %d), anchors: (%d, %d) },' % (
                esc(record["name"]), record["codepoint"], record["advance"],
                *record["bbox"], edge_start, len(record["edges"]), anchor_start,
                len(record["anchors"])))
        edge_lines.extend(record["edges"])
        edge_start += len(record["edges"])
        anchor_start += len(record["anchors"])
    return {
        "glyph_lines": glyph_lines,
        "edge_lines": edge_lines,
        "anchor_lines": anchor_lines,
        "anchor_names": anchor_names,
    }


def main():
    if len(sys.argv) != 3:
        sys.exit("usage : gen-smufl-subset.py <dossier-fonts> <dst.rs>")
    font_dir, destination = sys.argv[1], sys.argv[2]
    metadata = json.load(open(os.path.join(font_dir, "leland_metadata.json"), encoding="utf-8"))
    bboxes = metadata["glyphBBoxes"]
    anchors_meta = metadata["glyphsWithAnchors"]

    (glyph_names, charstrings, local_subrs, glob_subrs, codepoints,
     advances) = read_outlines(os.path.join(font_dir, "Leland.otf"))
    selected = [i for i, name in enumerate(glyph_names) if keep(name)]
    selected.sort(key=lambda i: glyph_names[i])
    records = glyph_records(glyph_names, charstrings, local_subrs, glob_subrs,
                            codepoints, advances, selected,
                            bboxes=bboxes, anchors_meta=anchors_meta)
    notation_count = len(records)

    # `musicalTextFont` (« Leland Text », styledef.cpp:591) : les <sym> d'un
    # texte sont dessinés avec les glyphes de la variante texte de Leland, plus
    # petits que ceux de la notation à même taille de police. Le préfixe
    # `text.` les range dans la même table triée sans collision de nom.
    text_count = 0
    text_path = os.path.join(font_dir, "LelandText.otf")
    if os.path.exists(text_path):
        (t_names, t_chars, t_local, t_glob, t_cp,
         t_adv) = read_outlines(text_path)
        # `dynamic*` : les nuances d'un texte de soufflet, dessinées avec
        # `musicalTextFont` (`TextFragment::font`, textbase.cpp:899-904).
        t_selected = [i for i, name in enumerate(t_names)
                      if name.startswith(("met", "dynamic"))]
        t_selected.sort(key=lambda i: t_names[i])
        text_records = glyph_records(t_names, t_chars, t_local, t_glob, t_cp,
                                     t_adv, t_selected, prefix="text.")
        text_count = len(text_records)
        records.extend(text_records)
    # Police MScoreBC (figured bass), TrueType glyf, em 1024 -> 1000.
    fb_count = 0
    mscorebc_dir = os.path.join(os.path.dirname(font_dir), "mscorebc")
    ttf_path = os.path.join(mscorebc_dir, "mscore-BC.ttf")
    xml_path = os.path.join(mscorebc_dir, "fonts_figuredbass.xml")
    if os.path.exists(ttf_path) and os.path.exists(xml_path):
        import importlib.util
        import xml.etree.ElementTree as ET
        spec = importlib.util.spec_from_file_location(
            "read_ttf", os.path.join(os.path.dirname(os.path.abspath(__file__)), "read-ttf.py")
        )
        RT = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(RT)

        buf = open(ttf_path, "rb").read()
        scale = 1000.0 / RT.upem(buf)
        cmap = RT.cmap(buf)

        tree = ET.parse(xml_path)
        root = tree.getroot()
        font = root.find(".//font")

        def char_cp(elem):
            return ord(elem.text.strip()) if elem.text and elem.text.strip() else None

        # mapping from xml tag to fb glyph name
        mapping = []
        # accidentals
        for tag, name in [
            ("doubleflat", "fb.doubleflat"),
            ("flat", "fb.flat"),
            ("natural", "fb.natural"),
            ("sharp", "fb.sharp"),
            ("doublesharp", "fb.doublesharp"),
            ("cross", "fb.cross"),
            ("backslash", "fb.backslash"),
            ("slash", "fb.slash"),
        ]:
            el = font.find(tag)
            if el is not None:
                cp = char_cp(el)
                if cp is not None:
                    mapping.append((name, cp))
        # parentheses
        po = font.find("parenthesisRoundOpen")
        pc = font.find("parenthesisRoundClosed")
        bo = font.find("parenthesisSquareOpen")
        bc = font.find("parenthesisSquareClosed")
        if po is not None and char_cp(po) is not None:
            mapping.append(("fb.paren.left", char_cp(po)))
        if pc is not None and char_cp(pc) is not None:
            mapping.append(("fb.paren.right", char_cp(pc)))
        if bo is not None and char_cp(bo) is not None:
            mapping.append(("fb.bracket.left", char_cp(bo)))
        if bc is not None and char_cp(bc) is not None:
            mapping.append(("fb.bracket.right", char_cp(bc)))

        # digits modern style: simple, crossed, backslashed, slashed
        for digit in font.findall("digit"):
            v = digit.get("value")
            for kind, suffix in [("simple", ""), ("crossed", ".crossed"),
                                 ("backslashed", ".backslashed"), ("slashed", ".slashed")]:
                el = digit.find(kind)
                if el is not None:
                    cp = char_cp(el)
                    if cp is not None:
                        name = "fb.digit.%s%s" % (v, suffix)
                        mapping.append((name, cp))

        for name, cp in mapping:
            gid = cmap.get(cp)
            if gid is None:
                continue
            parsed = RT.parse_glyph(buf, gid)
            if not isinstance(parsed, tuple) or len(parsed) != 4:
                continue
            kind, contours, advance, bbox = parsed
            if kind != "simple":
                continue
            edges = RT.contours_to_edges(contours, scale)
            adv = int(round(advance * scale))
            bx0, by0, bx1, by1 = bbox
            bbox_scaled = (
                int(round(bx0 * scale)),
                int(round(by0 * scale)),
                int(round(bx1 * scale)),
                int(round(by1 * scale)),
            )
            records.append({
                "name": name,
                "codepoint": cp,
                "advance": adv,
                "bbox": bbox_scaled,
                "edges": edges,
                "anchors": [],
            })
            fb_count += 1

    # Les ancres des glyphes déjà embarqués gardent leurs index globaux ;
    # celles de Bravura, nouvelles (`noteheadOrigin`), s'ajoutent après.
    records.sort(key=lambda record: record["name"])
    initial_anchor_names = []
    for record in records:
        for anchor_name, _, _ in record["anchors"]:
            if anchor_name not in initial_anchor_names:
                initial_anchor_names.append(anchor_name)

    # Glyphes de tête de note et de respiration absents de Leland : liste
    # explicite uniquement, lus dans la police de repli Bravura (`fonts/bravura/`).
    bravura_count = 0
    bravura_dir = os.path.join(os.path.dirname(font_dir), "bravura")
    bravura_font = os.path.join(bravura_dir, "Bravura.otf")
    bravura_meta_path = os.path.join(bravura_dir, "bravura_metadata.json")
    if not os.path.exists(bravura_font) or not os.path.exists(bravura_meta_path):
        sys.exit("gen-smufl-subset.py : %s ou %s absent" % (
            bravura_font, bravura_meta_path))
    bravura_metadata = json.load(open(bravura_meta_path, encoding="utf-8"))
    (b_names, b_chars, b_local, b_glob, b_cp,
     b_advances) = read_outlines(bravura_font)
    b_cp_to_name = {code: name for name, code in b_cp.items()}
    b_name_to_index = {name: index for index, name in enumerate(b_names)}
    b_alias = {}
    b_selected = []
    for sm_name, code in sorted(BRAVURA_GLYPHS.items()):
        cff_name = b_cp_to_name.get(code)
        if cff_name is None or cff_name not in b_name_to_index:
            raise ValueError("Bravura sans glyphe U+%04X (%s)" % (code, sm_name))
        b_selected.append(b_name_to_index[cff_name])
        b_alias[cff_name] = sm_name
    b_records = glyph_records(
        b_names, b_chars, b_local, b_glob, b_cp, b_advances, b_selected,
        bboxes=bravura_metadata["glyphBBoxes"],
        anchors_meta=bravura_metadata["glyphsWithAnchors"], alias=b_alias)
    bravura_count = len(b_records)
    records.extend(b_records)

    records.sort(key=lambda record: record["name"])
    subset = format_records(records, initial_anchor_names)

    defaults = []
    for key, value in sorted(metadata["engravingDefaults"].items()):
        if isinstance(value, (int, float)):
            defaults.append('    Default { name: "%s", value: %d },' % (
                esc(key), round(value * 1024)))

    header = '''// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Données de `fonts/leland/` de MuseScore Studio 4.7.4, Copyright (C)
// MuseScore BVBA and Klaus Rettinghaus, sous SIL Open Font License 1.1, et
// des glyphes de tête de note et de respiration de `fonts/bravura/` (même
// étiquette), Copyright © 2015 Steinberg Media Technologies GmbH, sous SIL
// Open Font License 1.1, converties en Rust (fichier généré) en 2026.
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

//! Sous-ensembles SMuFL Leland, Leland Text et têtes de note Bravura —
//! **fichier généré, ne pas éditer à la main**.
//!
//! Régénéré par `python3 -I scripts/gen-smufl-subset.py
//! crates/scoretk-smufl/fonts/leland crates/scoretk-smufl/src/glyphs.rs`.
//! `GLYPHS`/`EDGES` viennent de `Leland.otf` (notation), complété par les
//! seuls glyphes de la table `noteHeads` et de `Breath::BREATH_LIST` absents
//! de Leland, lus dans `fonts/bravura/Bravura.otf` (liste explicite
//! `BRAVURA_GLYPHS`) ;
//! `TEXT_GLYPHS`/`TEXT_EDGES` de `LelandText.otf` (`musicalTextFont`, les
//! `<sym>` d'un texte), qui dessine les mêmes symboles plus petits.
//! Coordonnées en font units (em = 1000, une portée = 250 unités) ; les
//! `Default` sont en fixed point 1/1024 de portée.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Glyph {
    pub name: &'static str,
    pub codepoint: u16,
    pub advance: i16,
    pub bbox: [i16; 4],
    /// (première arête, nombre d'arêtes) dans `EDGES`.
    pub edges: (u16, u16),
    /// (première ancre, nombre d'ancres) dans `ANCHORS`.
    pub anchors: (u16, u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    /// Déplacement absolu (début d'un contour).
    Move(i16, i16),
    /// Droite relative au point courant.
    Line(i16, i16),
    /// Quadratique : contrôle et extrémité relatifs au point courant.
    Quad(i16, i16, i16, i16),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Anchor {
    pub name: u8,
    pub x: i16,
    pub y: i16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Default {
    pub name: &'static str,
    /// Valeur en fixed point 1/1024 de portée.
    pub value: i16,
}

'''
    with open(destination, "w", encoding="utf-8") as out:
        out.write(header)
        out.write("pub const UPEM: i16 = %d;\n" % UPEM)
        out.write("pub const SPATIUM_UNITS: i16 = %d;\n" % SPATIUM_UNITS)
        out.write("#[rustfmt::skip]\n")
        out.write("#[allow(clippy::large_const_arrays)]\n")
        out.write("pub const GLYPHS: [Glyph; %d] = [\n" % len(subset["glyph_lines"]))
        out.write("\n".join(subset["glyph_lines"]) + "\n];\n\n")
        out.write("#[allow(clippy::large_const_arrays)]\n")
        out.write("#[rustfmt::skip]\n")
        out.write("pub const EDGES: [Edge; %d] = [\n" % len(subset["edge_lines"]))
        out.write("\n".join(subset["edge_lines"]) + "\n];\n\n")
        out.write("#[rustfmt::skip]\n")
        out.write("pub const ANCHORS: [Anchor; %d] = [\n" % len(subset["anchor_lines"]))
        out.write("\n".join(subset["anchor_lines"]) + "\n];\n\n")
        out.write("#[rustfmt::skip]\n")
        out.write("pub const ANCHOR_NAMES: [&str; %d] = [\n" % len(subset["anchor_names"]))
        out.write("\n".join('    "%s",' % esc(n) for n in subset["anchor_names"]) + "\n];\n\n")
        out.write("#[rustfmt::skip]\n")
        out.write("pub const DEFAULTS: [Default; %d] = [\n" % len(defaults))
        out.write("\n".join(defaults) + "\n];\n")
    print("glyphes : %d (notation %d, texte %d, bravura %d), arêtes : %d, "
          "ancres : %d (%d noms), defaults : %d" % (
              len(subset["glyph_lines"]), notation_count, text_count,
              bravura_count, len(subset["edge_lines"]),
              len(subset["anchor_lines"]), len(subset["anchor_names"]),
              len(defaults)))


CURRENT = [0, 0]

if __name__ == "__main__":
    main()
