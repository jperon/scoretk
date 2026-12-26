// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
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

//! Fretboard diagrams (`TLayout::layoutFretDiagram`, `tlayout.cpp:2399-2527`,
//! `TDraw::draw(const FretDiagram*)`, `tdraw.cpp:1331-1515`): geometry read
//! from the 4.7.4 C++ and coordinates calculated by hand from it.

use scoretk_core::model::{
    Annotation, Chord, ChordRest, ChordRestKind, Duration, Fraction, FretBarre, FretDiagram,
    FretDot, FretDotType, FretMarker, FretMarkerType, FretOrientation, Harmony, Measure, Note,
    Part, Score, Segment, SegmentItem, SegmentType, Staff, Track, VOICES,
};
use scoretk_engrave::display::Geometry;
use scoretk_engrave::style::SP;
use scoretk_engrave::{DisplayList, Engraver, ItemKind, PageSpec};

type Box4 = (i32, i32, i32, i32);

const EPS: i32 = SP / 20; // 0.05 sp

fn near(value: i32, expected: i32, label: &str) {
    assert!(
        (value - expected).abs() <= EPS,
        "{label}: {value} != {expected} (diff {})",
        value - expected
    );
}

fn open_c_major() -> FretDiagram {
    FretDiagram {
        dots: vec![
            FretDot {
                string: 1,
                fret: 3,
                kind: FretDotType::Normal,
            },
            FretDot {
                string: 2,
                fret: 2,
                kind: FretDotType::Normal,
            },
            FretDot {
                string: 4,
                fret: 1,
                kind: FretDotType::Normal,
            },
        ],
        markers: vec![
            FretMarker {
                string: 0,
                kind: FretMarkerType::Cross,
            },
            FretMarker {
                string: 3,
                kind: FretMarkerType::Circle,
            },
            FretMarker {
                string: 5,
                kind: FretMarkerType::Circle,
            },
        ],
        ..FretDiagram::default()
    }
}

fn score(diagram: Option<FretDiagram>, text: &str, staves: usize) -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Guitare", "Gt."));
    for _ in 0..staves {
        score.add_staff_with(part, Staff::new(part));
    }
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 1));
    let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
    for staff in 0..staves {
        let track = Track::from_raw((staff * VOICES) as u32);
        let mut chord = Chord::default();
        chord.notes.push(score.add_note(Note::new(64, 18)));
        let mut rest = ChordRest::chord(Duration::whole());
        rest.kind = ChordRestKind::Chord(chord);
        segment.set_element(track, SegmentItem::ChordRest(rest));
        if staff == staves - 1 {
            if let Some(diagram) = diagram.clone() {
                let mut harmony = Harmony::new(text);
                harmony.fret_diagram = Some(diagram);
                segment.add_annotation(track, Annotation::Harmony(harmony));
            }
        }
    }
    measure.add_segment(segment);
    score.add_measure(measure);
    score
}

/// One 2/4 measure: a quarter rest, then a quarter chord carrying the
/// diagram, away from the system header clef.
fn delayed_score(diagram: FretDiagram) -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Guitare", "Gt."));
    score.add_staff_with(part, Staff::new(part));
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 2));
    let mut rest = ChordRest::rest(Duration::quarter());
    rest.kind = ChordRestKind::Rest(scoretk_core::model::Rest::default());
    let mut first = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
    first.set_element(Track::from_raw(0), SegmentItem::ChordRest(rest));
    measure.add_segment(first);
    let mut chord = Chord::default();
    chord.notes.push(score.add_note(Note::new(64, 18)));
    let mut chord_rest = ChordRest::chord(Duration::quarter());
    chord_rest.kind = ChordRestKind::Chord(chord);
    let tick = Fraction::new(1, 4);
    let mut segment = Segment::new(SegmentType::ChordRest, tick, 1);
    segment.set_element(Track::from_raw(0), SegmentItem::ChordRest(chord_rest));
    let mut harmony = Harmony::new("");
    harmony.fret_diagram = Some(diagram);
    segment.add_annotation(Track::from_raw(0), Annotation::Harmony(harmony));
    measure.add_segment(segment);
    score.add_measure(measure);
    score
}

fn page(score: &Score) -> DisplayList {
    Engraver::new(score, PageSpec::from_score(score))
        .expect("engrave")
        .page(0)
}

/// Top line of every staff, in page y, from the staff-line rectangles.
fn staff_tops(page: &DisplayList) -> Vec<i32> {
    let mut ys: Vec<i32> = page
        .items
        .iter()
        .filter_map(|item| match (item.kind, item.geometry) {
            (ItemKind::StaffLine, Geometry::Rect { y, h, .. }) => Some(y + h / 2),
            _ => None,
        })
        .collect();
    ys.sort_unstable();
    ys.dedup();
    let mut tops = Vec::new();
    let mut previous: Option<i32> = None;
    for y in ys {
        if previous.is_none_or(|p| y - p > 2 * SP) {
            tops.push(y);
        }
        previous = Some(y);
    }
    tops
}

