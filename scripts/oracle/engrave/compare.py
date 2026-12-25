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

"""Compare engraving SVGs from MuseScore 4.7.4 and scoretk, in staff spaces.

Only the Python standard library is used. Both SVGs are read as untrusted
data: no script or external entity from them is executed (ElementTree does not
resolve external entities). Each document's own staff lines define its scale,
so the comparison is independent of page size and coordinate convention.

Usage: python3 -I scripts/oracle/engrave/compare.py <out>
"""

from __future__ import annotations

import json
import math
import re
import statistics
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

SVG = "{http://www.w3.org/2000/svg}"
NUMBERS = re.compile(r"-?\d+(?:\.\d+)?")
PATH_TOKEN = re.compile(r"[A-Za-z]|[-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?")
TOL = 0.1
# Two rest glyphs are the same kind of rest when their bounding boxes agree
# this closely in width and height: the two engines use different fonts, so
# the same rest is never identical to the last decimal.
REST_SHAPE_TOL = 0.25
# A bar line this close to the staff lines' left edge is the start bar line
# MuseScore draws at the beginning of every staff of a multi-staff system
# (local x about 0.08 sp), not a measure boundary.
START_BARLINE_TOL = 0.7
# SVG affine transform (a, b, c, d, e, f): x' = a x + c y + e, y' = b x + d y + f.
Matrix = tuple[float, float, float, float, float, float]
IDENTITY: Matrix = (1.0, 0.0, 0.0, 1.0, 0.0, 0.0)
TRANSFORM = re.compile(r"(matrix|translate|scale)\s*\(([^)]*)\)")
FLOAT = re.compile(r"[-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?")
# Signs measured by class (MuseScore's class names, which scoretk must use
# too) with the gap, in staff spaces, under which two graphic elements of the
# class belong to one sign; `None`: every element is a sign of its own.
# MuseScore writes an arpeggio as one glyph per wiggle plus its arrow, a
# two-chord tremolo as one path per stroke, a trill as one glyph per wiggle,
# an ottava or pedal segment as glyph, line and hook, a glissando as line and
# text. A hairpin is handled apart (see `same_sign`).
SIGN_CLASSES: dict[str, float | None] = {
    "Articulation": None,
    "Ornament": None,
    "Fingering": None,
    "Fermata": None,
    "Arpeggio": 0.5,
    "TremoloSingleChord": 0.5,
    "TremoloTwoChord": 0.5,
    "GlissandoSegment": 0.5,
    "HairpinSegment": None,
    "OttavaSegment": 1.0,
    "PedalSegment": 1.0,
    "TrillSegment": 0.5,
    "Dynamic": 0.25,
}
# Signs whose width follows the horizontal spacing: pairing them by shape would
# leave a drawn line unmatched only because the measure has another width.
STRETCHED_SIGNS = frozenset({
    "TremoloTwoChord", "GlissandoSegment", "HairpinSegment", "OttavaSegment",
    "PedalSegment", "TrillSegment",
})
# Generated Edwin metrics of the scoretk text renderer, read from the
# repository root (`crates/scoretk-smufl/src/text.rs`, never edited here).
EDWIN_METRICS = (
    Path(__file__).resolve().parents[3] / "crates" / "scoretk-smufl" / "src" / "text.rs"
)
TEXT_GLYPH = re.compile(
    r"TextGlyph \{ codepoint: 0x([0-9A-Fa-f]+), advance: (-?\d+), "
    r"bbox: \[(-?\d+), (-?\d+), (-?\d+), (-?\d+)\]"
)

# codepoint -> (advance, bbox) in font units, for one Edwin style.
GlyphMetrics = dict[int, tuple[int, tuple[int, int, int, int]]]
_EDWIN: tuple[GlyphMetrics, GlyphMetrics] | None = None


def edwin_metrics() -> tuple[GlyphMetrics, GlyphMetrics]:
    """(Roman, Bold) Edwin metrics: codepoint -> (advance, bbox in font units).

    Read once, lazily, from the generated `crates/scoretk-smufl/src/text.rs`
    (em = 1000 font units, y up, bbox = x_min, y_min, x_max, y_max). A missing
    file or table raises instead of returning an empty result: silently
    skipping every character would report no lyric ink and hide every
    collision.
    """
    global _EDWIN
    if _EDWIN is not None:
        return _EDWIN
    try:
        source = EDWIN_METRICS.read_text(encoding="utf-8")
    except OSError as error:
        raise ValueError(f"Edwin metrics unreadable: {EDWIN_METRICS}: {error}") from error
    tables = []
    for name in ("EDWIN_ROMAN", "EDWIN_BOLD"):
        match = re.search(
            rf"pub const {name}: \[TextGlyph; \d+\] = \[(.*?)\n\];", source, re.S
        )
        if match is None:
            raise ValueError(f"Edwin table {name} not found in {EDWIN_METRICS}")
        table = {
            int(codepoint, 16): (int(advance), (int(x0), int(y0), int(x1), int(y1)))
            for codepoint, advance, x0, y0, x1, y1 in TEXT_GLYPH.findall(match.group(1))
        }
        if not table:
            raise ValueError(f"Edwin table {name} is empty in {EDWIN_METRICS}")
        tables.append(table)
    _EDWIN = (tables[0], tables[1])
    return _EDWIN


def text_box(
    element: ET.Element, metrics: tuple[GlyphMetrics, GlyphMetrics]
) -> tuple[tuple[float, float, float, float] | None, float, list[str]]:
    """(ink box, baseline, characters missing from the metrics) of a `<text>`.

    `x`/`y` are the pen origin and the baseline, `font-size` the em in SVG
    units; the metrics are font units of a 1000-unit em with y up, so the
    bbox y values are subtracted from the baseline. Characters of one run
    are placed at cumulative advances, spaces included. A codepoint absent
    from the table is returned (never dropped silently) and advances the pen
    by half an em, like `text_advance` (`crates/scoretk-smufl/src/lib.rs`).
    """
    try:
        x = float(element.get("x", 0))
        y = float(element.get("y", 0))
        size = float(element.get("font-size", 0))
        weight = float(element.get("font-weight", 400))
    except ValueError:
        return None, 0.0, []
    table = metrics[1] if weight >= 600 else metrics[0]
    pen = x
    box = None
    missing: list[str] = []
    for character in "".join(element.itertext()):
        glyph = table.get(ord(character))
        if glyph is None:
            missing.append(character)
            pen += size / 2
            continue
        advance, (x0, y0, x1, y1) = glyph
        left = pen + x0 * size / 1000
        right = pen + x1 * size / 1000
        top = y - y1 * size / 1000
        bottom = y - y0 * size / 1000
        if box is None:
            box = (left, top, right, bottom)
        else:
            box = (
                min(box[0], left), min(box[1], top),
                max(box[2], right), max(box[3], bottom),
            )
        pen += advance * size / 1000
    return box, y, missing


def pairs(text: str) -> list[tuple[float, float]]:
    values = [float(value) for value in NUMBERS.findall(text)]
    return [(values[i], values[i + 1]) for i in range(0, len(values) - 1, 2)]


def bbox_of_path(data: str) -> tuple[float, float, float, float] | None:
    """Bounding box from all coordinate pairs of an SVG path."""
    points = pairs(data)
    if not points:
        return None
    xs = [point[0] for point in points]
    ys = [point[1] for point in points]
    return min(xs), min(ys), max(xs), max(ys)


def quadratic(value0: float, value1: float, value2: float, t: float) -> float:
    return (1 - t) ** 2 * value0 + 2 * (1 - t) * t * value1 + t**2 * value2


def cubic(value0: float, value1: float, value2: float, value3: float, t: float) -> float:
    return (
        (1 - t) ** 3 * value0
        + 3 * (1 - t) ** 2 * t * value1
        + 3 * (1 - t) * t**2 * value2
        + t**3 * value3
    )


def quadratic_extrema(value0: float, value1: float, value2: float) -> list[float]:
    """Parameters in ]0, 1[ where a quadratic coordinate is extremal."""
    denominator = value0 - 2 * value1 + value2
    if denominator == 0:
        return []
    t = (value0 - value1) / denominator
    return [t] if 0 < t < 1 else []


def cubic_extrema(
    value0: float, value1: float, value2: float, value3: float
) -> list[float]:
    """Parameters in ]0, 1[ where a cubic coordinate is extremal."""
    a = -value0 + 3 * value1 - 3 * value2 + value3
    b = 3 * value0 - 6 * value1 + 3 * value2
    c = -3 * value0 + 3 * value1
    if a == 0:
        if b == 0:
            return []
        t = -c / (2 * b)
        return [t] if 0 < t < 1 else []
    discriminant = (2 * b) ** 2 - 4 * (3 * a) * c
    if discriminant < 0:
        return []
    root = math.sqrt(discriminant)
    return [
        t
        for t in ((-2 * b - root) / (6 * a), (-2 * b + root) / (6 * a))
        if 0 < t < 1
    ]


def apply(matrix: Matrix, x: float, y: float) -> tuple[float, float]:
    a, b, c, d, e, f = matrix
    return a * x + c * y + e, b * x + d * y + f


