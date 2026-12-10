// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// This program is free software: you can redistribute it and/or modify it
// under the terms of the GNU General Public License version 3 as published by
// the Free Software Foundation.
//
// You should have received a copy of the GNU General Public License along with
// this program. If not, see <https://www.gnu.org/licenses/gpl-3.0.html>.

use scoretk_core::model::{
    Chord, ChordRest, Clef, ClefType, Duration, Fraction, KeySig, Lyrics, LyricsSyllabic, Measure,
    Note, Part, Segment, SegmentItem, SegmentType, Staff, TimeSig, Track,
};
use scoretk_engrave::{Engraver, ItemKind, PageSpec, SP};

/// A score with one staff, four quarter notes per measure and the same two
/// syllables alternating on every note. `break_after` carries MuseScore's
/// encoded system breaks.
fn lyric_score(
    measures: usize,
    break_after: &[usize],
    words: [&str; 2],
) -> scoretk_core::model::Score {
    let mut score = scoretk_core::model::Score::new();
    let part = score.add_part(Part::new("V", "V."));
    score.add_staff_with(part, Staff::new(part));
    for m in 0..measures {
        let mut measure = Measure::new(m, Fraction::ZERO, Fraction::new(1, 1));
        if m == 0 {
            let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
            clef.set_element(
                Track::from_raw(0),
                SegmentItem::Clef(Clef::new(ClefType::G)),
            );
            measure.add_segment(clef);
        }
        for i in 0..4 {
            let note = score.add_note(Note::new(67, 14));
            let mut chord = Chord::default();
            chord.notes.push(note);
            let mut cr = ChordRest::chord(Duration::quarter());
            cr.kind = scoretk_core::model::ChordRestKind::Chord(chord);
            let (text, syllabic) = if i % 2 == 0 {
                (words[0], LyricsSyllabic::Begin)
            } else {
                (words[1], LyricsSyllabic::End)
            };
            cr.lyrics.push(Lyrics::new(0, syllabic, text));
            let mut seg = Segment::new(SegmentType::ChordRest, Fraction::new(i as i64, 4), 1);
            seg.set_element(Track::from_raw(0), SegmentItem::ChordRest(cr));
            measure.add_segment(seg);
        }
        measure.line_break = break_after.contains(&m);
        score.add_measure(measure);
    }
    score
}

fn system_counts(score: &scoretk_core::model::Score, lyric_size: Option<f64>) -> Vec<usize> {
    let mut spec = PageSpec::default();
    if let Some(mei) = lyric_size {
        spec.lyric_em_override = Some(scoretk_engrave::options::lyric_em_mei(mei));
    }
    let engraver = Engraver::new(score, spec).expect("engraving");
    engraver.systems().iter().map(|s| s.count).collect()
}

/// Every non-final system is justified to the right margin. With the lyric
/// shortfall counted twice (as a segment offset *and* as a measure minimum),
/// the systems stopped at ~72 % of the printable width.
#[test]
fn non_final_systems_reach_the_right_margin() {
    let score = lyric_score(12, &[3, 7], ["char-mant", "est"]);
    // Four wide-syllable measures still fit: the three encoded systems are
    // separated by line breaks, not by an overflowing natural width.
    let mut spec = PageSpec {
        printable_width: 200 * SP,
        ..PageSpec::default()
    };
    spec.lyric_em_override = Some(scoretk_engrave::options::lyric_em_mei(6.0));
    let engraver = Engraver::new(&score, spec.clone()).expect("engraving");
    let page = engraver.page(0);
    assert_eq!(engraver.systems().len(), 3);

    // One staff, so one bar-line row per system: group them by y.
    let mut rows: std::collections::BTreeMap<i32, (i32, i32)> = std::collections::BTreeMap::new();
    for item in &page.items {
        if item.kind != ItemKind::BarLine {
            continue;
        }
        let Some((left, top, right, _)) = item.bbox(&page) else {
            continue;
        };
        let row = rows.entry(top).or_insert((left, right));
        row.0 = row.0.min(left);
        row.1 = row.1.max(right);
    }
    assert_eq!(rows.len(), 3, "bar-line rows {rows:?}");
    let margin = spec.margin_left + spec.printable_width;
    for (index, (_, (_, right))) in rows.iter().enumerate().take(2) {
        assert!(
            (right - margin).abs() <= SP / 2,
            "non-final system {index} ends at {right}, margin {margin}"
        );
    }
}

