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

//! No page option coming from a host may panic the engraver: a page narrower
//! than its margins, a zero or huge dimension, a zero, huge or non-finite zoom.

use scoretk_core::model::{
    Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Fraction, Measure, Note, Part,
    Score, Segment, SegmentItem, SegmentType, Staff, Track,
};
use scoretk_engrave::options::PageUnits;
use scoretk_engrave::{EngraveOptions, Engraver, PageSpec, SP};

/// Twelve one-note measures of two parts (vertical spread runs) with a long
/// instrument name, so that the system indent is wider than a tiny page.
fn score() -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Instrument with a long name", "Instr."));
    let staff = score.add_staff_with(part, Staff::new(part));
    let second = score.add_part(Part::new("Second", "S."));
    let lower = score.add_staff_with(second, Staff::new(second));
    for index in 0..12 {
        let mut measure = Measure::new(index, Fraction::ZERO, Fraction::ONE);
        if index == 0 {
            let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
            clef.set_element(
                Track::new(staff, 0),
                SegmentItem::Clef(Clef::new(ClefType::G)),
            );
            measure.add_segment(clef);
        }
        let note = score.add_note(Note::new(67, 14));
        let mut chord = Chord::default();
        chord.notes.push(note);
        let mut rest = ChordRest::chord(Duration::whole());
        rest.kind = ChordRestKind::Chord(chord);
        let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
        segment.set_element(Track::new(staff, 0), SegmentItem::ChordRest(rest));
        measure.add_segment(segment);
        let note = score.add_note(Note::new(60, 14));
        let mut chord = Chord::default();
        chord.notes.push(note);
        let mut rest = ChordRest::chord(Duration::whole());
        rest.kind = ChordRestKind::Chord(chord);
        let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 2);
        segment.set_element(Track::new(lower, 0), SegmentItem::ChordRest(rest));
        measure.add_segment(segment);
        score.add_measure(measure);
    }
    score
}

fn engrave(score: &Score, options: &EngraveOptions) {
    let engraver = Engraver::from_score_with_options(score, options)
        .unwrap_or_else(|error| panic!("{options:?}: {error:?}"));
    assert!(engraver.spec().printable_width > 0, "{options:?}");
    for page in 0..engraver.page_count() {
        engraver.page(page);
    }
}

#[test]
fn a_narrow_zoomed_page_width_alone_does_not_panic() {
    let options = EngraveOptions {
        page_width_px: Some(800),
        scale: 2.0,
        ..EngraveOptions::default()
    };
    let score = score();
    engrave(&score, &options);
    let spec = PageSpec::from_score_with_options(&score, &options);
    assert!(spec.printable_width >= SP);
}

#[test]
fn no_host_page_option_panics() {
    let score = score();
    let sizes = [
        None,
        Some(0),
        Some(1),
        Some(40),
        Some(800),
        Some(1 << 20),
        Some(u32::MAX),
    ];
    let scales = [
        0.0,
        -1.0,
        1e-12,
        0.01,
        1.0,
        2.0,
        20.0,
        1e9,
        f64::MAX,
        f64::INFINITY,
        f64::NAN,
    ];
    for page_units in [PageUnits::Score, PageUnits::Screen, PageUnits::Verovio] {
        for page_width_px in sizes {
            for page_height_px in sizes {
                for scale in scales {
                    engrave(
                        &score,
                        &EngraveOptions {
                            page_width_px,
                            page_height_px,
                            page_units,
                            scale,
                            ..EngraveOptions::default()
                        },
                    );
                }
            }
        }
    }
}

#[test]
fn a_single_pixel_dimension_converts_like_the_two_dimension_page() {
    let score = score();
    let print = PageSpec::from_score(&score);
    let full_width = print.printable_width + 2 * print.margin_left;
    // (units, pixels per staff space at zoom 1)
    for (page_units, unit_px) in [(PageUnits::Score, 14.0), (PageUnits::Verovio, 7.2)] {
        for zoom in [1.0, 2.0] {
            let spec = |page_width_px, page_height_px| {
                PageSpec::from_score_with_options(
                    &score,
                    &EngraveOptions {
                        page_width_px,
                        page_height_px,
                        page_units,
                        scale: zoom,
                        ..EngraveOptions::default()
                    },
                )
            };
            let sp = |px: f64| (px * f64::from(SP) / (unit_px * zoom)).round() as i32;
            let zoomed = |fixed: i32| (f64::from(fixed) / zoom) as i32;
            let wide = spec(Some(1400), None);
            assert_eq!(wide.printable_width + 2 * wide.margin_left, sp(1400.0));
            assert_eq!(wide.page_height, zoomed(print.page_height));
            let tall = spec(None, Some(560));
            assert_eq!(tall.page_height, sp(560.0));
            assert_eq!(
                tall.printable_width + 2 * tall.margin_left,
                zoomed(full_width)
            );
        }
    }
}
