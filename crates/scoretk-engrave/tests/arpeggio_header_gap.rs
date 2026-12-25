// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of the spacing of an arpeggio after a header or bar line
// (`engraving/rendering/paddingtable.cpp:116-160`,
// `engraving/rendering/score/horizontalspacing.cpp:1216-1283`) of MuseScore
// Studio 4.7.4 (tag v4.7.4), Copyright (C) MuseScore Limited and others,
// modified (rewritten in Rust) in 2026.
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
// You should have received a copy of the GNU General Public License along
// with this program. If not, see the LICENSE file at the root of this repository or
// <https://www.gnu.org/licenses/gpl-3.0.html>.

//! An arpeggio is part of its chord shape (`chordlayout.cpp:3376-3410`):
//! after a mid-system time/key signature it is 1.35 sp from the header, after
//! a clef or bar line 0.65 sp (`paddingtable.cpp:116-160`).

use scoretk_core::model::{
    Arpeggio, ArpeggioType, BarLine, BarLineType, Chord, ChordRest, ChordRestKind, Clef, ClefType,
    Duration, Fraction, Key, KeySig, Measure, Note, Part, Score, Segment, SegmentItem, SegmentType,
    Staff, TimeSig, Track,
};
use scoretk_engrave::style::SP;
use scoretk_engrave::{DisplayList, Engraver, ItemKind};

type Box4 = (i32, i32, i32, i32);

const EPS: i32 = 4;

fn near(value: i32, expected: i32, label: &str) {
    assert!(
        (value - expected).abs() <= EPS,
        "{label}: {value} != {expected} (diff {})",
        value - expected
    );
}

fn boxes(page: &DisplayList, kind: ItemKind) -> Vec<Box4> {
    page.items
        .iter()
        .filter(|item| item.kind == kind)
        .filter_map(|item| item.bbox(page))
        .collect()
}

fn arpeggio_left(page: &DisplayList) -> i32 {
    boxes(page, ItemKind::Arpeggio)
        .iter()
        .map(|b| b.0)
        .min()
        .expect("arpeggio")
}

fn right_of(page: &DisplayList, kind: ItemKind, before: i32) -> i32 {
    boxes(page, kind)
        .iter()
        .filter(|b| b.2 <= before)
        .map(|b| b.2)
        .max()
        .unwrap_or_else(|| panic!("{kind:?} before {before}"))
}

fn arpeggio_chord_with(score: &mut Score, duration: Duration, pitches: &[(u8, i8)]) -> SegmentItem {
    let mut chord = Chord::default();
    for &(pitch, tpc) in pitches {
        chord.notes.push(score.add_note(Note::new(pitch, tpc)));
    }
    chord.arpeggio = Some(Arpeggio::new(ArpeggioType::Normal));
    let mut cr = ChordRest::chord(duration);
    cr.kind = ChordRestKind::Chord(chord);
    SegmentItem::ChordRest(cr)
}

fn arpeggio_chord(score: &mut Score, duration: Duration) -> SegmentItem {
    arpeggio_chord_with(score, duration, &[(60, 14), (72, 14)])
}

fn whole_rest() -> SegmentItem {
    SegmentItem::ChordRest(ChordRest::rest(Duration::whole()))
}

fn add_segment(
    measure: &mut Measure,
    kind: SegmentType,
    tick: Fraction,
    track: Track,
    item: SegmentItem,
) {
    let mut segment = Segment::new(kind, tick, 1);
    segment.set_element(track, item);
    measure.add_segment(segment);
}

/// Two 4/4 measures; the second opens with `header` and an arpeggiated
/// quarter chord at its start, so it is not the system header.
fn two_measures(header: impl FnOnce(&mut Score, &mut Measure, Track)) -> DisplayList {
    let mut score = Score::new();
    score.engraving.style.last_system_fill_limit = 1.0;
    let part = score.add_part(Part::new("P", "P."));
    score.add_staff_with(part, Staff::new(part));
    let track = Track::from_raw(0);
    let mut first = Measure::new(0, Fraction::ZERO, Fraction::ONE);
    add_segment(
        &mut first,
        SegmentType::ChordRest,
        Fraction::ZERO,
        track,
        whole_rest(),
    );
    score.add_measure(first);
    let mut second = Measure::new(1, Fraction::ONE, Fraction::ONE);
    header(&mut score, &mut second, track);
    let chord = arpeggio_chord(&mut score, Duration::quarter());
    add_segment(
        &mut second,
        SegmentType::ChordRest,
        Fraction::ONE,
        track,
        chord,
    );
    add_segment(
        &mut second,
        SegmentType::ChordRest,
        Fraction::new(5, 4),
        track,
        SegmentItem::ChordRest(ChordRest::rest(Duration::new(
            scoretk_core::model::DurationType::Quarter,
        ))),
    );
    score.add_measure(second);
    Engraver::from_score(&score).expect("engrave").page(0)
}

#[test]
fn an_arpeggio_after_a_mid_system_time_signature_keeps_1_35_sp() {
    // TIMESIG -> ARPEGGIO = 1.35 sp (`paddingtable.cpp:150`).
    let page = two_measures(|_, measure, track| {
        add_segment(
            measure,
            SegmentType::TimeSig,
            Fraction::ONE,
            track,
            SegmentItem::TimeSig(TimeSig::new(3, 4)),
        );
    });
    let arp = arpeggio_left(&page);
    let header = right_of(&page, ItemKind::TimeSig, arp);
    near(arp - header, SP * 27 / 20, "time -> arpeggio");
}