def exact_bbox_of_path(
    data: str, matrix: Matrix = IDENTITY
) -> tuple[float, float, float, float] | None:
    """Exact bounding box of an SVG path, from curve extrema.

    `matrix` is applied to the control points before the extrema are solved
    for (a Bézier curve is affine invariant), so rotations stay exact.

    Only the absolute commands M, L, Q, C and Z are supported: any other
    command raises ValueError instead of being silently ignored, since
    ignoring it would shrink the box. MuseScore writes cubic curves and
    scoretk quadratic ones, so the extrema of both are solved for instead of
    taking their control points, which always lie outside the drawn curve.
    """
    tokens = PATH_TOKEN.findall(data)
    if not tokens:
        return None
    index = 0
    command = None
    x = y = 0.0
    start_x = start_y = 0.0
    xs: list[float] = []
    ys: list[float] = []

    def number() -> float:
        nonlocal index
        if index >= len(tokens) or tokens[index].isalpha():
            raise ValueError(f"missing coordinate in path data {data!r}")
        value = float(tokens[index])
        index += 1
        return value

    def point() -> tuple[float, float]:
        px = number()
        return apply(matrix, px, number())

    def include(px: float, py: float) -> None:
        xs.append(px)
        ys.append(py)

    while index < len(tokens):
        token = tokens[index]
        if token.isalpha():
            command = token
            index += 1
            if command not in "MLQCZ":
                raise ValueError(f"unsupported SVG path command {command!r}")
            if command == "Z":
                x, y = start_x, start_y
            continue
        if command is None or command == "Z":
            raise ValueError(f"coordinate without a drawing command in {data!r}")
        if command == "M":
            x, y = point()
            start_x, start_y = x, y
            include(x, y)
            # Further coordinate pairs after M are implicit L commands.
            command = "L"
        elif command == "L":
            x, y = point()
            include(x, y)
        elif command == "Q":
            (control_x, control_y), (end_x, end_y) = point(), point()
            include(end_x, end_y)
            parameters = set(quadratic_extrema(x, control_x, end_x))
            parameters |= set(quadratic_extrema(y, control_y, end_y))
            for t in parameters:
                include(
                    quadratic(x, control_x, end_x, t),
                    quadratic(y, control_y, end_y, t),
                )
            x, y = end_x, end_y
        else:  # C
            (control1_x, control1_y) = point()
            (control2_x, control2_y) = point()
            (end_x, end_y) = point()
            include(end_x, end_y)
            parameters = set(cubic_extrema(x, control1_x, control2_x, end_x))
            parameters |= set(cubic_extrema(y, control1_y, control2_y, end_y))
            for t in parameters:
                include(
                    cubic(x, control1_x, control2_x, end_x, t),
                    cubic(y, control1_y, control2_y, end_y, t),
                )
            x, y = end_x, end_y
    if not xs:
        return None
    return min(xs), min(ys), max(xs), max(ys)


def transform_of(element: ET.Element) -> tuple[float, float, float, float]:
    """(scale_x, scale_y, translate_x, translate_y) of a path transform."""
    transform = element.get("transform", "")
    values = [float(value) for value in NUMBERS.findall(transform)]
    if transform.startswith("matrix") and len(values) >= 6:
        return values[0], values[3], values[4], values[5]
    if transform.startswith("translate") and len(values) >= 2:
        return 1.0, 1.0, values[0], values[1]
    return 1.0, 1.0, 0.0, 0.0


def staff_lines(elements: list[ET.Element]) -> list[tuple[float, float, float, float]]:
    """Staff-line segments: (x_left, x_right, y, line_width)."""
    lines: list[tuple[float, float, float, float]] = []
    for element in elements:
        if "StaffLines" not in element.get("class", ""):
            continue
        width = float(element.get("stroke-width", 0))
        if element.tag == SVG + "polyline":
            for x, y in pairs(element.get("points", "")):
                lines.append((x, x, y, width))
        elif element.tag == SVG + "rect":
            value = element.get("y")
            if value is not None:
                # scoretk draws staff lines as rectangles centred on the
                # staff line; use the centre, not the top edge.
                centre = float(value) + float(element.get("height", 0)) / 2
                x = float(element.get("x", 0))
                lines.append((x, x + float(element.get("width", 0)), centre, width))
    return lines


def staff_geometry(elements: list[ET.Element]) -> tuple[float, float, float]:
    """(origin_x, origin_y, spatium) from the staff-line elements.

    With several systems on a page the median of all consecutive y gaps is
    still the spatium: intra-staff gaps (one sp) outnumber inter-system ones.
    """
    lines = staff_lines(elements)
    ys = sorted({round(line[2], 3) for line in lines})
    spatium = statistics.median(b - a for a, b in zip(ys, ys[1:])) if len(ys) > 1 else 1.0
    if spatium <= 0:
        spatium = 1.0
    origin_x = min((line[0] for line in lines), default=0.0)
    origin_y = min(ys, default=0.0)
    return origin_x, origin_y, spatium


def staff_systems(elements: list[ET.Element], spatium: float) -> list[tuple[float, float, float]]:
    """(x_left, x_right, top_line_y) for each five-line staff system.

    // Port of MuseScore's `System` staff geometry: one system holds five
    lines one spatium apart. Grouping consecutive staff lines by a gap
    smaller than two spatia recovers the systems without reading any layout
    metadata from either SVG.
    """
    groups: list[list[float]] = []
    for y in sorted({round(line[2], 3) for line in staff_lines(elements)}):
        if groups and y - groups[-1][-1] < spatium * 1.6:
            groups[-1].append(y)
        else:
            groups.append([y])
    systems = []
    for group in groups:
        if len(group) < 4:
            continue
        in_group = [line for line in staff_lines(elements)
                    if min(group) - 0.01 <= line[2] <= max(group) + 0.01]
        if in_group:
            systems.append((min(line[0] for line in in_group),
                            max(line[1] for line in in_group), min(group)))
    return systems


def local_position(x: float, y: float, systems: list[tuple[float, float, float]],
                   spatium: float) -> tuple[float, float] | None:
    """Position relative to the staff system that contains an element.

    Vertical comparisons must be local to a system: comparing a note on
    system 3 with one on system 1 measures the system distance, not pitch.
    """
    best = None
    for x0, x1, top in systems:
        if not x0 - 3 * spatium <= x <= x1 + 3 * spatium:
            continue
        distance = abs(y - (top + 2 * spatium))
        if best is None or distance < best[0]:
            best = (distance, x0, top)
    if best is None:
        return None
    return (x - best[1]) / spatium, (y - best[2]) / spatium


def barline_system_keys(
    segments: list[tuple[float, float, float]],
    systems: list[tuple[float, float, float]],
    spatium: float,
) -> list[int]:
    """For each bar line stroke, the staff that stands for its system.

    A bar line of a grand staff is one stroke (scoretk) or one stroke a staff,
    each reaching the next staff (MuseScore): strokes that touch vertically
    belong together, and the key is the topmost staff they reach. Unjoined
    staves keep one key each.
    """
    runs: list[list[float]] = []
    for _, y0, y1 in sorted(segments, key=lambda segment: segment[1]):
        if runs and y0 <= runs[-1][1] + spatium / 2:
            runs[-1][1] = max(runs[-1][1], y1)
        else:
            runs.append([y0, y1])

    def key_of(y: float) -> int:
        low, high = next(run for run in runs if run[0] <= y <= run[1])
        reached = [
            index
            for index, (_, _, top) in enumerate(systems)
            if top + 4 * spatium > low and top < high
        ]
        if reached:
            return reached[0]
        return min(
            range(len(systems)),
            key=lambda index: abs(y - (systems[index][2] + 2 * spatium)),
            default=0,
        )

    return [key_of(y0) for _, y0, _ in segments]


