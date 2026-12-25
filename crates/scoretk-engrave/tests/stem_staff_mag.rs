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

//! A staff's magnitude scales every ink item around its own top line, while
//! the system's horizontal segment grid stays shared by all staves. The
//! *offsets* of a chord's own items from its notehead (stem, flag, dot,
//! accidental) must therefore scale with the notehead outline, otherwise a
//! reduced staff draws its stems away from their heads. MuseScore's
//! `Staff::staffMag` (`staff.cpp:977-1004`) changes the spatium of the whole
//! staff and `Chord::layoutStem` (`chordlayout.cpp`) works in that spatium.

use scoretk_core::model::{
    tpc, Accidental, AccidentalType, BeamMode, Chord, ChordRest, Clef, ClefType, Duration,
    DurationType, Fraction, Measure, Note, Part, Score, Segment, SegmentItem, SegmentType, Staff,
    StemDirection, TimeSig, Track,
};
use scoretk_engrave::{DisplayList, EngraveOptions, Geometry, ItemKind, SourceRef};

fn score() -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Voice", "V."));
    score.add_staff_with(part, Staff::new(part));
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(4, 1));
    let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
    clef.set_element(
        Track::from_raw(0),
        SegmentItem::Clef(Clef::new(ClefType::G)),
    );
    measure.add_segment(clef);
    let mut time = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
    time.set_element(Track::from_raw(0), SegmentItem::TimeSig(TimeSig::new(4, 4)));
    measure.add_segment(time);

    let mut tick = Fraction::ZERO;
    // Quarter, beamed eighth, beamed eighth, dotted quarter (with a sharp).
    for (index, (duration, beam)) in [
        (Duration::quarter(), None),
        (
            Duration::with_dots(DurationType::Eighth, 0),
            Some(BeamMode::Begin),
        ),
        (
            Duration::with_dots(DurationType::Eighth, 0),
            Some(BeamMode::Mid),
        ),
        (Duration::with_dots(DurationType::Quarter, 1), None),
    ]
    .into_iter()
    .enumerate()
    {
        let mut note = Note::new(67 + index as u8, tpc::G);
        if index == 3 {
            note.accidental = Some(Accidental::new(AccidentalType::Sharp));
        }
        let note_id = score.add_note(note);
        let mut chord = Chord::default();
        chord.notes.push(note_id);
        let mut rest = ChordRest::chord(duration);
        rest.kind = scoretk_core::model::ChordRestKind::Chord(chord);
        if let Some(mode) = beam {
            rest.engraving.beam_mode = mode;
            rest.engraving.beam_start = mode == BeamMode::Begin;
            rest.engraving.beam_direction = Some(StemDirection::Up);
        }
        let mut segment = Segment::new(SegmentType::ChordRest, tick, 1);
        segment.set_element(Track::from_raw(0), SegmentItem::ChordRest(rest));
        measure.add_segment(segment);
        tick += duration.ticks();
    }
    let mut rest = Segment::new(SegmentType::ChordRest, tick, 1);
    rest.set_element(
        Track::from_raw(0),
        SegmentItem::ChordRest(ChordRest::rest(Duration::with_dots(
            DurationType::Eighth,
            0,
        ))),
    );
    measure.add_segment(rest);
    score.add_measure(measure);
    score
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Offsets {
    head_left: i32,
    head_right: i32,
    stem_x: i32,
    stem_w: i32,
    stem_h: i32,
    flag_x: Option<i32>,
    dot_x: Option<i32>,
    accidental_right: Option<i32>,
}

impl Offsets {
    /// Horizontal offsets from the head's left edge, in 1/1024 sp. Only
    /// distances local to the chord are compared: the segment x itself is
    /// shared by every staff of the system and does not scale.
    fn local(&self) -> Vec<(&'static str, i32)> {
        let mut out = vec![
            ("head width", self.head_right - self.head_left),
            ("stem", self.stem_x - self.head_left),
            ("stem width", self.stem_w),
        ];
        if let Some(x) = self.flag_x {
            out.push(("flag", x - self.head_left));
        }
        if let Some(x) = self.dot_x {
            out.push(("dot", x - self.head_left));
        }
        if let Some(x) = self.accidental_right {
            out.push(("accidental", x - self.head_left));
        }
        out
    }
}

fn render(percent: i32) -> DisplayList {
    let options = EngraveOptions {
        part_mag_percent: vec![(0, percent)],
        ..EngraveOptions::default()
    };
    scoretk_engrave::Engraver::new_with_options(
        &score(),
        scoretk_engrave::PageSpec::default(),
        &options,
    )
    .expect("engraving")
    .page(0)
}