fn first_notehead_x(page: &DisplayList) -> i32 {
    page.items
        .iter()
        .find_map(|item| match (item.kind, item.geometry) {
            (ItemKind::Notehead, Geometry::Path { x, .. }) => Some(x),
            _ => None,
        })
        .expect("notehead")
}

fn fret_items(page: &DisplayList) -> Vec<(Geometry, Box4)> {
    page.items
        .iter()
        .filter(|item| item.kind == ItemKind::FretDiagram)
        .filter_map(|item| item.bbox(page).map(|bbox| (item.geometry, bbox)))
        .collect()
}

fn line_host(page: &DisplayList) -> i32 {
    // Segment x of the diagram and staff top of the last staff.
    let top = *staff_tops(page).last().expect("staff");
    let _ = top;
    first_notehead_x(page)
}

#[test]
fn open_c_major_draws_nut_strings_frets_dots_and_markers() {
    let diagram = open_c_major();
    let score = score(Some(diagram), "", 1);
    let page = page(&score);
    let top = staff_tops(&page)[0];
    let segment = line_host(&page);

    // Straight from TLayout::layoutFretDiagram and TDraw::draw(FretDiagram*):
    // sp = 1024, stringLineWidth = 0.08 sp = 82, nutLineWidth = 0.3 sp = 307,
    // stringDist = 0.7 sp = 717, fretDist = 0.7 sp = 717,
    // markerSize = stringDist * 0.8 = 574, dotDiameter = 0.5 sp = 512.
    let string_dist = 717;
    let fret_dist = 717;
    let slw = 82;
    let nut_w = 307;
    let marker_size = 574;
    let dot = 512;
    let width = 5 * string_dist + marker_size;
    let height = 4 * fret_dist + 41 + 1076;
    let ox = segment + (1331 - 5 * string_dist) / 2;
    let oy = top - ((height - 1076) + 1024);

    // Shape footprint (`shape.add(RectF(x, y, w, h))`).
    let shape = fret_items(&page)
        .into_iter()
        .find_map(|(geometry, bbox)| match geometry {
            Geometry::Box { .. } => Some(bbox),
            _ => None,
        })
        .expect("shape box");
    near(shape.0, ox - 287, "shape left");
    near(shape.1, oy - 1076, "shape top");
    near(shape.2 - shape.0, width, "shape width");
    near(shape.3 - shape.1, height, "shape height");

    // Nut: flat-capped line from -slw/2 to x2+slw/2 at nutY.
    let rects: Vec<(i32, i32, i32, i32)> = fret_items(&page)
        .into_iter()
        .filter_map(|(geometry, _)| match geometry {
            Geometry::Rect { x, y, w, h } => Some((x, y, w, h)),
            _ => None,
        })
        .collect();
    let nut = rects.iter().find(|rect| rect.3 == nut_w).expect("nut line");
    near(nut.0, ox - 41, "nut left");
    near(nut.0 + nut.2, ox + 5 * string_dist + 41, "nut right");
    near(nut.1 + nut.3 / 2, oy - 113, "nut y");

    // Six strings, each x = stringDist * i, from y=0 to frets*fretDist+slw/2.
    let strings: Vec<_> = rects
        .iter()
        .filter(|rect| rect.2 == slw && rect.3 > 2 * SP)
        .collect();
    assert_eq!(strings.len(), 6);
    for (index, string) in strings.iter().enumerate() {
        near(
            string.0 + slw / 2,
            ox + string_dist * index as i32,
            "string x",
        );
        near(string.1, oy, "string top");
        near(
            string.1 + string.3,
            oy + 4 * fret_dist + 41,
            "string bottom",
        );
    }

    // Four frets at y = fretDist * i.
    let frets: Vec<_> = rects
        .iter()
        .filter(|rect| rect.2 > 2 * SP && rect.3 == slw)
        .collect();
    assert_eq!(frets.len(), 4);
    for (index, fret) in frets.iter().enumerate() {
        near(
            fret.1 + slw / 2,
            oy + fret_dist * (index as i32 + 1),
            "fret y",
        );
        near(fret.0, ox, "fret left");
        near(fret.0 + fret.2, ox + 5 * string_dist, "fret right");
    }

    // Filled dots: diameter dotDiameter, centre on the fret cell.
    let dots: Vec<_> = fret_items(&page)
        .into_iter()
        .filter_map(|(geometry, _)| match geometry {
            Geometry::Ellipse {
                x,
                y,
                w,
                h,
                stroke: 0,
            } => Some((x, y, w, h)),
            _ => None,
        })
        .collect();
    assert_eq!(dots.len(), 3);
    for (string, fret, x, y, w, h) in [
        (1, 3, dots[0].0, dots[0].1, dots[0].2, dots[0].3),
        (2, 2, dots[1].0, dots[1].1, dots[1].2, dots[1].3),
        (4, 1, dots[2].0, dots[2].1, dots[2].2, dots[2].3),
    ] {
        near(w, dot, "dot width");
        near(h, dot, "dot height");
        near(x + dot / 2, ox + string_dist * string, "dot x");
        near(
            y + dot / 2,
            oy + (fret_dist as f64 * (fret as f64 - 0.5)).round() as i32,
            "dot y",
        );
    }

    // Circle marker on string 3, outline stringLineWidth * 1.2 = 98.
    let circles: Vec<_> = fret_items(&page)
        .into_iter()
        .filter_map(|(geometry, _)| match geometry {
            Geometry::Ellipse { x, y, w, h, stroke } if stroke > 0 => Some((x, y, w, h, stroke)),
            _ => None,
        })
        .collect();
    assert_eq!(circles.len(), 2);
    let marker_y = oy - 113 - 154 - marker_size - 205;
    for (string, circle) in [(3, circles[0]), (5, circles[1])] {
        near(circle.0 + 287, ox + string_dist * string, "circle x");
        near(circle.1, marker_y, "circle y");
        near(circle.2, marker_size, "circle size");
        near(circle.4, 98, "circle pen");
    }

    // The one cross marker (string 0): two lines of width 98, box markerSize.
    let crosses: Vec<_> = fret_items(&page)
        .into_iter()
        .filter_map(|(geometry, _)| match geometry {
            Geometry::Line {
                x1,
                y1,
                x2,
                y2,
                width,
                ..
            } => Some((x1, y1, x2, y2, width)),
            _ => None,
        })
        .collect();
    assert_eq!(crosses.len(), 2);
    let x = ox - 287;
    near(crosses[0].0, x, "cross x1");
    near(crosses[0].1, marker_y, "cross y1");
    near(crosses[0].2, x + marker_size, "cross x2");
    near(crosses[0].3, marker_y + marker_size, "cross y2");
    near(crosses[1].0, x, "cross back x1");
    near(crosses[1].1, marker_y + marker_size, "cross back y1");
    near(crosses[1].2, x + marker_size, "cross back x2");
    near(crosses[1].3, marker_y, "cross back y2");
    near(crosses[0].4, 98, "cross pen");
}