def parse_svg(path: Path) -> dict:
    root = ET.parse(path).getroot()
    elements = list(root.iter())
    _, _, spatium = staff_geometry(elements)
    scale = 1.0 / spatium
    systems = staff_systems(elements, spatium)

    result: dict[str, list[tuple[float, float]]] = {"Note": [], "Stem": [], "BarLine": []}
    viewbox = root.get("viewBox", "0 0 0 0").replace(",", " ").split()
    result["page_width"] = float(viewbox[2]) if len(viewbox) > 2 else 0.0
    # Bar lines keep their absolute y here: local y repeats on every system,
    # so grouping bar lines by local y would merge all systems into one.
    raw_barlines: list[tuple[float, float, float]] = []
    barline_segments_abs: list[tuple[float, float, float]] = []
    lengths: list[float] = []
    for element in elements:
        class_name = element.get("class", "")
        tag = element.tag
        position = None
        if class_name == "Note" and tag == SVG + "path":
            box = bbox_of_path(element.get("d", ""))
            if box is None:
                continue
            sx, sy, tx, ty = transform_of(element)
            # Both engines' noteheads are compared at their bounding-box
            # centre: MuseScore emits an centred outline, scoretk translates
            # the SMuFL outline, whose origin is the head's left edge.
            center = ((box[0] + box[2]) / 2, (box[1] + box[3]) / 2)
            position = (sx * center[0] + tx, sy * center[1] + ty)
        elif class_name in ("Stem", "BarLine"):
            if tag == SVG + "rect":
                x = float(element.get("x", 0)) + float(element.get("width", 0)) / 2
                y0 = float(element.get("y", 0))
                y1 = y0 + float(element.get("height", 0))
            elif tag == SVG + "polyline":
                pts = pairs(element.get("points", ""))
                if not pts:
                    continue
                x = sum(point[0] for point in pts) / len(pts)
                y0 = min(point[1] for point in pts)
                y1 = max(point[1] for point in pts)
            else:
                continue
            position = (x, (y0 + y1) / 2)
        if position is not None:
            local = local_position(*position, systems, spatium)
            if local is not None:
                result[class_name].append(local)
                if class_name == "Stem":
                    lengths.append(abs(y1 - y0) * scale)
                if class_name == "BarLine":
                    raw_barlines.append((position[1], local[0], local[1]))
                    barline_segments_abs.append((position[0], y0, y1))
    result["stem_lengths"] = lengths
    result["spatium"] = spatium
    # Rest glyphs: both engines write them as `<path class="Rest">`, with a
    # `matrix(...)` transform or page coordinates on MuseScore's side and a
    # `translate(x,y)` on ours. Multi-measure rests are out of scope:
    # MuseScore labels them `MMRest` and scoretk draws them as
    # `<rect class="Rest">`, so only Rest paths are collected. The exact box
    # is needed because MuseScore draws cubics and scoretk quadratics.
    result["rests"] = []
    for element in elements:
        if element.get("class", "") != "Rest" or element.tag != SVG + "path":
            continue
        box = exact_bbox_of_path(element.get("d", ""))
        if box is None:
            continue
        sx, sy, tx, ty = transform_of(element)
        box = (sx * box[0] + tx, sy * box[1] + ty, sx * box[2] + tx, sy * box[3] + ty)
        local = local_position(
            (box[0] + box[2]) / 2, (box[1] + box[3]) / 2, systems, spatium
        )
        if local is None:
            continue
        result["rests"].append(
            (local[0], local[1], (box[2] - box[0]) * scale, (box[3] - box[1]) * scale)
        )
    # Absolute notehead boxes and bar-line positions, used by the horizontal
    # collision check: a head (or an accidental/dot attached to it) that
    # crosses the next bar line is counted on both sides of the comparison.
    result["note_boxes_abs"] = []
    for element in elements:
        if element.get("class", "") != "Note" or element.tag != SVG + "path":
            continue
        box = bbox_of_path(element.get("d", ""))
        if box is None:
            continue
        sx, sy, tx, ty = transform_of(element)
        result["note_boxes_abs"].append(
            (sx * box[0] + tx, sy * box[1] + ty, sx * box[2] + tx, sy * box[3] + ty)
        )
    result["barlines_abs"] = [(x, y) for y, x, _ in raw_barlines]
    result["barline_segments_abs"] = barline_segments_abs
    # Notehead/notehead bbox collisions. Unisons deliberately share one head
    # centre in MuseScore, so coincident centres are not counted. Heads on
    # adjacent staff lines touch by about 0.06 sp in both engines; only an
    # overlap beyond 0.2 sp in both axes is counted as a defect.
    boxes = result["note_boxes_abs"]
    result["note_overlaps"] = sum(
        1
        for i, (ax0, ay0, ax1, ay1) in enumerate(boxes)
        for bx0, by0, bx1, by1 in boxes[i + 1:]
        if min(ax1, bx1) - max(ax0, bx0) > 0.2 * spatium
        and min(ay1, by1) - max(ay0, by0) > 0.2 * spatium
        and abs((ax0 + ax1) - (bx0 + bx1)) > 0.05 * spatium
    )
    # Lyrics and instrument names: MuseScore writes paths (one per syllable
    # or name), scoretk one `<text>` per character. Their bounding box is
    # used to detect collisions with a staff's five-line band (the
    # user-visible defect of step 2); a `<text>` carries no outline, so its
    # box comes from the Edwin metrics. Elements that fail to parse are not
    # silently dropped: the element-level matcher below still counts every
    # expected element.
    result["lyric_boxes"] = []
    result["lyric_baselines"] = []
    result["instrument_name_boxes"] = []
    result["missing_text_chars"] = []
    metrics = None
    for element in elements:
        class_name = element.get("class", "")
        if class_name not in ("Lyrics", "InstrumentName"):
            continue
        if element.tag == SVG + "text":
            if metrics is None:
                metrics = edwin_metrics()
            box, baseline, missing = text_box(element, metrics)
            result["missing_text_chars"].extend(missing)
            if box is None:
                continue
            target = (
                result["lyric_boxes"]
                if class_name == "Lyrics"
                else result["instrument_name_boxes"]
            )
            target.append(box)
            if class_name == "Lyrics":
                result["lyric_baselines"].append(baseline)
            continue
        if element.tag != SVG + "path":
            continue
        box = bbox_of_path(element.get("d", ""))
        if box is None:
            continue
        sx, sy, tx, ty = transform_of(element)
        target = (
            result["lyric_boxes"] if class_name == "Lyrics" else result["instrument_name_boxes"]
        )
        target.append(
            (sx * box[0] + tx, sy * box[1] + ty, sx * box[2] + tx, sy * box[3] + ty)
        )
        if class_name == "Lyrics":
            # MuseScore writes one path per syllable with no transform; in
            # that case the path's bbox bottom is its baseline. scoretk
            # writes one path per glyph with the baseline in the transform.
            result["lyric_baselines"].append(ty if "transform" in element.attrib else box[3])
    result["system_boxes"] = systems
    # Top line of every five-line staff system, in staff spaces from the
    # page top: the P5 oracle measures page breaks and vertical positions.
    result["systems"] = [system[2] / spatium for system in systems]
    # A multi-staff system shares one x extent: group its five-line staves
    # together so the gaps between adjacent staves can be measured. Staves
    # are five lines one spatium apart (4 sp tall, `STAFF_HEIGHT`). As for
    # systems, a missing or unmatched staff remains in the denominator.
    groups: dict[tuple[float, float], list[float]] = {}
    for x0, x1, top in systems:
        key = (round(x0 / spatium, 1), round(x1 / spatium, 1))
        groups.setdefault(key, []).append(top / spatium)
    result["staff_groups"] = sorted(groups.values(), key=lambda tops: min(tops))
    result["staff_gaps"] = [
        round(top - previous - 4.0, 4)
        for tops in result["staff_groups"]
        for previous, top in zip(tops, tops[1:])
    ]
    # One list of bar-line x positions per staff system, in staff spaces.
    # Consecutive positions delimit a measure; the count per system is the
    # system break pattern. MuseScore draws a double/final bar line as two
    # strokes about 0.6-1.1 sp apart (thin + thick) and scoretk as two
    # rectangles 0.37 sp apart: both are ONE measure boundary, so lines less
    # than 1.5 sp apart are merged at their leftmost stroke (MuseScore draws
    # the thin stroke at the measure's right edge and the thick one after
    # it, `tdraw.cpp:752`).
    keys = barline_system_keys(barline_segments_abs, systems, spatium)
    by_system: dict[int, list[float]] = {}
    for key, local_x in sorted(
        (key, local_x) for key, (_, local_x, _) in zip(keys, raw_barlines)
    ):
        if local_x <= START_BARLINE_TOL:
            # MuseScore draws a start bar line at the left edge of every
            # staff of a multi-staff system; scoretk does not draw it on
            # ungrouped staves yet. It is not a measure boundary, and keeping
            # it on one side only would shift every measure width by one.
            continue
        group = by_system.setdefault(key, [])
        if not group or local_x - group[-1] > 1.5:
            group.append(local_x)
    # The staff lines' left edge is the first boundary of every system, so
    # the first measure is measured on both sides whether or not a start bar
    # line was drawn. Consecutive system groups are in reading order
    # (top to bottom).
    result["barlines_by_system"] = [[0.0] + by_system[key] for key in sorted(by_system)]
    result["measure_widths"] = [
        round(right - left, 4)
        for bars in result["barlines_by_system"]
        for left, right in zip(bars, bars[1:])
    ]
    return result


def lyric_syllables(parsed: dict) -> dict[tuple[tuple[int, int, int], int], dict[int, tuple[float, float, float, float]]]:
    """Bounding box of every lyric syllable, by (system, staff, verse, note).

    Neither SVG records the source `<no>` of a lyric. A verse is recovered
    from the rendered baseline, per system and per staff: MuseScore puts all
    syllables of verse n on the same line, `n * lyricsLineHeight * lineSpacing`
    below the staff (`lyricslayout.cpp:602-613`). Baselines within 0.7 sp are
    one line (a syllable's descender moves its path bbox bottom by up to
    0.5 sp), and the lines are numbered from the staff downwards.

    MuseScore emits one path per syllable, scoretk one Edwin path per glyph.
    A syllable is attached to a chord/rest segment, so each glyph is mapped
    to the nearest notehead x of its staff (within 3 sp). This also splits
    syllables whose glyph streams interleave because they were drawn on top
    of each other: a simple left-to-right word gap would merge them and hide
    the very collision the metric must report.
    """
    spatium = parsed.get("spatium", 1.0)
    systems = parsed.get("system_boxes", [])
    staff_key = lambda system: (
        round(system[0] / spatium), round(system[1] / spatium), round(system[2] / spatium)
    )
    note_x: dict[tuple[int, int, int], list[float]] = {}
    for x0, y0, x1, y1 in parsed.get("note_boxes_abs", []):
        centre = (x0 + x1) / 2
        middle = (y0 + y1) / 2
        for system in systems:
            sx0, sx1, top = system
            if sx0 - 3 * spatium <= centre <= sx1 + 3 * spatium and top <= middle <= top + 4 * spatium:
                note_x.setdefault(staff_key(system), set()).add(round(centre, 1))
                break
    for staff in note_x:
        note_x[staff] = sorted(note_x[staff])

    rows: dict[tuple[int, int, int], list[tuple[float, tuple[float, float, float, float]]]] = {}
    for baseline, box in zip(parsed.get("lyric_baselines", []), parsed.get("lyric_boxes", [])):
        x0, y0, x1, _y1 = box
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

    result: dict[tuple[tuple[int, int, int], int], dict[int, tuple[float, float, float, float]]] = {}
    for staff, items in rows.items():
        lines: list[list[float]] = []
        for baseline, _box in sorted(items):
            for line in lines:
                if abs(line[-1] - baseline) <= 0.7 * spatium:
                    line.append(baseline)
                    break
            else:
                lines.append([baseline])
        notes = note_x.get(staff, [])
        for verse, line in enumerate(sorted(lines, key=min)):
            groups: dict[int, tuple[float, float, float, float]] = {}
            for _, box in sorted(
                (item for item in items if item[0] in line), key=lambda item: item[1][0]
            ):
                centre = (box[0] + box[2]) / 2
                if notes:
                    index = min(range(len(notes)), key=lambda i: abs(notes[i] - centre))
                    key = index if abs(notes[index] - centre) <= 3 * spatium else len(notes) + round(centre)
                else:
                    key = round(centre)
                if key in groups:
                    previous = groups[key]
                    groups[key] = (
                        min(previous[0], box[0]), min(previous[1], box[1]),
                        max(previous[2], box[2]), max(previous[3], box[3]),
                    )
                else:
                    groups[key] = box
            result[(staff, verse)] = groups
    return result