/// Enlarging lyrics must not pack fewer measures into a system when the
/// syllables fit: their demand replaces the notes' width, it is not added to
/// it a second time in the breaking budget.
#[test]
fn enlarged_lyrics_do_not_reduce_measures_per_system() {
    // Short hyphenated syllables: visible dash margins scale with lyric size,
    // so enlarged lyrics may take a bit more horizontal room.
    let score = lyric_score(8, &[], ["la", "mi"]);
    let plain = system_counts(&score, None);
    let enlarged = system_counts(&score, Some(6.0));
    assert!(
        enlarged[0] + 2 >= plain[0],
        "enlarged lyrics packed {enlarged:?} instead of {plain:?} measures"
    );
}

/// Two voices on one staff, eighth notes and long syllables: the reduced
/// reproduction of the Morandi collisions. The counter must find no pair
/// whose ink gap is below `lyricsMinDistance`, and no crushed hyphen.
#[test]
fn two_voices_long_lyrics_have_no_collisions_enlarged() {
    let mut score = scoretk_core::model::Score::new();
    let part = score.add_part(Part::new("V", "V."));
    let staff = score.add_staff_with(part, Staff::new(part));
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 1));
    let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
    clef.set_element(
        Track::from_raw(0),
        SegmentItem::Clef(Clef::new(ClefType::G)),
    );
    measure.add_segment(clef);
    let words = [
        ["char-mant", "em-bar-quement", "est", "ve-nant"],
        ["par-ta-ge", "l'a-mour", "de", "nos-cœurs"],
    ];
    for voice in 0..2u8 {
        for (index, word) in words[usize::from(voice)].iter().enumerate() {
            for i in 0..2 {
                let note = score.add_note(Note::new(67 + i as u8, 14));
                let mut chord = Chord::default();
                chord.notes.push(note);
                let mut cr = ChordRest::chord(Duration::eighth());
                cr.kind = scoretk_core::model::ChordRestKind::Chord(chord);
                let syllabic = match (index, i) {
                    (0, 0) => LyricsSyllabic::Begin,
                    (0, 1) => LyricsSyllabic::End,
                    _ => LyricsSyllabic::Single,
                };
                cr.lyrics
                    .push(Lyrics::new(usize::from(voice), syllabic, *word));
                let mut seg = Segment::new(
                    SegmentType::ChordRest,
                    Fraction::new((index * 2 + i) as i64, 8),
                    1,
                );
                seg.set_element(Track::new(staff, voice), SegmentItem::ChordRest(cr));
                measure.add_segment(seg);
            }
        }
    }
    score.add_measure(measure);

    let mut spec = PageSpec::for_screen_with_score_at(600, 800, &score, 1.0, 1.0);
    spec.lyric_em_override = Some(scoretk_engrave::options::lyric_em_mei(6.0));
    let engraver = Engraver::new(&score, spec.clone()).expect("engraving");
    let atoms: Vec<_> = (0..engraver.staffs().len())
        .map(|staff| engraver.atoms(staff).to_vec())
        .collect();
    let collisions = scoretk_engrave::lyrics_audit::collisions(
        &atoms,
        engraver.systems(),
        engraver.spec(),
        &score.engraving.style,
    );
    assert!(collisions.is_empty(), "collisions: {collisions:?}");
}