#[test]
fn fifth_fret_barre_fret_number_and_dot_kinds() {
    let mut diagram = FretDiagram {
        fret_offset: 4,
        ..FretDiagram::default()
    };
    diagram.barres.push(FretBarre {
        start: 0,
        end: -1,
        fret: 1,
    });
    diagram.dots.push(FretDot {
        string: 1,
        fret: 3,
        kind: FretDotType::Cross,
    });
    diagram.dots.push(FretDot {
        string: 2,
        fret: 3,
        kind: FretDotType::Square,
    });
    diagram.dots.push(FretDot {
        string: 3,
        fret: 3,
        kind: FretDotType::Triangle,
    });
    let score = delayed_score(diagram);
    let page = page(&score);
    let top = staff_tops(&page)[0];
    let segment = line_host(&page);

    // barreLineWidth 0.85, dotDiameter 512:
    // padding = 0.4 * 717 + 0.20 * 512 * 0.85 = 286.8 + 87.04 = 373.84
    // -> 374; text "5" at 6 pt (Edwin em 1238, advance 556/1000 = 688);
    // xdiff = 1062; shape x = -287 - 1062 = -1349.
    let string_dist = 717;
    let fret_dist = 717;
    let ox = segment + (1331 - 5 * string_dist) / 2;
    let oy = top - ((4 * fret_dist + 41) + 1024);
    let shape = fret_items(&page)
        .into_iter()
        .find_map(|(geometry, bbox)| match geometry {
            Geometry::Box { .. } => Some(bbox),
            _ => None,
        })
        .expect("shape box");
    near(shape.0, ox - 1349, "shape left with number");
    near(shape.1, oy - 1076, "shape top");
    near(
        shape.2 - shape.0,
        5 * string_dist + 574 + 1062,
        "shape width",
    );

    // Fret number `5` right-aligned at x = -padding from string 0.
    let number = page
        .items
        .iter()
        .find_map(|item| match (item.kind, item.geometry) {
            (ItemKind::Text, Geometry::Text { codepoint, x, .. })
                if char::from_u32(u32::from(codepoint)) == Some('5') =>
            {
                Some(x)
            }
            _ => None,
        })
        .expect("fret number");
    near(number + 688, ox - 374, "fret number right edge");

    // Barre on fret 1: y = fretDist * 0.5, from string 0 to string 5, round
    // cap, pen = dotDiameter * barreLineWidth = 435.
    let barre = fret_items(&page)
        .into_iter()
        .find_map(|(geometry, _)| match geometry {
            Geometry::Line {
                x1,
                y1,
                x2,
                y2,
                width,
                round_cap: true,
            } => Some((x1, y1, x2, y2, width)),
            _ => None,
        })
        .expect("barre line");
    near(barre.0, ox, "barre start");
    near(barre.2, ox + 5 * string_dist, "barre end");
    near(barre.1, oy + 359, "barre y");
    near(barre.3, oy + 359, "barre y2");
    near(barre.4, 435, "barre width");

    // Cross dot: two lines at 1.5 * stringLineWidth * 1.2 = 148.
    let cross_lines: Vec<_> = fret_items(&page)
        .into_iter()
        .filter_map(|(geometry, _)| match geometry {
            Geometry::Line {
                x1,
                y1,
                x2,
                y2,
                width: 148,
                round_cap: false,
            } => Some((x1, y1, x2, y2)),
            _ => None,
        })
        .collect();
    assert_eq!(cross_lines.len(), 2);
    let dot_x = ox + string_dist - 256;
    let dot_y = oy + 1793 - 256;
    near(cross_lines[0].0, dot_x, "cross dot x");
    near(cross_lines[0].1, dot_y, "cross dot y");
    near(cross_lines[0].2, dot_x + 512, "cross dot x2");

    // Square outline: four sides of pen 98 around the 512 box.
    let square_sides: Vec<_> = fret_items(&page)
        .into_iter()
        .filter_map(|(geometry, _)| match geometry {
            Geometry::Rect { x, y, w, h: 98 } if w > 500 && w < 700 => Some((x, y, w)),
            Geometry::Rect { x, y, w: 98, h } if h > 500 && h < 700 => Some((x, y, h)),
            _ => None,
        })
        .collect();
    assert_eq!(square_sides.len(), 4);
    near(
        square_sides[0].0,
        ox + 2 * string_dist - 256 - 49,
        "square left",
    );

    // Triangle dot: three lines of pen 98 (two slanted + base).
    let triangle_lines: Vec<_> = fret_items(&page)
        .into_iter()
        .filter_map(|(geometry, _)| match geometry {
            Geometry::Line {
                x1,
                y1,
                x2,
                y2,
                width: 98,
                ..
            } => Some((x1, y1, x2, y2)),
            _ => None,
        })
        .collect();
    assert_eq!(triangle_lines.len(), 3);
    near(
        triangle_lines[2].1,
        oy + 1793 - 256 + 512,
        "triangle base y",
    );
}