def lyric_collision_pairs(parsed: dict) -> tuple[int, int]:
    """(different-verse overlaps, adjacent-syllable overlaps of one verse).

    Both figures are pairs of syllable bounding boxes that overlap by more
    than 0.1 sp in x **and** y. Grouping is per system and per staff, so a
    lyric below one staff cannot be matched with a syllable of another staff
    at the same y. Each pair counts once, including pairs from different
    voices of the same verse, and no overlap is excluded from the count.
    """
    spatium = parsed.get("spatium", 1.0)
    syllables = lyric_syllables(parsed)
    different = same = 0

    def overlaps(a: tuple[float, float, float, float], b: tuple[float, float, float, float]) -> bool:
        return (
            min(a[2], b[2]) - max(a[0], b[0]) > 0.1 * spatium
            and min(a[3], b[3]) - max(a[1], b[1]) > 0.1 * spatium
        )

    for staff in {key[0] for key in syllables}:
        verses = sorted(verse for key_staff, verse in syllables if key_staff == staff)
        for index, first in enumerate(verses):
            for second in verses[index + 1:]:
                different += sum(
                    overlaps(a, b)
                    for a in syllables[(staff, first)].values()
                    for b in syllables[(staff, second)].values()
                )
            groups = [syllables[(staff, first)][key] for key in sorted(syllables[(staff, first)])]
            same += sum(overlaps(a, b) for a, b in zip(groups, groups[1:]))
    return different, same


def instrument_name_clips(parsed: dict) -> tuple[int, int]:
    """(instrument-name glyphs, glyphs starting left of the page margin).

    The staff lines end at the printable area's right edge, so the page's
    left margin is the viewBox width minus that edge. A name starting further
    left is clipped by the printable area.
    """
    spatium = parsed.get("spatium", 1.0)
    systems = parsed.get("system_boxes", [])
    boxes = parsed.get("instrument_name_boxes", [])
    if not systems:
        return len(boxes), 0
    margin = parsed.get("page_width", 0.0) - max(x1 for _x0, x1, _top in systems)
    return len(boxes), sum(x0 < margin - 0.1 * spatium for x0, _y0, _x1, _y1 in boxes)


def barline_spread(parsed: dict) -> tuple[float, int, int]:
    """Bar-line x disagreement between the staves of one system.

    A MuseScore `Segment` is shared by every staff of a system: all staves must
    draw a boundary at the same x (`horizontalspacing.cpp:47-89`,
    `segment.cpp:2640-2697`). Bar lines are grouped by the five-line staff they
    cross, then compared ordinal by ordinal inside each system (staves of a
    system share their left x). Double strokes within 1.5 sp are one boundary.

    Returns (largest spread in staff spaces, boundaries with a spread above
    0.05 sp, boundaries compared).
    """
    spatium = parsed.get("spatium", 1.0)
    systems = parsed.get("system_boxes", [])
    segments = parsed.get("barline_segments_abs", [])
    buckets: dict[tuple[float, float], list[tuple[float, list[float]]]] = {}
    for x0, x1, top in systems:
        # Staves of one system share both edges of their staff lines; systems
        # below them share only the left edge. Grouping by the left edge
        # alone would merge every system of a page into one phantom system.
        key = (round(x0 / spatium, 1), round(x1 / spatium, 1))
        xs: list[float] = []
        for x, y0, y1 in sorted(segments):
            if y1 <= top - spatium / 2 or y0 >= top + 4.5 * spatium:
                continue
            if not xs or x - xs[-1] > 1.5 * spatium:
                xs.append(x)
        buckets.setdefault(key, []).append((top, xs))

    def agreement(first: list[float], second: list[float]) -> float:
        if not first or not second:
            return 0.0
        matched = sum(
            1 for x in first if any(abs(x - other) <= 2 * spatium for other in second)
        )
        return matched / len(first)

    spreads: list[float] = []
    for staves in buckets.values():
        systems_found: list[list[tuple[float, list[float]]]] = []
        for top, xs in sorted(staves):
            for group in systems_found:
                if (
                    top - group[0][0] <= 25 * spatium
                    and agreement(xs, group[0][1]) >= 0.6
                    and agreement(group[0][1], xs) >= 0.6
                ):
                    group.append((top, xs))
                    break
            else:
                systems_found.append([(top, xs)])
        for group in systems_found:
            if len(group) < 2:
                continue
            for boundary in group[0][1]:
                positions = []
                for _top, staff in group:
                    nearest = min(
                        (abs(x - boundary) for x in staff), default=3 * spatium
                    )
                    positions.append(nearest / spatium)
                spreads.append(max(positions))
    return (
        max(spreads, default=0.0),
        sum(spread > 0.05 for spread in spreads),
        len(spreads),
    )


def pair_by_nearest(left: list, right: list, key) -> list[tuple[int | None, int | None]]:
    """One-to-one greedy matching by a distance key, as index pairs.

    Surplus elements get a `None` index so they count as failures instead of
    being silently dropped. Indices rather than values are returned because
    noteheads at the same y are common.
    """
    used: set[int] = set()
    pairs: list[tuple[int | None, int | None]] = []
    for left_index, item in enumerate(left):
        best = min(
            (index for index in range(len(right)) if index not in used),
            key=lambda index: key(item, right[index]),
            default=None,
        )
        if best is None:
            pairs.append((left_index, None))
        else:
            used.add(best)
            pairs.append((left_index, best))
    pairs += [(None, index) for index in range(len(right)) if index not in used]
    return pairs


def pair_rests(reference: list, ours: list) -> list[tuple[int | None, int | None]]:
    """One-to-one matching of rests of the same shape, by |dy| then |dx|.

    Only rests whose bounding boxes agree within REST_SHAPE_TOL in both width
    and height are candidates: a whole rest and a quarter rest must not be
    matched just because they are close. Candidate pairs are taken globally
    from the smallest vertical distance, ties broken by horizontal distance,
    so the result does not depend on document order. Surplus rests get a
    `None` index and count as unmatched instead of being silently dropped.
    """
    candidates = sorted(
        (abs(left[1] - right[1]), abs(left[0] - right[0]), left_index, right_index)
        for left_index, left in enumerate(reference)
        for right_index, right in enumerate(ours)
        if abs(left[2] - right[2]) <= REST_SHAPE_TOL
        and abs(left[3] - right[3]) <= REST_SHAPE_TOL
    )
    used_left: set[int] = set()
    used_right: set[int] = set()
    pairs: list[tuple[int | None, int | None]] = []
    for _dy, _dx, left_index, right_index in candidates:
        if left_index in used_left or right_index in used_right:
            continue
        used_left.add(left_index)
        used_right.add(right_index)
        pairs.append((left_index, right_index))
    pairs += [(index, None) for index in range(len(reference)) if index not in used_left]
    pairs += [(None, index) for index in range(len(ours)) if index not in used_right]
    return pairs


def matrix_of(element: ET.Element) -> Matrix:
    """The element's whole transform list, composed left to right.

    Unlike `transform_of`, it keeps rotations (MuseScore arpeggios) and the
    `translate(x,y) scale(s)` chain of scoretk's small glyphs.
    """
    result = IDENTITY
    for name, arguments in TRANSFORM.findall(element.get("transform", "")):
        values = [float(value) for value in FLOAT.findall(arguments)]
        if name == "matrix" and len(values) == 6:
            step = tuple(values)
        elif name == "translate" and values:
            step = (1.0, 0.0, 0.0, 1.0, values[0], values[1] if len(values) > 1 else 0.0)
        elif name == "scale" and values:
            step = (values[0], 0.0, 0.0, values[-1], 0.0, 0.0)
        else:
            raise ValueError(f"unsupported transform {name}({arguments})")
        a, b, c, d, e, f = result
        sa, sb, sc, sd, se, sf = step
        result = (
            a * sa + c * sb, b * sa + d * sb,
            a * sc + c * sd, b * sc + d * sd,
            a * se + c * sf + e, b * se + d * sf + f,
        )
    return result


def points_box(points: list[tuple[float, float]]) -> tuple[float, float, float, float] | None:
    if not points:
        return None
    xs = [point[0] for point in points]
    ys = [point[1] for point in points]
    return min(xs), min(ys), max(xs), max(ys)


def element_box(element: ET.Element) -> tuple[float, float, float, float] | None:
    """Exact box of a drawn element in page units (stroke width excluded).

    `None` for a container (`<g>`); an unknown graphic element raises, so a
    sign cannot silently vanish from the counts.
    """
    matrix = matrix_of(element)
    tag = element.tag.removeprefix(SVG)
    if tag == "g":
        return None
    if tag == "path":
        return exact_bbox_of_path(element.get("d", ""), matrix)
    if tag in ("polyline", "polygon"):
        return points_box([apply(matrix, *p) for p in pairs(element.get("points", ""))])
    if tag == "text":
        box = text_box(element, edwin_metrics())[0]
        if box is None:
            raise ValueError(f"text sign without any known character: {element.text!r}")
        x0, y0, x1, y1 = box
    elif tag == "rect":
        x0, y0 = float(element.get("x", 0)), float(element.get("y", 0))
        x1 = x0 + float(element.get("width", 0))
        y1 = y0 + float(element.get("height", 0))
    elif tag == "line":
        x0, y0, x1, y1 = (float(element.get(name, 0)) for name in ("x1", "y1", "x2", "y2"))
    else:
        raise ValueError(f"unsupported sign element <{tag}>")
    return points_box([apply(matrix, x, y) for x in (x0, x1) for y in (y0, y1)])


def same_sign(name: str, a: tuple, b: tuple, spatium: float) -> bool:
    """Whether two element boxes of one class are parts of the same sign."""
    gap_x = (max(a[0], b[0]) - min(a[2], b[2])) / spatium
    gap_y = (max(a[1], b[1]) - min(a[3], b[3])) / spatium
    if name == "HairpinSegment":
        # The continuation of a hairpin on the next system is two lines with
        # the same x extent; two successive hairpins never share it.
        return (abs(a[0] - b[0]) <= TOL * spatium
                and abs(a[2] - b[2]) <= TOL * spatium and gap_y <= 3.0)
    gap = SIGN_CLASSES[name]
    return gap is not None and gap_x <= gap and gap_y <= gap


