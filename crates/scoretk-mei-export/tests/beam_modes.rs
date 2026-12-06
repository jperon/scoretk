// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original : test réduit du respect des ligatures déclarées par
// le modèle dans l'écriture MEI. Rédigé en Rust en 2026, sans code C++ distribué.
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

//! `BeamMode::Auto` signifie que le modèle ne dit rien (LilyPond, .mscz,
//! CapXML, Finale) : le writer reconstruit alors les groupes. Un `None`
//! explicite (MusicXML sans `<beam>`) signifie « pas de ligature », et un
//! `Begin`/`End` explicite doit être écrit tel quel.

use scoretk_core::model::{
    BeamMode, ChordRest, ChordRestKind, Duration, DurationType, Fraction, Measure, Note, Part,
    Score, Segment, SegmentItem, SegmentType, Track,
};
use scoretk_mei_export::write_mei;

fn two_eighths(modes: [BeamMode; 2]) -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Voice", "V"));
    let staff = score.add_staff(part);
    let track = Track::new(staff, 0);
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(4, 4));
    for (index, mode) in modes.into_iter().enumerate() {
        let mut chord_rest = ChordRest::chord(Duration::new(DurationType::Eighth));
        chord_rest.engraving.beam_mode = mode;
        let note = score.add_note(Note::new(60 + index as u8, 14));
        if let ChordRestKind::Chord(chord) = &mut chord_rest.kind {
            chord.notes = vec![note];
        }
        let mut segment = Segment::new(SegmentType::ChordRest, Fraction::new(index as i64, 8), 1);
        segment.set_element(track, SegmentItem::ChordRest(chord_rest));
        measure.add_segment(segment);
    }
    score.add_measure(measure);
    score
}

#[test]
fn explicit_none_means_no_mei_beam_container() {
    let score = two_eighths([BeamMode::None, BeamMode::None]);
    let mei = write_mei(&score).expect("MEI export");
    assert!(!mei.contains("<beam>"), "{mei}");
}

#[test]
fn explicit_begin_end_still_write_a_beam_container() {
    let score = two_eighths([BeamMode::Begin, BeamMode::End]);
    let mei = write_mei(&score).expect("MEI export");
    assert_eq!(mei.matches("<beam>").count(), 1, "{mei}");
}

#[test]
fn auto_is_reconstructed_from_the_measure() {
    let score = two_eighths([BeamMode::Auto, BeamMode::Auto]);
    let mei = write_mei(&score).expect("MEI export");
    assert_eq!(mei.matches("<beam>").count(), 1, "{mei}");
}