#[test]
fn harmony_sits_above_the_diagram() {
    let score = score(Some(open_c_major()), "C", 1);
    let page = page(&score);
    let shape = fret_items(&page)
        .into_iter()
        .find_map(|(geometry, bbox)| match geometry {
            Geometry::Box { .. } => Some(bbox),
            _ => None,
        })
        .expect("shape box");
    let mut harmony: Option<Box4> = None;
    for item in page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Harmony)
    {
        let bbox = item.bbox(&page).expect("glyph bbox");
        harmony = Some(match harmony {
            Some(old) => (
                old.0.min(bbox.0),
                old.1.min(bbox.1),
                old.2.max(bbox.2),
                old.3.max(bbox.3),
            ),
            None => bbox,
        });
    }
    let harmony = harmony.expect("chord symbol above diagram");
    // `TLayout::layoutFretDiagram` pushes the chord symbol to clear the
    // diagram shape by minHarmonyDistance 0.5 sp (`tlayout.cpp:2519-2527`).
    near(harmony.3, shape.1 - SP / 2, "harmony bottom above shape");
    // chordAlignmentToFretboard default HCENTER: centred on mainWidth, i.e.
    // on the notehead centre segment + headWidth/2.
    let segment = line_host(&page);
    near(
        (harmony.0 + harmony.2) / 2,
        segment + 1331 / 2,
        "harmony centre",
    );
}

#[test]
fn a_diagram_pushes_the_next_staff() {
    let mut score = score(Some(open_c_major()), "", 2);
    // A small akkolade gap so the diagram, not the style, decides the space.
    score.engraving.style.akkolade_distance_sp = 1.0;
    score.engraving.style.enable_vertical_spread = false;
    let page = page(&score);
    let tops = staff_tops(&page);
    assert_eq!(tops.len(), 2);
    let gap = tops[1] - tops[0] - 4 * SP;
    assert!(
        gap > SP,
        "diagram did not widen the 1 sp akkolade gap: {gap}"
    );
    // The diagram shape top stands minVerticalDistance 0.5 sp below the
    // lowest ink of the upper staff (`VerticalSpacing`, autoplace shape).
    let shape = fret_items(&page)
        .into_iter()
        .find_map(|(geometry, bbox)| match geometry {
            Geometry::Box { .. } => Some(bbox),
            _ => None,
        })
        .expect("shape box");
    let clearance = PageSpec::from_score(&score).skyline_clearance;
    let upper_bottom = page
        .items
        .iter()
        .filter(|item| item.kind != ItemKind::FretDiagram && item.source.staff() == Some(0))
        .filter_map(|item| item.bbox(&page))
        .filter(|bbox| bbox.0 < shape.2 + clearance && shape.0 < bbox.2 + clearance)
        .map(|bbox| bbox.3)
        .max()
        .expect("upper staff ink overlapping the diagram");
    near(shape.1 - upper_bottom, SP / 2, "diagram clearance");
}