def union(boxes: list[tuple]) -> tuple[float, float, float, float]:
    return (min(b[0] for b in boxes), min(b[1] for b in boxes),
            max(b[2] for b in boxes), max(b[3] for b in boxes))


def group_boxes(name: str, boxes: list[tuple], spatium: float) -> list[list[tuple]]:
    """Element boxes that `same_sign` links, directly or through others."""
    groups: list[list[tuple]] = []
    for box in boxes:
        linked = [
            group for group in groups
            if any(same_sign(name, box, other, spatium) for other in group)
        ]
        merged = [box]
        for group in linked:
            merged.extend(group)
            groups.remove(group)
        groups.append(merged)
    return groups


def boxes_overlap(a: tuple, b: tuple, margin: float) -> bool:
    return (min(a[2], b[2]) - max(a[0], b[0]) > margin
            and min(a[3], b[3]) - max(a[1], b[1]) > margin)


def parse_signs(path: Path) -> dict[str, list[dict]]:
    """Signs of one page, by class.

    Each sign carries the index of its nearest staff, the centre of its box
    relative to that staff (`x` from its left edge, `y` from its top line) and
    its size, all in staff spaces.
    """
    elements = list(ET.parse(path).getroot().iter())
    _, _, spatium = staff_geometry(elements)
    systems = staff_systems(elements, spatium)
    boxes: dict[str, list[tuple]] = {name: [] for name in SIGN_CLASSES}
    for element in elements:
        name = element.get("class", "")
        if name in boxes and (box := element_box(element)) is not None:
            boxes[name].append(box)
    signs = [
        (name, parts)
        for name in SIGN_CLASSES
        for parts in group_boxes(name, boxes[name], spatium)
    ]
    heads = [
        box for element in elements
        if element.get("class", "") == "Note"
        and (box := element_box(element)) is not None
    ]
    margin = 0.2 * spatium
    result: dict[str, list[dict]] = {name: [] for name in SIGN_CLASSES}
    for index, (name, parts) in enumerate(signs):
        if not systems:
            raise ValueError(f"signs on a page without a staff: {path.name}")
        box = union(parts)
        cx, cy = (box[0] + box[2]) / 2, (box[1] + box[3]) / 2
        staff = min(
            range(len(systems)),
            key=lambda i: (
                not systems[i][0] - 3 * spatium <= cx <= systems[i][1] + 3 * spatium,
                abs(cy - (systems[i][2] + 2 * spatium)),
            ),
        )
        # Part against part: the box of a whole sign (an ottava with its
        # number and hook) covers much more than its ink.
        others = heads + [
            part for i, (_, group) in enumerate(signs) if i != index for part in group
        ]
        result[name].append({
            "staff": staff,
            "x": (cx - systems[staff][0]) / spatium,
            "y": (cy - systems[staff][2]) / spatium,
            "width": (box[2] - box[0]) / spatium,
            "height": (box[3] - box[1]) / spatium,
            "hit": any(boxes_overlap(part, other, margin)
                       for part in parts for other in others),
        })
    return result


def pair_signs(name: str, reference: list[dict], ours: list[dict]) -> list[tuple[int, int]]:
    """One-to-one pairs on the same page and staff, nearest centres first.

    Glyph signs must also agree in shape (REST_SHAPE_TOL, as for rests).
    """
    candidates = sorted(
        (math.hypot(a["x"] - b["x"], a["y"] - b["y"]), i, j)
        for i, a in enumerate(reference)
        for j, b in enumerate(ours)
        if (a["page"], a["staff"]) == (b["page"], b["staff"])
        and (name in STRETCHED_SIGNS
             or (abs(a["width"] - b["width"]) <= REST_SHAPE_TOL
                 and abs(a["height"] - b["height"]) <= REST_SHAPE_TOL))
    )
    used_left: set[int] = set()
    used_right: set[int] = set()
    result = []
    for _distance, i, j in candidates:
        if i not in used_left and j not in used_right:
            used_left.add(i)
            used_right.add(j)
            result.append((i, j))
    return result


SIGN_FIGURES = (
    "expected", "drawn", "total", "matched", "within_y", "within_both",
    "unmatched", "error_sum", "hits_ref", "hits_ours",
)


def compare_signs(reference: list[Path], ours: list[Path]) -> dict[str, dict]:
    """Sign figures of a whole score, by class (every page).

    `error_sum` is the sum over matched pairs of the signed vertical error
    (ours - reference, positive = ours too low).
    """
    sides = []
    for paths in (reference, ours):
        side: dict[str, list[dict]] = {name: [] for name in SIGN_CLASSES}
        for number, path in enumerate(paths):
            for name, signs in parse_signs(path).items():
                side[name].extend({**sign, "page": number} for sign in signs)
        sides.append(side)
    result = {}
    for name in SIGN_CLASSES:
        left, right = sides[0][name], sides[1][name]
        matched = pair_signs(name, left, right)
        errors = [right[j]["y"] - left[i]["y"] for i, j in matched]
        result[name] = {
            "expected": len(left),
            "drawn": len(right),
            "total": max(len(left), len(right)),
            "matched": len(matched),
            "within_y": sum(abs(error) <= TOL for error in errors),
            "within_both": sum(
                abs(left[i]["y"] - right[j]["y"]) <= TOL
                and abs(left[i]["x"] - right[j]["x"]) <= TOL
                for i, j in matched
            ),
            "unmatched": len(left) + len(right) - 2 * len(matched),
            "error_sum": sum(errors),
            "hits_ref": sum(sign["hit"] for sign in left),
            "hits_ours": sum(sign["hit"] for sign in right),
        }
    return result


def sign_table(totals: dict[str, dict]) -> list[str]:
    """Markdown table of the sign figures, one line per class."""
    lines = [
        "| Class | Expected | Drawn | Total | Matched | Within 0.1 sp, y "
        "| Within 0.1 sp, both | Unmatched (reference + ours) "
        "| Mean signed y error, sp | Colliding signs (reference / ours) |",
        "| --- " + "| ---: " * 9 + "|",
    ]
    overall = {key: sum(totals[name][key] for name in totals) for key in SIGN_FIGURES}
    for name, values in [*totals.items(), ("All", overall)]:
        error = (
            f"{values['error_sum'] / values['matched']:+.3f}" if values["matched"] else "-"
        )
        lines.append(
            f"| {name} | {values['expected']} | {values['drawn']} | {values['total']} "
            f"| {values['matched']} | {values['within_y']} | {values['within_both']} "
            f"| {values['unmatched']} | {error} "
            f"| {values['hits_ref']} / {values['hits_ours']} |"
        )
    return lines


def page_numbers(path: Path) -> list[int]:
    """Page numbers of `<id>-N.svg` files, in reading order."""
    numbers = []
    for path in path.glob("*-*.svg"):
        stem = path.stem.rsplit("-", 1)[-1]
        if stem.isdigit():
            numbers.append(int(stem))
    return sorted(numbers)


def barline_counts(parsed: dict) -> list[int]:
    """Number of bar-line boundaries per staff system: the system-break figure."""
    return [len(bars) for bars in parsed["barlines_by_system"]]


