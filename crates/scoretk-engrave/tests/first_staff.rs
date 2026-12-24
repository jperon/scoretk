// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// This file is original: tests of the first system's top position on page 0.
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

//! First system of page 0 (`pagelayout.cpp:186-203`): a frameless print page
//! clears `max(staffUpperBorder, minTop [+ header extension + padding])`, the
//! same rule as every following page. Screen geometries and the horizontal
//! mode keep the client-contract top; a title frame keeps its own distance.

use scoretk_core::model::{
    Chord, ChordRest, ChordRestKind, Clef, ClefType, Credit, CreditStyle, Duration, Fraction,
    Measure, Note, Part, RichText, Score, Segment, SegmentItem, SegmentType, Staff, Track,
};
use scoretk_engrave::display::{Geometry, ItemKind};
use scoretk_engrave::{EngraveOptions, Engraver, PageSpec, SP};
use scoretk_musescore_import::{read::read_score, MsczContainer};

fn witness(bytes: &[u8]) -> Score {
    let container = MsczContainer::from_bytes(bytes).expect("container");
    read_score(&container).expect("read witness")
}

/// Centre y of the highest staff line of `page`, in fixed staff spaces.
fn first_staff_y(engraver: &Engraver, page: usize) -> i32 {
    engraver
        .page(page)
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::StaffLine)
        .filter_map(|item| match item.geometry {
            Geometry::Rect { y, h, .. } => Some(y + h / 2),
            _ => None,
        })
        .min()
        .expect("staff lines")
}

fn assert_sp(actual: i32, expected: f64, label: &str) {
    let value = f64::from(actual) / f64::from(SP);
    assert!(
        (value - expected).abs() <= 0.1,
        "{label}: first staff line at {value:.3} sp, reference {expected:.3} sp"
    );
}

#[test]
fn frameless_first_system_clears_staff_upper_border() {
    // The three reference witnesses share 10 mm / 15 mm top margins and
    // `staffUpperBorder` 7 sp (`styledef.cpp:48,66`); their first staff line
    // sits at 12.67 sp (legacy 3.x) or 15.57 sp (4.x default spatium).
    let timesig = witness(include_bytes!("../../../tests/corpus/v3/timesig-05.mscx"));
    let engraver = Engraver::from_score(&timesig).expect("engrave timesig-05");
    assert_sp(first_staff_y(&engraver, 0), 12.67, "timesig-05");

    let barlinedelete = witness(include_bytes!(
        "../../../tests/corpus/v3/barlinedelete.mscx"
    ));
    let engraver = Engraver::from_score(&barlinedelete).expect("engrave barlinedelete");
    assert_sp(first_staff_y(&engraver, 0), 12.67, "barlinedelete");

    let expression = witness(include_bytes!("../../../tests/corpus/v4/expression-1.mscx"));
    let engraver = Engraver::from_score(&expression).expect("engrave expression-1");
    assert_sp(first_staff_y(&engraver, 0), 15.57, "expression-1");
}

#[test]
fn screen_geometry_keeps_its_own_first_system_top() {
    // A screen page has no `staffUpperBorder` and keeps the historical
    // `margin_top + minTop` top (`screen.rs::for_staff_px`).
    let score = witness(include_bytes!("../../../tests/corpus/v3/timesig-05.mscx"));
    let spec = PageSpec::for_screen_with_score(600, 800, &score);
    let engraver = Engraver::new(&score, spec).expect("engrave screen");
    let min_top = engraver.systems()[0].min_top;
    let expected = engraver.spec().margin_top + min_top;
    let actual = first_staff_y(&engraver, 0);
    assert!(
        (actual - expected).abs() <= 1,
        "screen first staff {actual} vs margin+minTop {expected}"
    );
}

#[test]
fn one_system_per_page_keeps_the_horizontal_mode_top() {
    // Horizontal mode (`one_system_per_page`, cantus `systemMaxPerPage: 1`)
    // resets page 0 to the historical `margin_top + max(title_frame, minTop)`.
    let score = witness(include_bytes!("../../../tests/corpus/v3/timesig-05.mscx"));
    let options = EngraveOptions {
        one_system_per_page: true,
        ..EngraveOptions::default()
    };
    let engraver = Engraver::from_score_with_options(&score, &options).expect("engrave horizontal");
    let spec = engraver.spec();
    let min_top = engraver.systems()[0].min_top;
    let expected = spec.margin_top + spec.title_frame_height.max(min_top);
    let actual = first_staff_y(&engraver, 0);
    assert!(
        (actual - expected).abs() <= 1,
        "horizontal-mode first staff {actual} vs {expected}"
    );
    // The print rule would have added `staffUpperBorder` here.
    let print = Engraver::from_score(&score).expect("engrave print");
    assert!(first_staff_y(&print, 0) > actual);
    assert_eq!(
        first_staff_y(&print, 0),
        print.spec().margin_top + print.spec().staff_upper_border
    );
}

#[test]
fn header_extra_is_not_counted_twice_with_the_staff_border() {
    // `pagelayout.cpp:199-201`: `top = minTop + headerExtension + padding`,
    // then `max(staffUpperBorder, top)`. A small header (6 pt, no y offset)
    // must leave the 7 sp staff upper border untouched.
    let mut score = witness(include_bytes!("../../../tests/corpus/v3/timesig-05.mscx"));
    let style = &mut score.engraving.style;
    style.show_header = true;
    style.header_first_page = true;
    style.header_odd_even = false;
    style.odd_header_c = "$P".to_owned();
    style.header_font_size = 6.0;
    style.header_offset_y_mm = 0.0;
    let options = EngraveOptions {
        header_footer: true,
        ..EngraveOptions::default()
    };
    let engraver = Engraver::from_score_with_options(&score, &options).expect("engrave header");
    let spec = engraver.spec();
    let expected = spec.margin_top + spec.staff_upper_border;
    let actual = first_staff_y(&engraver, 0);
    assert_eq!(actual, expected, "header_extra must not be added on top");
}

fn minimal_score() -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("V", "V."));
    let staff = score.add_staff_with(part, Staff::new(part));
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::ONE);
    let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
    clef.set_element(
        Track::new(staff, 0),
        SegmentItem::Clef(Clef::new(ClefType::G)),
    );
    measure.add_segment(clef);
    let note = score.add_note(Note::new(67, 14));
    let mut chord = Chord::default();
    chord.notes.push(note);
    let mut rest = ChordRest::chord(Duration::whole());
    rest.kind = ChordRestKind::Chord(chord);
    let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
    segment.set_element(Track::new(staff, 0), SegmentItem::ChordRest(rest));
    measure.add_segment(segment);
    score.add_measure(measure);
    score
}

#[test]
fn a_title_frame_keeps_its_stored_first_system_distance() {
    let mut score = minimal_score();
    let mut credit = Credit::new(RichText::new("Title"), CreditStyle::Title);
    credit.page = 1;
    credit.vbox_height = 10.0;
    score.add_credit(credit);
    let engraver = Engraver::from_score(&score).expect("engrave framed");
    let spec = engraver.spec();
    assert!(spec.title_frame_height > 0);
    let expected = spec.margin_top + spec.title_frame_height;
    assert_eq!(first_staff_y(&engraver, 0), expected);
}