#[test]
fn slur_style_barre_draws_the_curve_and_dot_style_fill() {
    let mut diagram = FretDiagram {
        fret_offset: 4,
        ..FretDiagram::default()
    };
    diagram.barres.push(FretBarre {
        start: 0,
        end: -1,
        fret: 1,
    });
    let mut score = delayed_score(diagram);
    score.engraving.style.barre_appearance_slur = true;
    let page = page(&score);
    let top = staff_tops(&page)[0];
    let segment = line_host(&page);
    let ox = segment + (1331 - 5 * 717) / 2;
    let oy = top - ((4 * 717 + 41) + 1024);

    let curves: Vec<_> = page
        .items
        .iter()
        .filter_map(|item| match (item.kind, item.geometry) {
            (ItemKind::FretDiagram, Geometry::Curve(path)) => Some(path),
            _ => None,
        })
        .collect();
    assert_eq!(curves.len(), 1);
    let path = curves[0];
    // TLayout::layoutFretDiagram barre curve on fret 1, strings 0..5:
    // insetX = 2*slw = 164, insetY = nut + slw = 389, shoulder 0.5*fretDist,
    // slurThickness 0.10*sp = 102.
    near(path.start.0 - ox, 164, "barre start x");
    near(path.start.1 - oy, -164, "barre start y");
    near(path.end.0 - ox, 5 * 717 - 164, "barre end x");
    near(path.end.1 - oy, -164, "barre end y");
    near(path.c1.0 - ox, 164 + 651, "barre c1 x");
    near(path.c1.1 - oy, -625, "barre c1 y");
    near(path.back1.1 - oy, -420, "barre back1 y");
    // addDotForDotStyleBarre adds a dot on each of the six strings.
    let dots = page
        .items
        .iter()
        .filter(|item| {
            matches!(
                (item.kind, item.geometry),
                (ItemKind::FretDiagram, Geometry::Ellipse { stroke: 0, .. })
            )
        })
        .count();
    assert_eq!(dots, 6);
}

#[test]
fn fingerings_enter_the_shape_and_shift_the_diagram_up() {
    let mut diagram = open_c_major();
    diagram.show_fingering = true;
    diagram.fingering = vec![4, 0, 2, 0, 0, 4];
    let score = score(Some(diagram), "", 1);
    let page = page(&score);
    let top = staff_tops(&page)[0];
    let segment = line_host(&page);

    let string_dist = 717;
    let fret_dist = 717;
    let nut_w = 307;
    let base_h = 4 * fret_dist + 41 + 1076;
    let grid_bottom = -1076 + base_h;
    let em = 1238;
    let cap = 704 * em / 1000;
    let padding = (0.2 * SP as f64).round() as i32;
    let baseline = grid_bottom + cap + padding;
    let full_bottom = baseline;
    let full_top = -1076;
    let advance = 556 * em / 1000;
    let half = advance / 2;
    let ink4_left = 28 * em / 1000;
    let ink4_right = 527 * em / 1000;
    let full_left = -half + ink4_left;
    let full_right = 5 * string_dist - half + ink4_right;
    let ox = segment + (1331 - 5 * string_dist) / 2;
    let oy = top - (full_bottom + 1024);

    let shape = fret_items(&page)
        .into_iter()
        .find_map(|(geometry, bbox)| match geometry {
            Geometry::Box { .. } => Some(bbox),
            _ => None,
        })
        .expect("shape box");
    near(shape.0, ox + full_left, "shape left with fingerings");
    near(shape.1, oy + full_top, "shape top with fingerings");
    near(
        shape.2 - shape.0,
        full_right - full_left,
        "shape width with fingerings",
    );
    near(
        shape.3 - shape.1,
        full_bottom - full_top,
        "shape height with fingerings",
    );
    assert!(
        full_bottom > grid_bottom && full_top == -1076,
        "test expects fingerings below the grid"
    );

    let nut = fret_items(&page)
        .into_iter()
        .find_map(|(geometry, _)| match geometry {
            Geometry::Rect { y, h, .. } if h == nut_w => Some(y + h / 2),
            _ => None,
        })
        .expect("nut line");
    near(nut, oy - 113, "nut follows the shifted origin");

    let mut fours: Vec<(i32, i32)> = page
        .items
        .iter()
        .filter_map(|item| match (item.kind, item.geometry) {
            (
                ItemKind::Text,
                Geometry::Text {
                    codepoint, x, y, ..
                },
            ) if char::from_u32(u32::from(codepoint)) == Some('4') => Some((x, y)),
            _ => None,
        })
        .collect();
    fours.sort_unstable();
    assert_eq!(fours.len(), 2, "deux doigtés 4 attendus : {fours:?}");
    near(fours[0].0, ox - half, "fingering on string 0 x");
    near(
        fours[1].0,
        ox + 5 * string_dist - half,
        "fingering on string 5 x",
    );
    for (_, y) in &fours {
        near(*y, oy + baseline, "fingering baseline from grid y + h");
    }
}