def pages(reference: list[Path], ours: list[Path]) -> dict:
    """Page count, page breaks and staff y positions of a whole score.

    Missing pages and unmatched systems are counted in the denominators:
    a file that fails to engrave cannot improve its own figures.
    """
    same_count = len(reference) == len(ours)
    per_page_equal = 0
    per_page_system_counts_equal = 0
    break_diffs: list[dict] = []
    y_total = 0
    y_within = 0
    y_error = 0.0
    y_matched = 0
    gap_total = 0
    gap_within = 0
    gap_error = 0.0
    gap_matched = 0
    gap_ref_sum = 0.0
    gap_ours_sum = 0.0
    overlaps_ref = 0
    overlaps_ours = 0
    lyrics_ref = 0
    lyrics_ours = 0
    lyric_hits_ref = 0
    lyric_hits_ours = 0
    barline_hits_ref = 0
    barline_hits_ours = 0
    spread_max_ref = 0.0
    spread_max_ours = 0.0
    spread_bad_ref = 0
    spread_bad_ours = 0
    spread_total_ref = 0
    spread_total_ours = 0
    names_ref = 0
    names_ours = 0
    name_clips_ref = 0
    name_clips_ours = 0
    missing_text_ref: list[str] = []
    missing_text_ours: list[str] = []
    verse_diff_ref = 0
    verse_diff_ours = 0
    verse_same_ref = 0
    verse_same_ours = 0
    note_hits_ref = 0
    note_hits_ours = 0

    def barline_crossings(parsed: dict) -> int:
        """Noteheads whose right edge passes the next bar line of their staff.

        Only heads on the same five-line staff as the bar line are compared;
        a bar line of a grand staff is assigned to its nearest staff system.
        """
        spatium = parsed.get("spatium", 1.0)
        systems = parsed.get("system_boxes", [])
        bars = parsed.get("barlines_abs", [])
        hits = 0
        for nx0, ny0, nx1, ny1 in parsed.get("note_boxes_abs", []):
            for x0, x1, top in systems:
                if not (ny1 > top and ny0 < top + 4 * spatium):
                    continue
                hits += sum(
                    1 for bx, by in bars
                    if abs(by - (top + 2 * spatium)) < 2 * spatium
                    and bx >= (nx0 + nx1) / 2 - spatium / 2
                    and bx < nx1 - spatium / 4
                )
        return hits

    def note_collisions(parsed: dict) -> int:
        return parsed.get("note_overlaps", 0)

    def lyric_collisions(parsed: dict) -> tuple[int, int]:
        """(number of lyric glyphs, number intersecting a staff band)."""
        boxes = parsed.get("lyric_boxes", [])
        spatium = parsed.get("spatium", 1.0)
        systems = parsed.get("system_boxes", [])
        hits = 0
        for lx0, ly0, lx1, ly1 in boxes:
            if any(
                lx1 > x0 and lx0 < x1 and ly1 > top and ly0 < top + 4 * spatium
                for x0, x1, top in systems
            ):
                hits += 1
        return len(boxes), hits

    def vertical(ref: dict, our: dict) -> None:
        nonlocal y_total, y_within, y_error, y_matched
        nonlocal gap_total, gap_within, gap_error, gap_matched
        nonlocal gap_ref_sum, gap_ours_sum, overlaps_ref, overlaps_ours
        nonlocal lyrics_ref, lyrics_ours, lyric_hits_ref, lyric_hits_ours
        nonlocal barline_hits_ref, barline_hits_ours
        nonlocal spread_max_ref, spread_max_ours, spread_bad_ref, spread_bad_ours
        nonlocal spread_total_ref, spread_total_ours
        nonlocal names_ref, names_ours, name_clips_ref, name_clips_ours
        nonlocal missing_text_ref, missing_text_ours
        nonlocal verse_diff_ref, verse_diff_ours, verse_same_ref, verse_same_ours
        nonlocal note_hits_ref, note_hits_ours
        barline_hits_ref += barline_crossings(ref)
        barline_hits_ours += barline_crossings(our)
        ref_max, ref_bad, ref_total = barline_spread(ref)
        our_max, our_bad, our_total = barline_spread(our)
        spread_max_ref = max(spread_max_ref, ref_max)
        spread_max_ours = max(spread_max_ours, our_max)
        spread_bad_ref += ref_bad
        spread_bad_ours += our_bad
        spread_total_ref += ref_total
        spread_total_ours += our_total
        ref_names, ref_clips = instrument_name_clips(ref)
        our_names, our_clips = instrument_name_clips(our)
        names_ref += ref_names
        names_ours += our_names
        name_clips_ref += ref_clips
        name_clips_ours += our_clips
        missing_text_ref.extend(ref.get("missing_text_chars", []))
        missing_text_ours.extend(our.get("missing_text_chars", []))
        ref_diff, ref_same = lyric_collision_pairs(ref)
        our_diff, our_same = lyric_collision_pairs(our)
        verse_diff_ref += ref_diff
        verse_diff_ours += our_diff
        verse_same_ref += ref_same
        verse_same_ours += our_same
        note_hits_ref += note_collisions(ref)
        note_hits_ours += note_collisions(our)
        ref_lyrics, ref_hits = lyric_collisions(ref)
        our_lyrics, our_hits = lyric_collisions(our)
        lyrics_ref += ref_lyrics
        lyrics_ours += our_lyrics
        lyric_hits_ref += ref_hits
        lyric_hits_ours += our_hits
        ref_systems = ref["systems"]
        our_systems = our["systems"]
        y_total += abs(len(ref_systems) - len(our_systems))
        for top_ref, top_our in zip(ref_systems, our_systems):
            y_total += 1
            difference = abs(top_ref - top_our)
            y_error += difference
            y_matched += 1
            if difference <= 0.5:
                y_within += 1
        ref_gaps = ref["staff_gaps"]
        our_gaps = our["staff_gaps"]
        # Unmatched adjacent-staff pairs count as failures, not as absent
        # data: a page that fails to engrave cannot improve its own figures.
        gap_total += abs(len(ref_gaps) - len(our_gaps))
        for gap_ref, gap_our in zip(ref_gaps, our_gaps):
            gap_total += 1
            difference = abs(gap_ref - gap_our)
            gap_error += difference
            gap_matched += 1
            if difference <= 0.5:
                gap_within += 1
        gap_ref_sum += sum(ref_gaps)
        gap_ours_sum += sum(our_gaps)
        overlaps_ref += sum(gap < 0 for gap in ref_gaps)
        overlaps_ours += sum(gap < 0 for gap in our_gaps)

    common = min(len(reference), len(ours))
    for number in range(common):
        ref = parse_svg(reference[number])
        our = parse_svg(ours[number])
        ref_bars = barline_counts(ref)
        our_bars = barline_counts(our)
        same_breaks = ref_bars == our_bars
        per_page_equal += int(same_breaks)
        per_page_system_counts_equal += int(
            len(ref["systems"]) == len(our["systems"])
        )
        if not same_breaks:
            break_diffs.append(
                {"page": number + 1, "reference": ref_bars, "ours": our_bars}
            )
        vertical(ref, our)
    # Pages present on only one side count as missing staff positions and
    # missing adjacent-staff gaps: use the other side's counts. They also
    # count as different system breaks, with no list on the missing side.
    extras: list[tuple[str, int, Path]] = []
    if len(reference) > len(ours):
        extras = [
            ("reference", number, path)
            for number, path in enumerate(reference[common:], start=common)
        ]
    elif len(ours) > len(reference):
        extras = [
            ("ours", number, path)
            for number, path in enumerate(ours[common:], start=common)
        ]
    for side, number, extra in extras:
        parsed = parse_svg(extra)
        break_diffs.append(
            {
                "page": number + 1,
                "reference": barline_counts(parsed) if side == "reference" else None,
                "ours": barline_counts(parsed) if side == "ours" else None,
            }
        )
        vertical(parsed, {"systems": [], "staff_gaps": []})
        vertical({"systems": [], "staff_gaps": []}, parsed)
    return {
        "page_count_equal": int(same_count),
        "page_count_ref": len(reference),
        "page_count_ours": len(ours),
        "pages_total": max(len(reference), len(ours)),
        "pages_common": min(len(reference), len(ours)),
        "breaks_equal": per_page_equal,
        "system_counts_equal": per_page_system_counts_equal,
        "all_breaks_equal": same_count and per_page_equal == len(reference),
        "break_diffs": break_diffs,
        "staff_y_total": y_total,
        "staff_y_within": y_within,
        "staff_y_error": y_error / y_matched if y_matched else 0.0,
        "staff_y_matched": y_matched,
        "staff_gap_total": gap_total,
        "staff_gap_within": gap_within,
        "staff_gap_error": gap_error / gap_matched if gap_matched else 0.0,
        "staff_gap_matched": gap_matched,
        "staff_gap_ref_mean": gap_ref_sum / gap_total if gap_total else 0.0,
        "staff_gap_ours_mean": gap_ours_sum / gap_total if gap_total else 0.0,
        "overlaps_ref": overlaps_ref,
        "overlaps_ours": overlaps_ours,
        "lyrics_ref": lyrics_ref,
        "lyrics_ours": lyrics_ours,
        "lyric_hits_ref": lyric_hits_ref,
        "lyric_hits_ours": lyric_hits_ours,
        "barline_hits_ref": barline_hits_ref,
        "barline_hits_ours": barline_hits_ours,
        "spread_max_ref": spread_max_ref,
        "spread_max_ours": spread_max_ours,
        "spread_bad_ref": spread_bad_ref,
        "spread_bad_ours": spread_bad_ours,
        "spread_total_ref": spread_total_ref,
        "spread_total_ours": spread_total_ours,
        "names_ref": names_ref,
        "names_ours": names_ours,
        "name_clips_ref": name_clips_ref,
        "name_clips_ours": name_clips_ours,
        "missing_text_ref": missing_text_ref,
        "missing_text_ours": missing_text_ours,
        "verse_diff_ref": verse_diff_ref,
        "verse_diff_ours": verse_diff_ours,
        "verse_same_ref": verse_same_ref,
        "verse_same_ours": verse_same_ours,
        "note_hits_ref": note_hits_ref,
        "note_hits_ours": note_hits_ours,
    }


def compare(reference: dict, ours: dict) -> dict:
    counts = {kind: max(len(reference[kind]), len(ours[kind])) for kind in ("Note", "Stem", "BarLine")}
    within = {kind: 0 for kind in counts}
    within_x = {kind: 0 for kind in counts}
    within_y = {kind: 0 for kind in counts}
    # Horizontal spacing figures: the same one-to-one nearest matching as the
    # both-axes figure, so an unmatched notehead is a failure of the x figure
    # too. The mean error is reported on matched pairs, with their count kept
    # next to it rather than silently dropping unmatched notes.
    note_x_within = 0
    note_x_error = 0.0
    note_x_matched = 0
    for kind in counts:
        matched = pair_by_nearest(
            reference[kind], ours[kind],
            lambda a, b: (a[0] - b[0]) ** 2 + (a[1] - b[1]) ** 2,
        )
        for left_index, right_index in matched:
            if left_index is None or right_index is None:
                continue
            left, right = reference[kind][left_index], ours[kind][right_index]
            dx = abs(left[0] - right[0])
            dy = abs(left[1] - right[1])
            if dx <= TOL:
                within_x[kind] += 1
            if dy <= TOL:
                within_y[kind] += 1
            if dx <= TOL and dy <= TOL:
                within[kind] += 1
            if kind == "Note":
                note_x_matched += 1
                note_x_error += dx
                if dx <= TOL:
                    note_x_within += 1

    # Vertical figures use y-only matching: horizontal spacing is fixed until
    # P2 and must not perturb the measurement of pitch/ledger/stem length.
    note_pairs = pair_by_nearest(
        reference["Note"], ours["Note"], lambda a, b: abs(a[1] - b[1])
    )
    matched_notes = sum(a is not None and b is not None for a, b in note_pairs)
    vertical = sum(
        a is not None and b is not None
        and abs(reference["Note"][a][1] - ours["Note"][b][1]) <= TOL
        for a, b in note_pairs
    )
    stem_pairs = pair_by_nearest(
        reference["Stem"], ours["Stem"],
        lambda a, b: (a[0] - b[0]) ** 2 + (a[1] - b[1]) ** 2,
    )
    ref_lengths = reference["stem_lengths"]
    our_lengths = ours["stem_lengths"]
    matched_stems = 0
    stem_length = 0
    for left_index, right_index in stem_pairs:
        if left_index is None or right_index is None:
            continue
        if left_index >= len(ref_lengths) or right_index >= len(our_lengths):
            continue
        matched_stems += 1
        if abs(ref_lengths[left_index] - our_lengths[right_index]) <= TOL:
            stem_length += 1
    ref_widths = reference["measure_widths"]
    our_widths = ours["measure_widths"]
    widths_total = max(len(ref_widths), len(our_widths))
    widths_within = sum(
        abs(left - right) <= TOL
        for left, right in zip(ref_widths, our_widths)
    )
    # A measure present on only one side contributes its whole width as an
    # error and fails the tolerance: no missing measure is excluded here.
    width_error = sum(
        abs(left - right) for left, right in zip(ref_widths, our_widths)
    ) + sum(width for width in ref_widths[len(our_widths):]) \
      + sum(width for width in our_widths[len(ref_widths):])
    # Rests are reported on their own, never folded into `counts`: the
    # "Elements compared" line must stay comparable with past measurements.
    # Their matching is restricted to equal shapes, then ordered by vertical
    # distance, so the signed error (ours - reference, positive = drawn too
    # low) measures a position defect, not a shape mismatch.
    rest_pairs = pair_rests(reference["rests"], ours["rests"])
    matched_rests = [
        (reference["rests"][left], ours["rests"][right])
        for left, right in rest_pairs
        if left is not None and right is not None
    ]
    rests_within = sum(
        abs(ref_rest[1] - our_rest[1]) <= TOL for ref_rest, our_rest in matched_rests
    )
    rests_error = (
        sum(our_rest[1] - ref_rest[1] for ref_rest, our_rest in matched_rests)
        / len(matched_rests)
        if matched_rests
        else 0.0
    )
    total = sum(counts.values())
    return {
        "rests_ref": len(reference["rests"]),
        "rests_ours": len(ours["rests"]),
        "rests_total": max(len(reference["rests"]), len(ours["rests"])),
        "rests_within": rests_within,
        "rests_matched": len(matched_rests),
        "rests_error": rests_error,
        "rests_unmatched": sum(
            left is None or right is None for left, right in rest_pairs
        ),
        "measure_widths_total": widths_total,
        "measure_widths_within": widths_within,
        "measure_width_error": width_error,
        "note_x_within": note_x_within,
        "note_x_error": note_x_error,
        "note_x_matched": note_x_matched,
        "systems_equal": barline_counts(reference) == barline_counts(ours),
        "counts": counts,
        "within": within,
        "within_x": within_x,
        "within_y": within_y,
        "within_total": sum(within.values()),
        "total": total,
        "share_within_0_1_sp": sum(within.values()) / total if total else 0.0,
        "vertical_pitch": vertical / matched_notes if matched_notes else 0.0,
        "stem_length": stem_length / matched_stems if matched_stems else 0.0,
        "matched_notes": matched_notes,
        "matched_stems": matched_stems,
    }


