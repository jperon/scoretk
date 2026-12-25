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

//! Tie placement and adjustment values hand-calculated from
//! `SlurTieLayout` (`slurtielayout.cpp:1527-1659, 1683-1748, 2105-2560`).

#![allow(dead_code, unused_imports, unused_variables)]

use scoretk_core::model::{
    Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Fraction, Measure, Note, Part,
    Score, Segment, SegmentItem, SegmentType, Staff, StemDirection, Track,
};
use scoretk_engrave::display::CurvePath;
use scoretk_engrave::{DisplayList, Engraver, Geometry, ItemKind};
use scoretk_musescore_import::{read::read_score, MsczContainer};

const SP: i32 = 1024;
const TOL: i32 = 3;

fn render_mcsx(mcsx: &str) -> DisplayList {
    let container = MsczContainer::from_bytes(mcsx.as_bytes()).expect("container");
    let score = read_score(&container).expect("score");
    Engraver::from_score(&score).expect("engrave").page(0)
}

/// A minimal 4.70 score with one 4/4 measure. `first` and `second` are the
/// two chords; a tie is encoded by the caller.
fn mscx(first: &str, second: &str, style: &str) -> String {
    format!(
        r#"<museScore version="4.70"><Score><Division>480</Division>
        <Style><musicalSymbolFont>Leland</musicalSymbolFont>{style}</Style>
        <Part id="1"><Staff id="1"><StaffType group="pitched"><name>stdNormal</name></StaffType></Staff>
        <trackName>Flute</trackName><Instrument id="flute"><longName>Flute</longName><shortName>Fl.</shortName><trackName>Flute</trackName><instrumentId>wind.flutes.flute</instrumentId><Channel><program value="73"/></Channel></Instrument></Part>
        <Staff id="1"><Measure><voice>
        <KeySig><concertKey>0</concertKey></KeySig><TimeSig><sigN>4</sigN><sigD>4</sigD></TimeSig>
        {first}{second}
        </voice></Measure></Staff></Score></museScore>"#
    )
}

fn chords(
    notes: &[(u8, i8)],
    duration: &str,
    dots: bool,
    stem: &str,
    tie_up: Option<&str>,
) -> String {
    let mut start = format!("<Chord><durationType>{duration}</durationType>");
    let mut end = format!("<Chord><durationType>{duration}</durationType>");
    if dots {
        start.push_str("<dots>1</dots>");
        end.push_str("<dots>1</dots>");
    }
    start.push_str(&format!("<StemDirection>{stem}</StemDirection>"));
    end.push_str(&format!("<StemDirection>{stem}</StemDirection>"));
    let fraction = match duration {
        "half" => "1/2",
        "quarter" => "1/4",
        _ => "1/1",
    };
    for &(pitch, tpc) in notes {
        start.push_str(&format!(
            "<Note><Spanner type=\"Tie\"><Tie>{}</Tie><next><location><fractions>{fraction}</fractions></location></next></Spanner><pitch>{pitch}</pitch><tpc>{tpc}</tpc></Note>",
            tie_up.map_or(String::new(), |up| format!("<up>{up}</up>"))
        ));
        end.push_str(&format!(
            "<Note><Spanner type=\"Tie\"><prev><location><fractions>-{fraction}</fractions></location></prev></Spanner><pitch>{pitch}</pitch><tpc>{tpc}</tpc></Note>"
        ));
    }
    start.push_str("</Chord>");
    end.push_str("</Chord>");
    format!("{start}{end}")
}

fn tie_paths(list: &DisplayList) -> Vec<CurvePath> {
    list.items
        .iter()
        .filter_map(|item| match item.geometry {
            Geometry::Curve(path) if item.kind == ItemKind::Tie => Some(path),
            _ => None,
        })
        .collect()
}

fn noteheads(list: &DisplayList) -> Vec<(i32, i32, i32, i32)> {
    list.items
        .iter()
        .filter(|item| item.kind == ItemKind::Notehead)
        .filter_map(|item| item.bbox(list))
        .collect()
}

/// Vertical centre of a Leland notehead (bbox top is 132 font units = 541
/// fixed units above the note line, `noteheadBlack`/`noteheadHalf` bbox).
fn head_center_y(head: (i32, i32, i32, i32)) -> i32 {
    head.1 + 541
}

