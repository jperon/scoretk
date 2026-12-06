// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original : tests d'écriture des ruptures MusicXML.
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

//! `ExportMusicXml::print` (`exportmusicxml.cpp:7454-7479`) annonce une rupture
//! au début de la mesure suivante, avec `new-page` pour un saut de page et
//! `new-system` pour un saut de système.

use scoretk_core::model::{
    Chord, ChordRest, ChordRestKind, Duration, Fraction, Measure, Note, Part, Score, Segment,
    SegmentItem, SegmentType, StaffId, Track,
};
use scoretk_musicxml_export::export_musicxml;

fn score() -> (Score, StaffId) {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Piano", "Pno."));
    let staff = score.add_staff(part);
    for index in 0..2 {
        let mut measure = Measure::new(index, Fraction::new(index as i64, 1), Fraction::ONE);
        let note = score.add_note(Note::new(60 + index as u8, 14));
        let mut chord = Chord::default();
        chord.notes.push(note);
        let mut rest = ChordRest::chord(Duration::whole());
        rest.kind = ChordRestKind::Chord(chord);
        let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
        segment.set_element(Track::new(staff, 0), SegmentItem::ChordRest(rest));
        measure.add_segment(segment);
        score.add_measure(measure);
    }
    (score, staff)
}

#[test]
fn page_break_ecrit_new_page_sur_la_mesure_suivante() {
    let (mut score, _) = score();
    score.measures[0].set_page_break();
    let xml = export_musicxml(&score).expect("export");
    assert!(
        xml.contains(r#"<print new-page="yes"/>"#),
        "la rupture de page porte le attribut new-page : {xml}"
    );
    assert!(
        !xml.contains(r#"<print new-system="yes"/>"#),
        "pas de saut de système en plus : {xml}"
    );
}

#[test]
fn line_break_ecrit_new_system() {
    let (mut score, _) = score();
    score.measures[0].line_break = true;
    let xml = export_musicxml(&score).expect("export");
    assert!(xml.contains(r#"<print new-system="yes"/>"#), "{xml}");
    assert!(!xml.contains(r#"<print new-page="yes"/>"#), "{xml}");
}