def new_totals() -> dict:
    """Empty accumulators of the file, element, page and rest figures."""
    return {
        "files": 0, "failures": 0, "total": 0, "within": 0,
        "matched_notes": 0, "vertical": 0.0, "matched_stems": 0,
        "stem": 0.0, "x": 0, "y": 0, "widths": 0, "widths_total": 0,
        "width_error": 0.0,
        "note_x": 0, "note_x_error": 0.0, "note_x_matched": 0,
        "systems_equal": 0, "files_breaks_equal": 0,
        "page_count": 0, "breaks": 0, "system_counts_equal": 0,
        "pages_total": 0, "pages_common": 0,
        "staff_y": 0, "staff_y_total": 0, "staff_y_error": 0.0, "staff_y_matched": 0,
        "staff_gap": 0, "staff_gap_total": 0, "staff_gap_error": 0.0,
        "staff_gap_matched": 0, "staff_gap_ref": 0.0, "staff_gap_ours": 0.0,
        "overlaps_ref": 0, "overlaps_ours": 0,
        "lyrics_ref": 0, "lyrics_ours": 0,
        "lyric_hits_ref": 0, "lyric_hits_ours": 0,
        "barline_hits_ref": 0, "barline_hits_ours": 0,
        "spread_max_ref": 0.0, "spread_max_ours": 0.0,
        "spread_bad_ref": 0, "spread_bad_ours": 0,
        "spread_total_ref": 0, "spread_total_ours": 0,
        "names_ref": 0, "names_ours": 0, "name_clips_ref": 0, "name_clips_ours": 0,
        "missing_text_ref": [], "missing_text_ours": [],
        "verse_diff_ref": 0, "verse_diff_ours": 0,
        "verse_same_ref": 0, "verse_same_ours": 0,
        "note_hits_ref": 0, "note_hits_ours": 0,
        "rests_ref": 0, "rests_ours": 0, "rests_total": 0, "rests_within": 0,
        "rests_matched": 0, "rests_error": 0.0, "rests_unmatched": 0,
    }


def add_file(totals: dict, row: dict) -> None:
    """Add one measured file (`row["compare"]` and `row["pages"]`)."""
    values = row["compare"]
    totals["files"] += 1
    totals["total"] += values["total"]
    totals["within"] += values["within_total"]
    totals["x"] += sum(values["within_x"].values())
    totals["y"] += sum(values["within_y"].values())
    totals["matched_notes"] += values["matched_notes"]
    totals["vertical"] += values["vertical_pitch"] * values["matched_notes"]
    totals["matched_stems"] += values["matched_stems"]
    totals["stem"] += values["stem_length"] * values["matched_stems"]
    totals["widths"] += values["measure_widths_within"]
    totals["widths_total"] += values["measure_widths_total"]
    totals["width_error"] += values["measure_width_error"]
    totals["note_x"] += values["note_x_within"]
    totals["note_x_error"] += values["note_x_error"]
    totals["note_x_matched"] += values["note_x_matched"]
    totals["systems_equal"] += int(values["systems_equal"])
    page_values = row["pages"]
    totals["files_breaks_equal"] += int(page_values["all_breaks_equal"])
    totals["page_count"] += page_values["page_count_equal"]
    totals["breaks"] += page_values["breaks_equal"]
    totals["system_counts_equal"] += page_values["system_counts_equal"]
    totals["pages_total"] += page_values["pages_total"]
    totals["pages_common"] += page_values["pages_common"]
    totals["staff_y"] += page_values["staff_y_within"]
    totals["staff_y_total"] += page_values["staff_y_total"]
    totals["staff_y_error"] += page_values["staff_y_error"] * page_values["staff_y_matched"]
    totals["staff_y_matched"] += page_values["staff_y_matched"]
    totals["staff_gap"] += page_values["staff_gap_within"]
    totals["staff_gap_total"] += page_values["staff_gap_total"]
    totals["staff_gap_error"] += page_values["staff_gap_error"] * page_values["staff_gap_matched"]
    totals["staff_gap_matched"] += page_values["staff_gap_matched"]
    totals["staff_gap_ref"] += page_values["staff_gap_ref_mean"] * page_values["staff_gap_total"]
    totals["staff_gap_ours"] += page_values["staff_gap_ours_mean"] * page_values["staff_gap_total"]
    totals["overlaps_ref"] += page_values["overlaps_ref"]
    totals["overlaps_ours"] += page_values["overlaps_ours"]
    totals["lyrics_ref"] += page_values["lyrics_ref"]
    totals["lyrics_ours"] += page_values["lyrics_ours"]
    totals["lyric_hits_ref"] += page_values["lyric_hits_ref"]
    totals["lyric_hits_ours"] += page_values["lyric_hits_ours"]
    totals["barline_hits_ref"] += page_values["barline_hits_ref"]
    totals["barline_hits_ours"] += page_values["barline_hits_ours"]
    totals["spread_max_ref"] = max(totals["spread_max_ref"], page_values["spread_max_ref"])
    totals["spread_max_ours"] = max(totals["spread_max_ours"], page_values["spread_max_ours"])
    totals["spread_bad_ref"] += page_values["spread_bad_ref"]
    totals["spread_bad_ours"] += page_values["spread_bad_ours"]
    totals["spread_total_ref"] += page_values["spread_total_ref"]
    totals["spread_total_ours"] += page_values["spread_total_ours"]
    totals["names_ref"] += page_values["names_ref"]
    totals["names_ours"] += page_values["names_ours"]
    totals["name_clips_ref"] += page_values["name_clips_ref"]
    totals["name_clips_ours"] += page_values["name_clips_ours"]
    totals["missing_text_ref"].extend(page_values["missing_text_ref"])
    totals["missing_text_ours"].extend(page_values["missing_text_ours"])
    totals["verse_diff_ref"] += page_values["verse_diff_ref"]
    totals["verse_diff_ours"] += page_values["verse_diff_ours"]
    totals["verse_same_ref"] += page_values["verse_same_ref"]
    totals["verse_same_ours"] += page_values["verse_same_ours"]
    totals["note_hits_ref"] += page_values["note_hits_ref"]
    totals["note_hits_ours"] += page_values["note_hits_ours"]
    totals["rests_ref"] += values["rests_ref"]
    totals["rests_ours"] += values["rests_ours"]
    totals["rests_total"] += values["rests_total"]
    totals["rests_within"] += values["rests_within"]
    totals["rests_matched"] += values["rests_matched"]
    totals["rests_error"] += values["rests_error"] * values["rests_matched"]
    totals["rests_unmatched"] += values["rests_unmatched"]


