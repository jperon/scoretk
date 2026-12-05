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

//! A `<breath-mark>` must be engraved as its SMuFL symbol after the note it
//! follows. // Port of `TLayout::layoutBreath`
//! (`rendering/score/tlayout.cpp:1475-1503`): above the staff the origin is
//! -0.5 sp, and x is `-bbox.right()` so the symbol's right edge sits on the
//! breath segment. `Breath::BREATH_LIST` (`dom/breath.cpp:33-44`) maps the
//! comma to `breathMarkComma`.

use scoretk_core::model::{
    Breath, BreathType, Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Fraction,
    Measure, Note, Part, Placement, Segment, SegmentItem, SegmentType, Staff, TimeSig, Track,
};
use scoretk_engrave::{Engraver, Geometry, ItemKind, PageSpec};

fn score_with_breath() -> scoretk_core::model::Score {
    let mut score = scoretk_core::model::Score::new();
    let part = score.add_part(Part::new("Part", "P."));
    score.add_staff_with(part, Staff::new(part));
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 2));
    let track = Track::from_raw(0);
    let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
    clef.set_element(track, SegmentItem::Clef(Clef::new(ClefType::G)));
    measure.add_segment(clef);
    let mut time = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
    time.set_element(track, SegmentItem::TimeSig(TimeSig::new(2, 4)));
    measure.add_segment(time);
    let note = score.add_note(Note::new(67, 14));
    let mut chord = Chord::default();
    chord.notes.push(note);
    let mut rest = ChordRest::chord(Duration::quarter());
    rest.kind = ChordRestKind::Chord(chord);
    let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
    segment.set_element(track, SegmentItem::ChordRest(rest));
    measure.add_segment(segment);
    let mut breath = Segment::new(SegmentType::Breath, Fraction::new(1, 4), 1);
    breath.set_element(
        track,
        SegmentItem::Breath(Breath {
            kind: BreathType::Comma,
            placement: Placement::Above,
            pause_ms: None,
        }),
    );
    measure.add_segment(breath);
    let mut rest = Segment::new(SegmentType::ChordRest, Fraction::new(1, 4), 1);
    rest.set_element(
        track,
        SegmentItem::ChordRest(ChordRest::rest(Duration::quarter())),
    );
    measure.add_segment(rest);
    score.add_measure(measure);
    score
}

#[test]
fn a_breath_mark_is_a_comma_glyph_after_its_note() {
    let score = score_with_breath();
    let page = Engraver::new(&score, PageSpec::default())
        .expect("engrave")
        .page(0);
    let breaths: Vec<_> = page
        .items
        .iter()
        .filter(|item| item.kind.as_str() == "Breath")
        .collect();
    assert!(
        !breaths.is_empty(),
        "a <breath-mark> must be engraved, no Breath item in the SVG classes"
    );
    let comma = breaths
        .iter()
        .find(|item| page.glyph_name(item) == Some("breathMarkComma"))
        .expect("breathMarkComma glyph");
    let (_, y0, _, y1) = comma.bbox(&page).expect("breath box");
    let staff_top = page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::StaffLine)
        .filter_map(|item| match item.geometry {
            Geometry::Rect { y, .. } => Some(y),
            _ => None,
        })
        .min()
        .expect("staff lines");
    assert!(
        y1 < staff_top,
        "an above-staff breath must clear the staff: bottom={y1}, staff={staff_top}"
    );
    let note_right = page
        .items
        .iter()
        .find(|item| item.kind == ItemKind::Notehead)
        .and_then(|item| item.bbox(&page))
        .expect("notehead")
        .2;
    let (breath_left, _, breath_right, _) = comma.bbox(&page).expect("breath box");
    assert!(
        breath_left >= note_right,
        "the breath must follow the note it separates: breath left={breath_left}, note right={note_right}"
    );
    assert!(breath_right - breath_left > 0, "the glyph must have ink");
    let _ = y0;
}