fn rest_width(page: &DisplayList) -> i32 {
    let rest = page
        .items
        .iter()
        .find(|item| item.kind == ItemKind::Rest)
        .expect("an eighth rest");
    let (x0, _, x1, _) = rest.bbox(page).expect("a rest outline");
    x1 - x0
}

fn note_offsets(page: &DisplayList) -> Vec<Offsets> {
    let mut out: Vec<(SourceRef, Offsets)> = Vec::new();
    for item in &page.items {
        if !matches!(
            item.kind,
            ItemKind::Notehead
                | ItemKind::Stem
                | ItemKind::Flag
                | ItemKind::Dot
                | ItemKind::Accidental
        ) || !item.source.has_note()
        {
            continue;
        }
        let entry = if let Some(entry) = out.iter_mut().find(|(source, _)| *source == item.source) {
            entry
        } else {
            out.push((item.source, Offsets::default()));
            out.last_mut().unwrap()
        };
        match item.geometry {
            Geometry::Path { x, .. } | Geometry::Glyph { x, .. } => {
                let (x0, _, x1, _) = item.bbox(page).expect("a note-level glyph");
                if item.kind == ItemKind::Notehead {
                    entry.1.head_left = x0;
                    entry.1.head_right = x1;
                } else if item.kind == ItemKind::Flag {
                    entry.1.flag_x = Some(x);
                } else if item.kind == ItemKind::Dot {
                    entry.1.dot_x = Some(x0);
                } else if item.kind == ItemKind::Accidental {
                    entry.1.accidental_right = Some(x1);
                }
            }
            Geometry::Rect { x, w, h, .. } if item.kind == ItemKind::Stem => {
                entry.1.stem_x = x;
                entry.1.stem_w = w;
                entry.1.stem_h = h;
            }
            _ => {}
        }
    }
    out.sort_by_key(|(source, _)| source.xml_id(&page.sources));
    out.into_iter().map(|(_, offsets)| offsets).collect()
}

#[test]
fn a_reduced_staff_keeps_stems_flags_dots_and_accidentals_on_their_heads() {
    let full_page = render(100);
    let full = note_offsets(&full_page);
    let full_rest = rest_width(&full_page);
    assert_eq!(full.len(), 4, "four notes with stems");
    for percent in [60, 80] {
        let page = render(percent);
        let mag = EngraveOptions::mag_fixed(percent);
        assert!(
            (rest_width(&page) - full_rest * mag / 1024).abs() <= 2,
            "{percent} %: the rest outline must shrink with the staff"
        );
        let small = note_offsets(&page);
        assert_eq!(small.len(), full.len(), "same notes at {percent} %");
        for (index, (reference, actual)) in full.iter().zip(&small).enumerate() {
            for (what, expected_full) in reference.local() {
                let expected = expected_full * mag / 1024;
                let got = actual
                    .local()
                    .into_iter()
                    .find(|(name, _)| *name == what)
                    .map(|(_, value)| value)
                    .expect("the same local offset");
                assert!(
                    (got - expected).abs() <= 4,
                    "note {index}, {percent} %, {what}: got {got}, expected {expected} \
                     (full {expected_full} × {mag}/1024)"
                );
            }
        }
        // Stems, beams and flags shrink vertically with the noteheads; the
        // head itself keeps the same position on the shared segment grid.
        assert!(small.iter().all(|n| n.stem_h > 0));
    }
}

#[test]
fn a_reduced_staff_places_beam_ends_on_its_scaled_stems() {
    let page = render(60);
    let stems: Vec<(i32, i32)> = page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Stem)
        .filter_map(|item| match item.geometry {
            Geometry::Rect { x, w, .. } => Some((x, x + w)),
            _ => None,
        })
        .collect();
    let beams: Vec<(i32, i32)> = page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Beam)
        .filter_map(|item| match item.geometry {
            Geometry::Beam { x1, x2, .. } => Some((x1, x2)),
            _ => None,
        })
        .collect();
    assert!(!beams.is_empty(), "one primary beam");
    for (left, right) in beams {
        assert!(
            stems
                .iter()
                .any(|&(stem_left, _)| (stem_left - left).abs() <= 1),
            "left beam end {left} is not on a stem left edge {stems:?}"
        );
        assert!(
            stems
                .iter()
                .any(|&(_, stem_right)| (stem_right - right).abs() <= 1),
            "right beam end {right} is not on a stem right edge {stems:?}"
        );
    }
}