#[test]
fn square_dot_stroke_is_centered_on_the_rect_border() {
    let mut diagram = FretDiagram::default();
    diagram.dots.push(FretDot {
        string: 0,
        fret: 1,
        kind: FretDotType::Square,
    });
    let score = score(Some(diagram), "", 1);
    let page = page(&score);
    let top = staff_tops(&page)[0];
    let segment = line_host(&page);
    let string_dist = 717;
    let ox = segment + (1331 - 5 * string_dist) / 2;
    let oy = top - (4 * 717 + 41 + 1024);
    let dotd = 512;
    let sym_width = 98;
    let half = sym_width / 2;
    let x = ox - dotd / 2;
    let y = oy + (717.0f64 * 0.5).round() as i32 - dotd / 2;

    let rects: Vec<(i32, i32, i32, i32)> = fret_items(&page)
        .into_iter()
        .filter_map(|(geometry, _)| match geometry {
            Geometry::Rect { x, y, w, h } => Some((x, y, w, h)),
            _ => None,
        })
        .filter(|(_, _, w, h)| *w == sym_width && *h > dotd || *h == sym_width && *w > dotd)
        .collect();
    assert_eq!(rects.len(), 4, "quatre côtés du carré : {rects:?}");
    let left = rects.iter().map(|r| r.0).min().unwrap();
    let top_edge = rects.iter().map(|r| r.1).min().unwrap();
    let right = rects.iter().map(|r| r.0 + r.2).max().unwrap();
    let bottom = rects.iter().map(|r| r.1 + r.3).max().unwrap();
    assert_eq!(
        (left, top_edge, right, bottom),
        (x - half, y - half, x + dotd + half, y + dotd + half)
    );
    for (rx, ry, rw, rh) in &rects {
        if *rw == sym_width {
            assert_eq!((*ry, *rh), (y - half, dotd + sym_width), "côté vertical");
            assert!(*rx == x - half || *rx == x + dotd - half, "x vertical {rx}");
        } else {
            assert_eq!(
                (*rx, *ry, *rw, *rh),
                (x - half, y - half, dotd + sym_width, sym_width),
                "côté haut"
            );
            break;
        }
    }
}

#[test]
fn two_slur_barres_draw_each_curve_once() {
    let mut diagram = FretDiagram {
        fret_offset: 4,
        ..FretDiagram::default()
    };
    diagram.barres.push(FretBarre {
        start: 0,
        end: -1,
        fret: 1,
    });
    diagram.barres.push(FretBarre {
        start: 1,
        end: 3,
        fret: 2,
    });
    let mut score = delayed_score(diagram);
    score.engraving.style.barre_appearance_slur = true;
    let page = page(&score);
    let curves: Vec<_> = page
        .items
        .iter()
        .filter_map(|item| match (item.kind, item.geometry) {
            (ItemKind::FretDiagram, Geometry::Curve(path)) => Some(path),
            _ => None,
        })
        .collect();
    assert_eq!(curves.len(), 2, "un tracé par barré : {curves:?}");
    assert_ne!(
        curves[0].start.1, curves[1].start.1,
        "les deux barrés sont sur des frettes différentes"
    );
}