/// Two wide syllables on two short (quarter) notes, engraved at an enlarged
/// lyric size (Verovio MEI 6.0). The horizontal spacing must keep them from
/// touching: the gap between their ink boxes is at least `lyricsMinDistance`
/// (0.25 sp, `styledef.cpp:78`).
#[test]
fn two_wide_syllables_no_collision_enlarged() {
    let mut score = scoretk_core::model::Score::new();
    let part = score.add_part(Part::new("V", "V."));
    score.add_staff_with(part, Staff::new(part));
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 1));
    let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
    clef.set_element(
        Track::from_raw(0),
        SegmentItem::Clef(Clef::new(ClefType::G)),
    );
    measure.add_segment(clef);
    let mut key = Segment::new(SegmentType::KeySig, Fraction::ZERO, 1);
    key.set_element(
        Track::from_raw(0),
        SegmentItem::KeySig(KeySig::new(scoretk_core::model::Key::C)),
    );
    measure.add_segment(key);
    let mut time = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
    time.set_element(Track::from_raw(0), SegmentItem::TimeSig(TimeSig::new(4, 4)));
    measure.add_segment(time);
    for (i, text) in ["char-mant", "est"].iter().enumerate() {
        let note = score.add_note(Note::new(67, 14));
        let mut chord = Chord::default();
        chord.notes.push(note);
        let mut cr = ChordRest::chord(Duration::quarter());
        cr.kind = scoretk_core::model::ChordRestKind::Chord(chord);
        cr.lyrics.push(Lyrics::new(
            0,
            if i == 0 {
                LyricsSyllabic::Begin
            } else {
                LyricsSyllabic::End
            },
            *text,
        ));
        let mut seg = Segment::new(SegmentType::ChordRest, Fraction::new(i as i64, 4), 1);
        seg.set_element(Track::from_raw(0), SegmentItem::ChordRest(cr));
        measure.add_segment(seg);
    }
    score.add_measure(measure);

    let mut spec = PageSpec::for_screen_with_score_at(600, 800, &score, 1.0, 1.0);
    spec.lyric_em_override = Some(scoretk_engrave::options::lyric_em_mei(6.0));
    let engraver = Engraver::new(&score, spec.clone()).expect("engraving");
    let page = engraver.page(0);

    // Collect one ink box per syllable.
    use std::collections::BTreeMap;
    let mut map: BTreeMap<String, (i32, i32)> = BTreeMap::new();
    let mut order: Vec<String> = Vec::new();
    for item in &page.items {
        if item.kind != ItemKind::Lyrics {
            continue;
        }
        let Some(id) = item.source.xml_id(&page.sources) else {
            continue;
        };
        let Some((l, _, r, _)) = item.bbox(&page) else {
            continue;
        };
        if !map.contains_key(&id) {
            order.push(id.clone());
        }
        let e = map.entry(id).or_insert((l, r));
        e.0 = e.0.min(l);
        e.1 = e.1.max(r);
    }
    let boxes: Vec<(i32, i32)> = order.iter().map(|id| map[id]).collect();
    assert_eq!(boxes.len(), 2);
    let gap = boxes[1].0 - boxes[0].1;
    assert!(
        gap >= SP / 4,
        "gap {gap} < lyricsMinDistance ({}); boxes {boxes:?}",
        SP / 4
    );
}

/// No system may overflow the page width when lyrics are enlarged.
#[test]
fn no_system_overflows_page_with_enlarged_lyrics() {
    // Reuse a multi-measure score with lyrics on every note.
    let mut score = scoretk_core::model::Score::new();
    let part = score.add_part(Part::new("V", "V."));
    score.add_staff_with(part, Staff::new(part));
    for m in 0..6 {
        let mut measure = Measure::new(m, Fraction::ZERO, Fraction::new(1, 1));
        let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
        clef.set_element(
            Track::from_raw(0),
            SegmentItem::Clef(Clef::new(ClefType::G)),
        );
        measure.add_segment(clef);
        // Two wide syllables fit in the narrow screen page; four do not, and
        // `collectSystem` keeps one over-wide measure even then.
        for i in 0..2 {
            let note = score.add_note(Note::new(67, 14));
            let mut chord = Chord::default();
            chord.notes.push(note);
            let mut cr = ChordRest::chord(Duration::half());
            cr.kind = scoretk_core::model::ChordRestKind::Chord(chord);
            cr.lyrics
                .push(Lyrics::new(0, LyricsSyllabic::Single, "char-mant"));
            let mut seg = Segment::new(SegmentType::ChordRest, Fraction::new(i as i64, 2), 1);
            seg.set_element(Track::from_raw(0), SegmentItem::ChordRest(cr));
            measure.add_segment(seg);
        }
        score.add_measure(measure);
    }
    let mut spec = PageSpec::for_screen_with_score_at(600, 800, &score, 1.0, 1.0);
    spec.lyric_em_override = Some(scoretk_engrave::options::lyric_em_mei(6.0));
    let options = scoretk_engrave::EngraveOptions::default();
    let metrics = scoretk_engrave::atoms::TextMetrics::from_page(&spec);
    let atoms = scoretk_engrave::atoms::compute_with_metrics(&score, &options, metrics);
    let staffs = scoretk_engrave::staffs::StaffInfo::from_score_with_options(&score, &options);
    let (systems, _) = scoretk_engrave::breaking::compute_with_atoms(&atoms, &spec, &staffs, false);
    for (i, system) in systems.iter().enumerate() {
        // Reconstruct the system's natural width from its atoms.
        let mut width = 0i32;
        for atom in atoms[0].iter().skip(system.first).take(system.count) {
            width += atom.width;
        }
        assert!(
            width <= spec.printable_width + 1024,
            "system {i} width {width} exceeds printable {}",
            spec.printable_width
        );
    }
}