/// `SlurTieLayout::computeBezier` (`slurtielayout.cpp:2638-2720`) returns the
/// centre control points; the outline's first/second controls are offset by
/// the mid thickness (0.16 sp = 164 for the 4.7.4 tie widths).
fn control_delta(path: CurvePath) -> (i32, i32) {
    let c1 = (path.c1.1 + path.back1.1) / 2 - (path.start.1 + path.end.1) / 2;
    let c2 = (path.c2.1 + path.back2.1) / 2 - (path.start.1 + path.end.1) / 2;
    (c1, c2)
}

fn assert_near(actual: i32, expected: i32, what: &str) {
    assert!(
        (actual - expected).abs() <= TOL,
        "{what}: {actual} vs {expected} (tolerance {TOL})"
    );
}

#[test]
fn a_single_outside_tie_starts_and_ends_at_the_optical_centre() {
    // Leland noteheadBlack cut-out anchors: up = (cutOutNW 0.272, cutOutNE
    // 1.184) -> centre 0.728 sp; down = (SW 0.156, SE 1.072) -> 0.614 sp.
    // Outside placement adds ±0.1 sp and noteHeight/2 + 0.2 sp vertically
    // (`computeDefaultStartOrEndPoint`, `:1683-1729`).
    // B4 (pitch 71, tpc 19) is the middle line; stem down makes the tie up.
    let up = render_mcsx(&mscx(
        "<Chord><durationType>half</durationType><StemDirection>down</StemDirection><Note><Spanner type=\"Tie\"><Tie/><next><location><fractions>1/2</fractions></location></next></Spanner><pitch>71</pitch><tpc>19</tpc></Note></Chord>",
        "<Chord><durationType>half</durationType><StemDirection>down</StemDirection><Note><Spanner type=\"Tie\"><prev><location><fractions>-1/2</fractions></location></prev></Spanner><pitch>71</pitch><tpc>19</tpc></Note></Chord>",
        "",
    ));
    let ties = tie_paths(&up);
    assert_eq!(ties.len(), 1);
    let path = ties[0];
    let heads = noteheads(&up);
    let (first, second) = (heads[0], heads[1]);
    let centre = head_center_y(first);
    assert_near(
        path.start.0 - first.0,
        ((0.728 + 0.1) * f64::from(SP)).round() as i32,
        "start x",
    );
    assert_near(
        path.end.0 - second.0,
        ((0.728 - 0.1) * f64::from(SP)).round() as i32,
        "end x",
    );
    assert_near(
        path.start.1 - centre,
        -((0.53 + 0.2) * f64::from(SP)).round() as i32,
        "start y",
    );
    assert_near(
        path.end.1 - centre,
        -((0.53 + 0.2) * f64::from(SP)).round() as i32,
        "end y",
    );

    let down = render_mcsx(&mscx(
        "<Chord><durationType>half</durationType><StemDirection>up</StemDirection><Note><Spanner type=\"Tie\"><Tie/><next><location><fractions>1/2</fractions></location></next></Spanner><pitch>71</pitch><tpc>19</tpc></Note></Chord>",
        "<Chord><durationType>half</durationType><StemDirection>up</StemDirection><Note><Spanner type=\"Tie\"><prev><location><fractions>-1/2</fractions></location></prev></Spanner><pitch>71</pitch><tpc>19</tpc></Note></Chord>",
        "",
    ));
    let path = tie_paths(&down)[0];
    let heads = noteheads(&down);
    let centre = head_center_y(heads[0]);
    assert_near(
        path.start.0 - heads[0].0,
        ((0.614 + 0.1) * f64::from(SP)).round() as i32,
        "down start x",
    );
    assert_near(
        path.end.0 - heads[1].0,
        ((0.614 - 0.1) * f64::from(SP)).round() as i32,
        "down end x",
    );
    assert_near(
        path.start.1 - centre,
        ((0.53 + 0.2) * f64::from(SP)).round() as i32,
        "down start y",
    );
}

