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

//! A reduced staff draws smaller text: MuseScore's `TextFragment::
//! calculatedFontSize` (`dom/textbase.cpp:935-947`) multiplies the style
//! size by `spatiumScaling()` (`spatium()/defaultSpatium()`, i.e. the staff
//! magnitude for a lyric), and `Staff::spatium` is `style().spatium() *
//! staffMag` (`dom/staff.cpp:792-799`). The glyph *advances* are measured in
//! the same font, so they must shrink together with the outline. Scaling only
//! the outline leaves "Magnificat" drawn as "M a g n i f i c a t" under a
//! 60 % staff, while a 100 % staff is normal.

use scoretk_core::model::{
    Annotation, Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Dynamic, Fraction,
    Harmony, Lyrics, LyricsSyllabic, Measure, Note, Part, Segment, SegmentItem, SegmentType, Staff,
    StaffText, Tempo, TimeSig, Track,
};
use scoretk_engrave::{DisplayList, EngraveOptions, Engraver, Geometry, ItemKind, PageSpec};

fn score() -> scoretk_core::model::Score {
    let mut score = scoretk_core::model::Score::new();
    let parts = [
        score.add_part(Part::new("Cantor", "C.")),
        score.add_part(Part::new("Choir", "Ch.")),
    ];
    let staves: Vec<_> = parts
        .iter()
        .map(|&part| score.add_staff_with(part, Staff::new(part)))
        .collect();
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
    for &staff in &staves {
        let track = Track::new(staff, 0);
        let note = score.add_note(Note::new(67, 14));
        let mut chord = Chord::default();
        chord.notes.push(note);
        let mut rest = ChordRest::chord(Duration::quarter());
        rest.kind = ChordRestKind::Chord(chord);
        rest.lyrics
            .push(Lyrics::new(0, LyricsSyllabic::Single, "Magnificat"));
        let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
        segment.set_element(track, SegmentItem::ChordRest(rest));
        segment.add_annotation(
            track,
            Annotation::StaffText(StaffText::new("Sempre legato")),
        );
        segment.add_annotation(track, Annotation::Tempo(Tempo::new("Allegro")));
        segment.add_annotation(track, Annotation::Harmony(Harmony::new("C major")));
        segment.add_annotation(track, Annotation::Dynamic(Dynamic::new("f")));
        measure.add_segment(segment);
    }
    score.add_measure(measure);
    score
}

fn render_with(parts: Vec<(usize, i32)>) -> DisplayList {
    let options = EngraveOptions {
        part_mag_percent: parts,
        ..EngraveOptions::default()
    };
    Engraver::new_with_options(&score(), PageSpec::default(), &options)
        .expect("engraving")
        .page(0)
}

fn render(percent: i32) -> DisplayList {
    render_with(vec![(1, percent)])
}

/// Mean pen advance and drawn em of a text run on one staff.
fn run(list: &DisplayList, staff: usize, kind: ItemKind) -> (i32, i32) {
    let mut glyphs: Vec<(i32, i32)> = list
        .items
        .iter()
        .filter(|item| {
            item.kind == kind
                && if kind == ItemKind::InstrumentName {
                    item.source.part() == Some(staff)
                } else {
                    item.source.staff() == Some(staff)
                }
        })
        .filter_map(|item| match item.geometry {
            Geometry::Text { x, size, .. } => Some((x, size)),
            _ => None,
        })
        .collect();
    glyphs.sort_by_key(|(x, _)| *x);
    assert!(
        glyphs.len() >= 3,
        "a multi-letter {kind:?} run on staff/part {staff}: {glyphs:?}"
    );
    let advance = (glyphs.last().unwrap().0 - glyphs[0].0) / (glyphs.len() as i32 - 1);
    (advance, glyphs[0].1)
}

fn assert_run_scales(kind: ItemKind, full: &DisplayList, small: &DisplayList, mag: i32) {
    let (full_advance, full_size) = run(full, 0, kind);
    let (small_advance, small_size) = run(small, 1, kind);
    // Both the outline and the advances must follow the very same magnitude.
    assert!(
        (small_advance * 100 - full_advance * mag * 100 / 1024).abs() <= 200,
        "{kind:?}: advance {full_advance} → {small_advance}, expected {} at {mag}/1024",
        full_advance * mag / 1024
    );
    assert!(
        (small_size * 100 - full_size * mag * 100 / 1024).abs() <= 200,
        "{kind:?}: em {full_size} → {small_size}, expected {} at {mag}/1024",
        full_size * mag / 1024
    );
}

#[test]
fn a_reduced_staff_keeps_its_text_runs_together() {
    let full = render(100);
    for percent in [60, 80] {
        let small = render(percent);
        let mag = EngraveOptions::mag_fixed(percent);
        // A `Tempo` is a system text drawn on the top staff only, so it is
        // checked in the companion test where that very staff is reduced.
        for kind in [ItemKind::Lyrics, ItemKind::StaffText, ItemKind::Harmony] {
            assert_run_scales(kind, &full, &small, mag);
        }
        // Instrument names are system decorations and carry no part in their
        // packed source; the two name blocks are ordered by their staff's y.
        let names = |list: &DisplayList| -> Vec<(i32, i32)> {
            let mut glyphs: Vec<(i32, i32, i32)> = list
                .items
                .iter()
                .filter(|item| item.kind == ItemKind::InstrumentName)
                .filter_map(|item| match item.geometry {
                    Geometry::Text { x, y, size, .. } => Some((x, y, size)),
                    _ => None,
                })
                .collect();
            glyphs.sort_by_key(|(x, y, _)| (*y, *x));
            let mut runs = Vec::new();
            let mut start = 0;
            for end in 1..=glyphs.len() {
                if end == glyphs.len() || glyphs[end].1 != glyphs[start].1 {
                    let block = &glyphs[start..end];
                    if block.len() >= 3 {
                        runs.push((
                            (block.last().unwrap().0 - block[0].0) / (block.len() as i32 - 1),
                            block[0].2,
                        ));
                    }
                    start = end;
                }
            }
            runs
        };
        let full_names = names(&full);
        let small_names = names(&small);
        assert!(
            full_names.len() >= 2 && small_names.len() >= 2,
            "two instrument names"
        );
        for (what, reference, actual) in [
            ("advance", full_names[1].0, small_names[1].0),
            ("em", full_names[1].1, small_names[1].1),
        ] {
            assert!(
                (actual * 100 - reference * mag * 100 / 1024).abs() <= 200,
                "instrument name {what} {reference} → {actual}, expected {}",
                reference * mag / 1024
            );
        }
    }
}

#[test]
fn a_reduced_top_staff_keeps_its_tempo_run_together() {
    let full = render_with(vec![]);
    let small = render_with(vec![(0, 60)]);
    let (full_advance, full_size) = run(&full, 0, ItemKind::Tempo);
    let (small_advance, small_size) = run(&small, 0, ItemKind::Tempo);
    let mag = EngraveOptions::mag_fixed(60);
    assert!(
        (small_advance * 100 - full_advance * mag * 100 / 1024).abs() <= 200,
        "tempo advance {full_advance} → {small_advance}, expected {}",
        full_advance * mag / 1024
    );
    assert!(
        (small_size * 100 - full_size * mag * 100 / 1024).abs() <= 200,
        "tempo em {full_size} → {small_size}, expected {}",
        full_size * mag / 1024
    );
}