#[test]
fn horizontal_open_c_major_draws_nut_strings_frets_dots_and_markers() {
    let mut diagram = open_c_major();
    diagram.orientation = FretOrientation::Horizontal;
    let score = score(Some(diagram), "", 1);
    let page = page(&score);
    let top = staff_tops(&page)[0];
    let segment = line_host(&page);

    // Same constants as the vertical test, swapped (`tlayout.cpp:2449-2456`):
    // vertical shape 4159 x 3985 at (-287, -1076) becomes 3985 x 4159 at
    // (-1076, -287), and mainWidth is fretDist * frets = 2868
    // (`fret.cpp:268-269`). Drawing rotation (`tdraw.cpp:1335-1339`) sends a
    // vertical point (x, y) to (y, L - x), L = 3585: string 0 at the bottom.
    let string_dist = 717;
    let fret_dist = 717;
    let slw = 82;
    let nut_w = 307;
    let marker_size = 574;
    let dot = 512;
    let span = 5 * string_dist;
    let shape_w = 4 * fret_dist + 41 + 1076;
    let shape_h = span + marker_size;
    let ox = segment + (1331 - 4 * fret_dist) / 2;
    let oy = top - ((shape_h - 287) + SP);

    let shape = fret_items(&page)
        .into_iter()
        .find_map(|(geometry, bbox)| match geometry {
            Geometry::Box { .. } => Some(bbox),
            _ => None,
        })
        .expect("shape box");
    near(shape.0, ox - 1076, "shape left");
    near(shape.1, oy - 287, "shape top");
    near(shape.2 - shape.0, shape_w, "shape width");
    near(shape.3 - shape.1, shape_h, "shape height");

    let rects: Vec<(i32, i32, i32, i32)> = fret_items(&page)
        .into_iter()
        .filter_map(|(geometry, _)| match geometry {
            Geometry::Rect { x, y, w, h } => Some((x, y, w, h)),
            _ => None,
        })
        .collect();

    // Nut becomes the vertical line at x = nutY, from slw/2 left of string 0
    // (bottom) to slw/2 right of the last string (top).
    let nut = rects.iter().find(|rect| rect.2 == nut_w).expect("nut line");
    near(nut.0 + nut.2 / 2, ox - 113, "nut x");
    near(nut.1, oy - 41, "nut top");
    near(nut.1 + nut.3, oy + span + 41, "nut bottom");

    // Six horizontal strings: string 0 first, at the bottom (y = L).
    let strings: Vec<_> = rects
        .iter()
        .filter(|rect| rect.3 == slw && rect.2 > 2 * SP)
        .collect();
    assert_eq!(strings.len(), 6);
    for (index, string) in strings.iter().enumerate() {
        let index = index as i32;
        near(string.0, ox, "string left");
        near(string.0 + string.2, ox + 4 * fret_dist + 41, "string right");
        near(
            string.1 + slw / 2,
            oy + span - string_dist * index,
            "string y",
        );
    }
    assert!(
        strings[0].1 > strings[5].1,
        "string 0 must lie below string 5"
    );

    // Four vertical frets at x = fretDist * i.
    let frets: Vec<_> = rects
        .iter()
        .filter(|rect| rect.2 == slw && rect.3 > 2 * SP)
        .collect();
    assert_eq!(frets.len(), 4);
    for (index, fret) in frets.iter().enumerate() {
        near(
            fret.0 + slw / 2,
            ox + fret_dist * (index as i32 + 1),
            "fret x",
        );
        near(fret.1, oy, "fret top");
        near(fret.1 + fret.3, oy + span, "fret bottom");
    }

    // A dot's cell centre (fretDist * (fret - 0.5), stringDist * string)
    // becomes (ox + that x, oy + L - that y).
    let dots: Vec<_> = fret_items(&page)
        .into_iter()
        .filter_map(|(geometry, _)| match geometry {
            Geometry::Ellipse {
                x,
                y,
                w,
                h,
                stroke: 0,
            } => Some((x, y, w, h)),
            _ => None,
        })
        .collect();
    assert_eq!(dots.len(), 3);
    for (string, fret, x, y, w, h) in [
        (1, 3, dots[0].0, dots[0].1, dots[0].2, dots[0].3),
        (2, 2, dots[1].0, dots[1].1, dots[1].2, dots[1].3),
        (4, 1, dots[2].0, dots[2].1, dots[2].2, dots[2].3),
    ] {
        near(w, dot, "dot width");
        near(h, dot, "dot height");
        near(
            x + dot / 2,
            ox + (fret_dist as f64 * (fret as f64 - 0.5)).round() as i32,
            "dot x",
        );
        near(y + dot / 2, oy + span - string_dist * string, "dot y");
    }

    // Circle markers sit left of the nut, centred on their string's line.
    let marker_y = -1046;
    let circles: Vec<_> = fret_items(&page)
        .into_iter()
        .filter_map(|(geometry, _)| match geometry {
            Geometry::Ellipse { x, y, w, h, stroke } if stroke > 0 => Some((x, y, w, h, stroke)),
            _ => None,
        })
        .collect();
    assert_eq!(circles.len(), 2);
    for (string, circle) in [(3, circles[0]), (5, circles[1])] {
        near(circle.0, ox + marker_y, "circle x");
        near(
            circle.1 + circle.3 / 2,
            oy + span - string_dist * string,
            "circle y",
        );
        near(circle.2, marker_size, "circle size");
        near(circle.4, 98, "circle pen");
    }

    // Cross marker on string 0: the two diagonals of its box, at the bottom.
    let crosses: Vec<_> = fret_items(&page)
        .into_iter()
        .filter_map(|(geometry, _)| match geometry {
            Geometry::Line {
                x1,
                y1,
                x2,
                y2,
                width,
                ..
            } => Some((x1, y1, x2, y2, width)),
            _ => None,
        })
        .collect();
    assert_eq!(crosses.len(), 2);
    near(crosses[0].0, ox + marker_y, "cross x1");
    near(crosses[0].1, oy + span + 287, "cross y1");
    near(crosses[0].2, ox + marker_y + marker_size, "cross x2");
    near(crosses[0].3, oy + span - 287, "cross y2");
    near(crosses[0].4, 98, "cross pen");
}