#[test]
fn style_inside_uses_the_head_edges_and_the_small_vertical_offset() {
    // `tiePlacementSingleNote` = INSIDE (`calculateIsInside`, `:3126-3153`):
    // baseX is the head width for the start and 0 for the end, baseY is 0,
    // visualInset is 0.2 sp and yOffset is 0.2 sp (`:1683-1729`).
    let list = render_mcsx(&mscx(
        "<Chord><durationType>half</durationType><StemDirection>down</StemDirection><Note><Spanner type=\"Tie\"><Tie/><next><location><fractions>1/2</fractions></location></next></Spanner><pitch>71</pitch><tpc>19</tpc></Note></Chord>",
        "<Chord><durationType>half</durationType><StemDirection>down</StemDirection><Note><Spanner type=\"Tie\"><prev><location><fractions>-1/2</fractions></location></prev></Spanner><pitch>71</pitch><tpc>19</tpc></Note></Chord>",
        "<tiePlacementSingleNote>inside</tiePlacementSingleNote>",
    ));
    let path = tie_paths(&list)[0];
    let heads = noteheads(&list);
    let centre = head_center_y(heads[0]);
    let width = 1331; // 1.3 sp, Leland noteheadBlack bbox width 325 units
    assert_near(path.start.0 - heads[0].0, width + 204, "inside start x");
    assert_near(path.end.0 - heads[1].0, -204, "inside end x");
    assert_near(path.start.1 - centre, -204, "inside start y");
    assert_near(path.end.1 - centre, -204, "inside end y");
}

#[test]
fn the_tie_placement_property_overrides_the_style() {
    // `calculateIsInside` (`slurtielayout.cpp:3128-3131`): a non-AUTO
    // `Pid::TIE_PLACEMENT` on the `<Tie>` wins over the style key. The
    // reader keeps `<Tie><tiePlacement>inside</tiePlacement></Tie>`
    // (`rw/read410/tread.cpp:4247`, `rw/read460/tread.cpp:4312`).
    let list = render_mcsx(&mscx(
        "<Chord><durationType>half</durationType><StemDirection>down</StemDirection><Note><Spanner type=\"Tie\"><Tie><tiePlacement>inside</tiePlacement></Tie><next><location><fractions>1/2</fractions></location></next></Spanner><pitch>71</pitch><tpc>19</tpc></Note></Chord>",
        "<Chord><durationType>half</durationType><StemDirection>down</StemDirection><Note><Spanner type=\"Tie\"><prev><location><fractions>-1/2</fractions></location></prev></Spanner><pitch>71</pitch><tpc>19</tpc></Note></Chord>",
        "",
    ));
    let path = tie_paths(&list)[0];
    let heads = noteheads(&list);
    let centre = head_center_y(heads[0]);
    assert_near(
        path.start.0 - heads[0].0,
        1331 + 204,
        "property inside start",
    );
    assert_near(path.end.0 - heads[1].0, -204, "property inside end");
    assert_near(path.start.1 - centre, -204, "property inside y");
}

#[test]
fn a_dotted_note_keeps_its_outside_tie_on_the_optical_centre() {
    // The dots are outside the tie's height band and the single note is the
    // outer tie of its chord, so `adjustX` returns before the shape
    // (`slurtielayout.cpp:2229-2236`); `clearAllDots` (`:2203-2217`) only
    // applies to the start of a non-outer chord tie.
    let list = render_mcsx(
        r#"<museScore version="4.70"><Score><Division>480</Division>
        <Style><musicalSymbolFont>Leland</musicalSymbolFont></Style>
        <Part id="1"><Staff id="1"><StaffType group="pitched"><name>stdNormal</name></StaffType></Staff>
        <trackName>Flute</trackName><Instrument id="flute"><longName>Flute</longName><shortName>Fl.</shortName><trackName>Flute</trackName><instrumentId>wind.flutes.flute</instrumentId><Channel><program value="73"/></Channel></Instrument></Part>
        <Staff id="1"><Measure><voice>
        <KeySig><concertKey>0</concertKey></KeySig><TimeSig><sigN>4</sigN><sigD>4</sigD></TimeSig>
        <Chord><durationType>half</durationType><dots>1</dots><StemDirection>down</StemDirection>
        <Note><Spanner type="Tie"><Tie/><next><location><fractions>3/4</fractions></location></next></Spanner><pitch>71</pitch><tpc>19</tpc></Note></Chord>
        <Chord><durationType>quarter</durationType><StemDirection>down</StemDirection>
        <Note><Spanner type="Tie"><prev><location><fractions>-3/4</fractions></location></prev></Spanner><pitch>71</pitch><tpc>19</tpc></Note></Chord>
        <Rest><durationType>quarter</durationType></Rest>
        </voice></Measure></Staff></Score></museScore>"#,
    );
    assert!(list.items.iter().any(|item| item.kind == ItemKind::Dot));
    let path = tie_paths(&list)[0];
    let heads = noteheads(&list);
    let centre = head_center_y(heads[0]);
    assert_near(path.start.0 - heads[0].0, 847, "dotted start x");
    assert_near(path.end.0 - heads[1].0, 643, "dotted end x");
    assert_near(path.start.1 - centre, -746, "dotted start y");
}