#[test]
fn an_arpeggio_after_a_mid_system_key_signature_keeps_1_35_sp() {
    // KEYSIG -> ARPEGGIO = 1.35 sp (`paddingtable.cpp:146`).
    let page = two_measures(|_, measure, track| {
        add_segment(
            measure,
            SegmentType::KeySig,
            Fraction::ONE,
            track,
            SegmentItem::KeySig(KeySig::new(Key::G)),
        );
    });
    let arp = arpeggio_left(&page);
    let header = right_of(&page, ItemKind::Accidental, arp);
    near(arp - header, SP * 27 / 20, "key -> arpeggio");
}

#[test]
fn an_arpeggio_after_a_clef_keeps_0_65_sp() {
    // CLEF -> ARPEGGIO = 0.65 sp (`paddingtable.cpp:120`).
    let page = two_measures(|_, measure, track| {
        add_segment(
            measure,
            SegmentType::Clef,
            Fraction::ONE,
            track,
            SegmentItem::Clef(Clef::new(ClefType::F)),
        );
    });
    let arp = arpeggio_left(&page);
    let header = right_of(&page, ItemKind::Clef, arp);
    near(arp - header, 13 * SP / 20, "clef -> arpeggio");
}

#[test]
fn an_arpeggio_after_a_barline_keeps_0_65_sp() {
    // BAR_LINE -> ARPEGGIO = 0.65 sp (`paddingtable.cpp:131`,
    // `arpeggios::BAR_PADDING`).
    let mut score = Score::new();
    score.engraving.style.last_system_fill_limit = 1.0;
    let part = score.add_part(Part::new("P", "P."));
    score.add_staff_with(part, Staff::new(part));
    let track = Track::from_raw(0);
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::ONE);
    add_segment(
        &mut measure,
        SegmentType::ChordRest,
        Fraction::ZERO,
        track,
        whole_rest(),
    );
    add_segment(
        &mut measure,
        SegmentType::BarLine,
        Fraction::new(1, 4),
        track,
        SegmentItem::BarLine(BarLine::new(BarLineType::Double)),
    );
    let chord = arpeggio_chord(&mut score, Duration::quarter());
    add_segment(
        &mut measure,
        SegmentType::ChordRest,
        Fraction::new(1, 4),
        track,
        chord,
    );
    score.add_measure(measure);
    let page = Engraver::from_score(&score).expect("engrave").page(0);
    let arp = arpeggio_left(&page);
    let bar = right_of(&page, ItemKind::BarLine, arp);
    near(arp - bar, 666, "bar line -> arpeggio");
}

#[test]
fn an_arpeggio_after_a_mid_measure_clef_uses_the_small_clef_magnitude() {
    // A `SegmentType::Clef` is laid out small (`segmentlayout.cpp:42-48`,
    // mag 0.8): computePadding scales CLEF -> ARPEGGIO 0.65 sp by
    // `(0.8 + 1.0) / 2` (`horizontalspacing.cpp:1438-1460`).
    let mut score = Score::new();
    score.engraving.style.last_system_fill_limit = 1.0;
    let part = score.add_part(Part::new("P", "P."));
    score.add_staff_with(part, Staff::new(part));
    let track = Track::from_raw(0);
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 2));
    add_segment(
        &mut measure,
        SegmentType::HeaderClef,
        Fraction::ZERO,
        track,
        SegmentItem::Clef(Clef::new(ClefType::G)),
    );
    add_segment(
        &mut measure,
        SegmentType::ChordRest,
        Fraction::ZERO,
        track,
        SegmentItem::ChordRest(ChordRest::rest(Duration::quarter())),
    );
    add_segment(
        &mut measure,
        SegmentType::Clef,
        Fraction::new(1, 4),
        track,
        SegmentItem::Clef(Clef::new(ClefType::F)),
    );
    let chord = arpeggio_chord_with(&mut score, Duration::quarter(), &[(48, 14), (55, 15)]);
    add_segment(
        &mut measure,
        SegmentType::ChordRest,
        Fraction::new(1, 4),
        track,
        chord,
    );
    score.add_measure(measure);
    let page = Engraver::from_score(&score).expect("engrave").page(0);
    let arp = arpeggio_left(&page);
    let clef = right_of(&page, ItemKind::Clef, arp);
    let scaled = (13 * SP / 20) * (819 + 1024) / (2 * 1024);
    near(arp - clef, scaled, "mid-measure small clef -> arpeggio");
}

#[test]
fn an_arpeggio_after_a_mid_measure_time_signature_keeps_1_35_sp() {
    // A time signature change inside the measure uses the same
    // TIMESIG -> ARPEGGIO padding (`paddingtable.cpp:150`).
    let mut score = Score::new();
    score.engraving.style.last_system_fill_limit = 1.0;
    let part = score.add_part(Part::new("P", "P."));
    score.add_staff_with(part, Staff::new(part));
    let track = Track::from_raw(0);
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 2));
    add_segment(
        &mut measure,
        SegmentType::ChordRest,
        Fraction::ZERO,
        track,
        SegmentItem::ChordRest(ChordRest::rest(Duration::quarter())),
    );
    add_segment(
        &mut measure,
        SegmentType::TimeSig,
        Fraction::new(1, 4),
        track,
        SegmentItem::TimeSig(TimeSig::new(3, 4)),
    );
    let chord = arpeggio_chord(&mut score, Duration::quarter());
    add_segment(
        &mut measure,
        SegmentType::ChordRest,
        Fraction::new(1, 4),
        track,
        chord,
    );
    score.add_measure(measure);
    let page = Engraver::from_score(&score).expect("engrave").page(0);
    let arp = arpeggio_left(&page);
    let header = right_of(&page, ItemKind::TimeSig, arp);
    near(arp - header, SP * 27 / 20, "mid-measure time -> arpeggio");
}