#[test]
fn horizontal_fret_number_follows_num_pos() {
    // numPos 0: no x shift before the swap, the number lands below the grid
    // (line top at y = L, baseline L + 0.9 em). numPos 1: x shifts by the
    // number's tight height + padding, the number lands above it (line
    // bottom at y = 0, baseline -0.2 em). `tlayout.cpp:2434-2456`,
    // `tdraw.cpp:1487-1498`; em 1238, ascender 0.9 em rounds to 1114,
    // descender 0.2 em to 248.
    let em = 1238;
    let num_height = 704 * em / 1000 + 15 * em / 1000;
    let padding = 287;
    let xdiff = num_height + padding;
    for num_pos in [0, 1] {
        let mut diagram = FretDiagram {
            fret_offset: 4,
            ..FretDiagram::default()
        };
        diagram.orientation = FretOrientation::Horizontal;
        let mut score = delayed_score(diagram);
        score.engraving.style.fret_num_pos = num_pos;
        let page = page(&score);
        let top = staff_tops(&page)[0];
        let segment = line_host(&page);
        let ox = segment + (1331 - 4 * 717) / 2;
        let shape_y = if num_pos == 0 { -287 } else { -287 - xdiff };
        let shape_bottom = shape_y + 5 * 717 + 574 + xdiff;
        let oy = top - (shape_bottom + SP);

        let shape = fret_items(&page)
            .into_iter()
            .find_map(|(geometry, bbox)| match geometry {
                Geometry::Box { .. } => Some(bbox),
                _ => None,
            })
            .expect("shape box");
        near(shape.0, ox - 1076, "shape left");
        near(shape.1, top - 6359, "shape top");
        near(shape.2 - shape.0, 3985, "shape width");
        near(shape.3 - shape.1, 4159 + xdiff, "shape height");
        near(shape.3, top - SP, "shape bottom");

        let (number_x, number_y) = page
            .items
            .iter()
            .find_map(|item| match (item.kind, item.geometry) {
                (
                    ItemKind::Text,
                    Geometry::Text {
                        codepoint, x, y, ..
                    },
                ) if char::from_u32(u32::from(codepoint)) == Some('5') => Some((x, y)),
                _ => None,
            })
            .expect("fret number");
        near(number_x, ox, "fret number x");
        let expected_baseline = if num_pos == 0 {
            oy + 5 * 717 + 1114
        } else {
            oy - 248
        };
        near(number_y, expected_baseline, "fret number baseline");
    }
}

#[test]
fn horizontal_fingerings_sit_right_of_the_grid() {
    let mut diagram = open_c_major();
    diagram.orientation = FretOrientation::Horizontal;
    diagram.show_fingering = true;
    diagram.fingering = vec![4, 0, 2, 0, 0, 4];
    let score = score(Some(diagram), "", 1);
    let page = page(&score);
    let top = staff_tops(&page)[0];
    let segment = line_host(&page);

    // Swapped grid: right edge -1076 + 3985 = 2909; pen left edge at
    // 2909 + 205 (`tlayout.cpp:2480-2491`). Baseline of index i:
    // i * 717 + half the digit ink height (cap 871, descent 0 -> 436).
    let em = 1238;
    let cap = 704 * em / 1000;
    let half_height = 436;
    let grid_right = 2909;
    let pen = grid_right + 205;
    let baselines = [half_height, 2 * 717 + half_height, 5 * 717 + half_height];
    // Shape: grid unioned with each digit's tight ink rect.
    let shape_left = -1076;
    let shape_top = baselines[0] - cap;
    let shape_right = pen + 527 * em / 1000;
    let shape_bottom = baselines[2];
    let ox = segment + (1331 - 4 * 717) / 2;
    let oy = top - (shape_bottom + SP);

    let shape = fret_items(&page)
        .into_iter()
        .find_map(|(geometry, bbox)| match geometry {
            Geometry::Box { .. } => Some(bbox),
            _ => None,
        })
        .expect("shape box");
    near(shape.0, ox + shape_left, "shape left with fingerings");
    near(shape.1, oy + shape_top, "shape top with fingerings");
    near(
        shape.2 - shape.0,
        shape_right - shape_left,
        "shape width with fingerings",
    );
    near(
        shape.3 - shape.1,
        shape_bottom - shape_top,
        "shape height with fingerings",
    );

    let mut digits: Vec<(char, i32, i32)> = page
        .items
        .iter()
        .filter_map(|item| match (item.kind, item.geometry) {
            (
                ItemKind::Text,
                Geometry::Text {
                    codepoint, x, y, ..
                },
            ) => char::from_u32(u32::from(codepoint))
                .filter(|c| *c == '4' || *c == '2')
                .map(|c| (c, x, y)),
            _ => None,
        })
        .collect();
    digits.sort_by_key(|(_, _, y)| *y);
    assert_eq!(digits.len(), 3, "trois doigtés attendus : {digits:?}");
    assert_eq!(digits[0].0, '4');
    assert_eq!(digits[1].0, '2');
    assert_eq!(digits[2].0, '4');
    for (digit, baseline) in digits.iter().zip(baselines) {
        near(digit.1, ox + pen, "fingering pen x");
        near(digit.2, oy + baseline, "fingering baseline");
    }
}