fn two_system_tie() -> Score {
    let mut score = Score::new();
    score.engraving.style = scoretk_core::model::StyleSettings::for_version(4);
    let part = score.add_part(Part::new("S", "S"));
    score.add_staff_with(part, Staff::new(part));
    let track = Track::from_raw(0);
    let first = score.add_note(Note::new(71, 19));
    let second = score.add_note(Note::new(71, 19));
    for (index, note) in [first, second].into_iter().enumerate() {
        let start = Fraction::new(index as i64, 1);
        let mut measure = Measure::new(index, start, Fraction::new(1, 1));
        if index == 0 {
            measure.line_break = true;
            let mut clef = Segment::new(SegmentType::HeaderClef, start, 1);
            clef.set_element(track, SegmentItem::Clef(Clef::new(ClefType::G)));
            measure.add_segment(clef);
        }
        let mut chord = Chord::default();
        chord.engraving.stem = StemDirection::Down;
        chord.notes.push(note);
        let mut cr = ChordRest::chord(Duration::whole());
        cr.kind = ChordRestKind::Chord(chord);
        let mut segment = Segment::new(SegmentType::ChordRest, start, 1);
        segment.set_element(track, SegmentItem::ChordRest(cr));
        measure.add_segment(segment);
        score.add_measure(measure);
    }
    let start = &mut score.notes[first.index()];
    start.tie_forward = Some(second);
    start.tie_forward_visible = true;
    score.notes[second.index()].tie_back = Some(first);
    score
}

#[test]
fn a_tie_across_a_system_break_keeps_the_outside_height_on_both_systems() {
    // `layoutTieFor` sets the BEGIN segment end at `endingXForOpenEndedLines`
    // with the start height, and `layoutTieBack` starts the END segment at
    // `firstNoteRestSegmentX(true)` with the end height
    // (`slurtielayout.cpp:1527-1659`). Both halves keep the outside offset
    // of 0.73 sp; the second half starts to the right of the header clef.
    let list = Engraver::from_score(&two_system_tie())
        .expect("engrave")
        .page(0);
    let mut ties: Vec<(usize, CurvePath)> = list
        .items
        .iter()
        .filter_map(|item| match item.geometry {
            Geometry::Curve(path) if item.kind == ItemKind::Tie => {
                Some((item.source.system_index().expect("system"), path))
            }
            _ => None,
        })
        .collect();
    ties.sort_by_key(|(system, _)| *system);
    assert_eq!(ties.len(), 2);
    assert_eq!(ties[0].0, 0);
    assert_eq!(ties[1].0, 1);
    for (system, path) in &ties {
        let top = list
            .items
            .iter()
            .filter(|item| item.kind == ItemKind::StaffLine)
            .filter(|item| item.source.system_index() == Some(*system))
            .filter_map(|item| item.bbox(&list))
            .map(|(_, y, _, bottom)| y + (bottom - y) / 2)
            .min()
            .expect("staff line");
        // B4 middle line = top + 4 * HALF_SP; the whole notehead is 1.08 sp
        // high (`noteheadWhole` bbox), so the outside up offset is
        // 0.54 + 0.2 = 0.74 sp = 758 fixed.
        assert_near(path.start.1, top + 4 * (SP / 2) - 758, "break start y");
        assert_near(path.end.1, top + 4 * (SP / 2) - 758, "break end y");
    }
    assert!(ties[0].1.end.0 > ties[0].1.start.0);
    assert!(ties[1].1.end.0 > ties[1].1.start.0);
}