/// A span is never drawn narrower than its incompressible lyric demand, even
/// on a system that is not stretched (the last, unjustified system of a page).
/// `segment_minima` used to be read only for a squeezed system, so two words
/// could be drawn at the 0.6 sp natural word gap instead of the full space the
/// engine reserves ("We shall", Once in royal David's city).
#[test]
fn an_unjustified_span_keeps_its_lyric_minimum() {
    let mut score = scoretk_core::model::Score::new();
    let part = score.add_part(Part::new("V", "V."));
    score.add_staff_with(part, Staff::new(part));
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 1));
    let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
    clef.set_element(
        Track::from_raw(0),
        SegmentItem::Clef(Clef::new(ClefType::G)),
    );
    measure.add_segment(clef);
    for (i, text) in ["We", "shall"].iter().enumerate() {
        let note = score.add_note(Note::new(67, 14));
        let mut chord = Chord::default();
        chord.notes.push(note);
        let mut cr = ChordRest::chord(Duration::eighth());
        cr.kind = scoretk_core::model::ChordRestKind::Chord(chord);
        cr.lyrics
            .push(Lyrics::new(0, LyricsSyllabic::Single, *text));
        let mut seg = Segment::new(SegmentType::ChordRest, Fraction::new(i as i64, 8), 1);
        seg.set_element(Track::from_raw(0), SegmentItem::ChordRest(cr));
        measure.add_segment(seg);
    }
    score.add_measure(measure);

    // Force the last-system path: with `fill < lastSystemFillLimit` the
    // system keeps its natural width (`scale == 1024`).
    let mut spec = PageSpec::for_screen_with_score_at(600, 800, &score, 1.0, 1.0);
    spec.last_system_fill_limit = 1024;
    let engraver = Engraver::new(&score, spec).expect("engraving");
    let page = engraver.page(0);
    use std::collections::BTreeMap;
    let mut map: BTreeMap<String, (i32, i32)> = BTreeMap::new();
    let mut order: Vec<String> = Vec::new();
    for item in &page.items {
        if item.kind != ItemKind::Lyrics {
            continue;
        }
        let Some(id) = item.source.xml_id(&page.sources) else {
            continue;
        };
        let Some((l, _, r, _)) = item.bbox(&page) else {
            continue;
        };
        if !map.contains_key(&id) {
            order.push(id.clone());
        }
        let e = map.entry(id).or_insert((l, r));
        e.0 = e.0.min(l);
        e.1 = e.1.max(r);
    }
    let boxes: Vec<(i32, i32)> = order.iter().map(|id| map[id]).collect();
    assert_eq!(boxes.len(), 2);
    let gap = boxes[1].0 - boxes[0].1;
    // One fixed-point unit is lost to the integer half-width rounding.
    assert!(
        gap >= SP - 1,
        "gap {gap} < one staff space ({SP}); boxes {boxes:?}"
    );
}