def summary_lines(totals: dict) -> list[str]:
    """The metric table of one group of files."""
    share = totals["within"] / totals["total"] if totals["total"] else 0.0
    vertical = totals["vertical"] / totals["matched_notes"] if totals["matched_notes"] else 0.0
    stem = totals["stem"] / totals["matched_stems"] if totals["matched_stems"] else 0.0
    share_x = totals["x"] / totals["total"] if totals["total"] else 0.0
    share_y = totals["y"] / totals["total"] if totals["total"] else 0.0
    share_widths = (
        totals["widths"] / totals["widths_total"] if totals["widths_total"] else 0.0
    )
    rest_share = (
        totals["rests_within"] / totals["rests_total"] if totals["rests_total"] else 0.0
    )
    rest_error = (
        totals["rests_error"] / totals["rests_matched"]
        if totals["rests_matched"] else 0.0
    )
    lines = [
        "| Metric | Value |",
        "| --- | ---: |",
        f"| Files measured | {totals['files']} |",
        f"| Failures (included) | {totals['failures']} |",
        f"| Elements compared | {totals['total']} |",
        f"| Within 0.1 sp, both axes | {share:.4f} ({totals['within']}/{totals['total']}) |",
        f"| Within 0.1 sp, x only | {share_x:.4f} |",
        f"| Within 0.1 sp, y only | {share_y:.4f} |",
        f"| Vertical pitch/ledger agreement | {vertical:.4f} "
        f"({totals['matched_notes']} matched noteheads) |",
        f"| Stem-length agreement | {stem:.4f} "
        f"({totals['matched_stems']} matched stems) |",
        f"| Measure widths within 0.1 sp | {share_widths:.4f} "
        f"({totals['widths']}/{totals['widths_total']}) |",
        f"| Measure width mean abs. error, sp (all measures, missing counted) | "
        f"{totals['width_error'] / totals['widths_total'] if totals['widths_total'] else 0.0:.3f} |",
        f"| Note x within 0.1 sp (unmatched counted) | "
        f"{totals['note_x'] / totals['total'] if totals['total'] else 0.0:.4f} "
        f"({totals['note_x']}/{totals['total']}) |",
        f"| Note x mean abs. error, sp (matched noteheads) | "
        f"{totals['note_x_error'] / totals['note_x_matched'] if totals['note_x_matched'] else 0.0:.3f} "
        f"({totals['note_x_matched']} matched) |",
        f"| Files with identical system breaks | "
        f"{totals['files_breaks_equal']}/{totals['files']} |",
        f"| Page 1 with identical system breaks | "
        f"{totals['systems_equal']}/{totals['files']} |",
        f"| Files with the oracle page count | {totals['page_count']}/{totals['files']} |",
        f"| Pages with identical system breaks | "
        f"{totals['breaks']}/{totals['pages_total']} |",
        f"| Pages with the same number of systems | "
        f"{totals['system_counts_equal']}/{totals['pages_common']} |",
        f"| Staff system tops within 0.5 sp | "
        f"{totals['staff_y']}/{totals['staff_y_total']} |",
        f"| Staff top mean abs. error, sp (matched positions) | "
        f"{totals['staff_y_error'] / totals['staff_y_matched'] if totals['staff_y_matched'] else 0.0:.3f} |",
        f"| Adjacent-staff gaps within 0.5 sp | "
        f"{totals['staff_gap']}/{totals['staff_gap_total']} |",
        f"| Adjacent-staff gap mean abs. error, sp (matched pairs) | "
        f"{totals['staff_gap_error'] / totals['staff_gap_matched'] if totals['staff_gap_matched'] else 0.0:.3f} |",
        f"| Mean adjacent-staff gap, sp (reference / ours) | "
        f"{totals['staff_gap_ref'] / totals['staff_gap_total'] if totals['staff_gap_total'] else 0.0:.3f}"
        f" / {totals['staff_gap_ours'] / totals['staff_gap_total'] if totals['staff_gap_total'] else 0.0:.3f} |",
        f"| Overlapping adjacent staves (reference / ours) | "
        f"{totals['overlaps_ref']} / {totals['overlaps_ours']} |",
        f"| Lyric ink drawn, MuseScore paths (one per syllable) / scoretk "
        f"characters (reference / ours) | {totals['lyrics_ref']} / {totals['lyrics_ours']} |",
        f"| Lyric ink boxes overlapping a staff (reference / ours) | "
        f"{totals['lyric_hits_ref']} / {totals['lyric_hits_ours']} |",
        f"| Noteheads crossing a bar line (reference / ours) | "
        f"{totals['barline_hits_ref']} / {totals['barline_hits_ours']} |",
        f"| Max bar-line x spread across staves of one system, sp (reference / ours) | "
        f"{totals['spread_max_ref']:.3f} / {totals['spread_max_ours']:.3f} |",
        f"| Boundaries with bar-line x spread > 0.05 sp (reference / ours) | "
        f"{totals['spread_bad_ref']}/{totals['spread_total_ref']} / "
        f"{totals['spread_bad_ours']}/{totals['spread_total_ours']} |",
        f"| Instrument-name ink drawn, MuseScore paths (one per name) / scoretk "
        f"characters (reference / ours) | {totals['names_ref']} / {totals['names_ours']} |",
        f"| Instrument-name ink boxes left of the page margin (reference / ours) | "
        f"{totals['name_clips_ref']} / {totals['name_clips_ours']} |",
        f"| Overlapping lyric syllables, different verses (reference / ours) | "
        f"{totals['verse_diff_ref']} / {totals['verse_diff_ours']} |",
        f"| Overlapping lyric syllables, same verse (reference / ours) | "
        f"{totals['verse_same_ref']} / {totals['verse_same_ours']} |",
        f"| Overlapping notehead pairs (reference / ours) | "
        f"{totals['note_hits_ref']} / {totals['note_hits_ours']} |",
        f"| Rests expected / drawn (reference / ours) | "
        f"{totals['rests_ref']} / {totals['rests_ours']} |",
        f"| Rests within 0.1 sp vertically | "
        f"{rest_share:.4f} ({totals['rests_within']}/{totals['rests_total']}) |",
        f"| Rest mean signed vertical error, sp (matched pairs, positive = ours too low) | "
        f"{rest_error:+.3f} ({totals['rests_matched']} matched) |",
        f"| Unmatched rests (reference + ours) | {totals['rests_unmatched']} |",
    ]
    missing = sorted(
        {character for side in (totals["missing_text_ref"], totals["missing_text_ours"])
         for character in side}
    )
    if missing:
        lines.append(
            f"| Text characters missing from the Edwin metrics (reference / ours) | "
            f"{len(totals['missing_text_ref'])} / {len(totals['missing_text_ours'])} "
            f"({', '.join(f'U+{ord(character):04X}' for character in missing)}) |"
        )
    return lines


def numbered_pages(directory: Path, identifier: str) -> list[Path]:
    return sorted(
        directory.glob(f"{identifier}-*.svg"),
        key=lambda path: int(path.stem.rsplit("-", 1)[-1]),
    )


def main() -> int:
    if len(sys.argv) != 2:
        sys.exit("usage : compare.py <out>")
    out = Path(sys.argv[1])
    corpus = (out / "lots/corpus.txt").read_text(encoding="utf-8").splitlines()
    rows = []
    # The synthetic `signe-*` scores are totalled apart, so that the corpus
    # figures stay comparable from one measurement to the next.
    groups = {
        synthetic: (
            new_totals(),
            {name: dict.fromkeys(SIGN_FIGURES, 0) for name in SIGN_CLASSES},
        )
        for synthetic in (False, True)
    }
    for source in corpus:
        if not source.strip():
            continue
        identifier = Path(source).stem
        totals, sign_totals = groups[identifier.startswith("signe-")]
        ref_pages = numbered_pages(out / "refs", identifier)
        our_pages = numbered_pages(out / "ours", identifier)
        row = {"id": identifier}
        rows.append(row)
        if ref_pages:
            # Apart from the other figures: a sign the parser cannot read must
            # not remove the whole file from them. If ours is unreadable, the
            # expected signs still count.
            for candidates in (our_pages, []):
                try:
                    row["signs"] = compare_signs(ref_pages, candidates)
                    break
                except (ET.ParseError, ValueError, OSError) as error:
                    row["signs_error"] = f"{type(error).__name__}: {error}"
            for name, values in row.get("signs", {}).items():
                for key in SIGN_FIGURES:
                    sign_totals[name][key] += values[key]
        if not ref_pages or not our_pages:
            row["error"] = "missing SVG" if not ref_pages else "missing ours"
            totals["failures"] += 1
            continue
        try:
            row["compare"] = compare(parse_svg(ref_pages[0]), parse_svg(our_pages[0]))
            row["pages"] = pages(ref_pages, our_pages)
        except (ET.ParseError, ValueError, OSError) as error:
            row["error"] = f"{type(error).__name__}: {error}"
            totals["failures"] += 1
            continue
        add_file(totals, row)

    (out / "raw.jsonl").write_text(
        "".join(json.dumps(row, ensure_ascii=False, sort_keys=True) + "\n" for row in rows),
        encoding="utf-8",
    )
    lines = [
        "# Engraving oracle — P1 skeleton",
        "",
        "Reference: MuseScore Studio 4.7.4 SVG; tolerance 0.1 staff space.",
        "Element coordinates are relative to their own staff system: comparing",
        "absolute y would measure the system distance, not pitch. Horizontal",
        "spacing is fixed until P2. Unmatched elements and failures count in",
        "the denominator of `within_0_1_sp`.",
        "",
    ]
    totals, sign_totals = groups[False]
    synthetic_totals, synthetic_signs = groups[True]
    lines += summary_lines(totals)
    lines += ["", "## Signs, corpus files", "", *sign_table(sign_totals)]
    if synthetic_totals["files"] + synthetic_totals["failures"]:
        lines += ["", "## Signs, `signe-*` files", "", *sign_table(synthetic_signs)]
        lines += ["", "## Other metrics, `signe-*` files", "", *summary_lines(synthetic_totals)]
    lines += ["", "## Failures", ""]
    failures = [
        f"- `{row['id']}`: {row[key]}"
        for row in rows for key in ("error", "signs_error") if key in row
    ]
    lines += failures or ["- none"]
    lines += ["", "## Files and pages with different system breaks", ""]
    break_diffs = []
    for row in rows:
        for diff in row.get("pages", {}).get("break_diffs", []):
            reference = (
                "missing" if diff["reference"] is None
                else "[" + ", ".join(map(str, diff["reference"])) + "]"
            )
            ours = (
                "missing" if diff["ours"] is None
                else "[" + ", ".join(map(str, diff["ours"])) + "]"
            )
            break_diffs.append(
                f"- `{row['id']}` page {diff['page']}: "
                f"reference {reference}; ours {ours}"
            )
    lines += break_diffs or ["- none"]
    lines.append("")
    (out / "resume.md").write_text("\n".join(lines), encoding="utf-8")
    print("\n".join(lines[:12]))
    return 0


if __name__ == "__main__":
    main()
