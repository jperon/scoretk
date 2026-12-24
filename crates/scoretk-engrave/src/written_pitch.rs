// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 jperon
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License version 3 as
// published by the Free Software Foundation.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU General Public License for more details.
//
// You should have received a copy of the GNU General Public License along with
// this program. If not, see the LICENSE file at the root of this repository or
// <https://www.gnu.org/licenses/gpl-3.0.html>.

//! Written spelling and pitch of a note, the two values a staff line is
//! computed from.
//!
//! Portage de `engraving/dom/note.cpp` (MuseScore 4.7.4), modifié (réécrit en
//! Rust) en 2026 :
//! - `Note::tpc()` (`:825-828`) is `m_tpc[concertPitchIdx()]`, and
//!   `concertPitchIdx()` is 0 in concert pitch, 1 otherwise (`note.h`): a
//!   written-pitch score reads `tpc2`, never the concert `tpc1`;
//! - `Note::epitch()` (`:2618-2621`) is `m_pitch - transposition()`, with
//!   `transposition()` the chromatic interval of the instrument
//!   (`:1606-1610`);
//! - the line is `absStep(tpc(), epitch())` (`:2140`).

use alloc::vec::Vec;

use scoretk_core::model::{transpose_tpc, Chord, Fraction, Note, Score, Transpose};

/// Inverse of the transposition of the instrument in force at `tick` on the
/// staff, `None` for a non-transposing instrument: what turns concert pitch
/// into written pitch.
///
/// // Port of `Note::transposition()` (`dom/note.cpp:1604-1610`), which reads
/// `part()->instrument(chord()->tick())->transpose()`: a note after an
/// instrument change uses the new instrument's interval.
pub(crate) fn staff_inverse(
    score: &Score,
    staff_index: usize,
    tick: Fraction,
) -> Option<Transpose> {
    crate::instrument_change::staff_inverse(score, staff_index, tick)
}

/// Spelling and pitch of `note` as engraved. `inverse` is the inverse of the
/// instrument's transposition, `None` for a non-transposing staff; `extra` is
/// the render transposition (`EngraveOptions::transpose_semitones`), applied
/// on top of the written note.
pub(crate) fn written_pitch(
    note: &Note,
    inverse: Option<Transpose>,
    extra: Option<Transpose>,
) -> (i8, u8) {
    let shift = |pitch: u8, interval: Transpose| {
        (i32::from(pitch) + interval.chromatic).clamp(0, 127) as u8
    };
    let (spelling, pitch) = match inverse {
        Some(interval) => {
            // `tpc2`; a reader that left it invalid keeps the concert
            // spelling, as the MusicXML export does.
            // `tpcIsValid`: `TPC_MIN` (-8) to `TPC_MAX` (40), `pitchspelling.h`.
            let spelling = if (-8..=40).contains(&note.tpc_transposed) {
                note.tpc_transposed
            } else {
                note.tpc
            };
            (spelling, shift(note.pitch, interval))
        }
        None => (note.tpc, note.pitch),
    };
    match extra {
        Some(interval) => (transpose_tpc(spelling, interval), shift(pitch, interval)),
        None => (spelling, pitch),
    }
}

/// Staff lines of every note of `chord`, in the model's note order.
pub(crate) fn written_lines(
    chord: &Chord,
    score: &Score,
    bottom: i32,
    inverse: Option<Transpose>,
    extra: Option<Transpose>,
) -> Vec<i32> {
    chord
        .notes
        .iter()
        .filter_map(|id| score.notes.get(id.index()))
        .map(|note| {
            let (spelling, pitch) = written_pitch(note, inverse, extra);
            crate::atoms::note_line(spelling, pitch, bottom)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use alloc::vec;
    use alloc::vec::Vec;

    use scoretk_core::model::{
        Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Fraction, Measure, Note, NoteId,
        Part, Score, Segment, SegmentItem, SegmentType, Staff, TimeSig, Track, Transpose,
    };

    use crate::atoms::{compute, compute_with_options, ChordAtom};
    use crate::options::EngraveOptions;

    /// B-flat instrument (`transposeDiatonic` -1, `transposeChromatic` -2).
    const B_FLAT: Transpose = Transpose::new(-1, -2);

    /// One 4/4 treble measure of quarter chords; a note is
    /// `(concert pitch, concert tpc, written tpc)`.
    fn score(transpose: Option<Transpose>, chords: &[&[(u8, i8, i8)]]) -> Score {
        let mut score = Score::new();
        let mut part = Part::new("Clarinet", "Cl.");
        part.instrument.transpose = transpose;
        let part = score.add_part(part);
        score.add_staff_with(part, Staff::new(part));
        let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 1));
        let mut seg = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
        seg.set_element(
            Track::from_raw(0),
            SegmentItem::Clef(Clef::new(ClefType::G)),
        );
        measure.add_segment(seg);
        let mut seg = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
        seg.set_element(Track::from_raw(0), SegmentItem::TimeSig(TimeSig::new(4, 4)));
        measure.add_segment(seg);
        for (index, notes) in chords.iter().enumerate() {
            let mut chord = Chord::default();
            for &(pitch, tpc, written) in *notes {
                let mut note = Note::new(pitch, tpc);
                note.tpc_transposed = written;
                chord.notes.push(score.add_note(note));
            }
            let mut chord_rest = ChordRest::chord(Duration::quarter());
            chord_rest.kind = ChordRestKind::Chord(chord);
            let tick = Fraction::new(index as i64, 4);
            let mut seg = Segment::new(SegmentType::ChordRest, tick, 1);
            seg.set_element(Track::from_raw(0), SegmentItem::ChordRest(chord_rest));
            measure.add_segment(seg);
        }
        score.add_measure(measure);
        score
    }

    fn chords(score: &Score, options: &EngraveOptions) -> Vec<ChordAtom> {
        compute_with_options(score, options)[0][0]
            .events
            .iter()
            .filter_map(|event| event.chord.clone())
            .collect()
    }

    fn lines(chord: &ChordAtom) -> Vec<i32> {
        chord.notes.iter().map(|note| note.line).collect()
    }

    /// Sounding A4 on a B-flat clarinet is written B4, the middle line
    /// (`part-textlines.mscx`: pitch 69, tpc 17, tpc2 19).
    #[test]
    fn head_line_follows_the_written_spelling() {
        let score = score(Some(B_FLAT), &[&[(69, 17, 19)]]);
        let chord = &chords(&score, &EngraveOptions::default())[0];
        assert_eq!(lines(chord), vec![4]);
        assert_eq!(chord.notes[0].spelling, (19, 71));
    }

    #[test]
    fn a_non_transposing_staff_keeps_the_concert_spelling() {
        let score = score(None, &[&[(69, 17, 19)]]);
        let chord = &chords(&score, &EngraveOptions::default())[0];
        assert_eq!(chord.notes[0].spelling, (17, 69));
    }

    /// The MusicXML importer stores the written spelling in both fields.
    #[test]
    fn imported_musicxml_keeps_its_written_line() {
        let xml = r#"<?xml version="1.0"?><score-partwise version="4.0">
<part-list><score-part id="P1"><part-name>Clarinet</part-name></score-part></part-list>
<part id="P1"><measure number="1"><attributes><divisions>1</divisions>
<clef><sign>G</sign><line>2</line></clef>
<transpose><diatonic>-1</diatonic><chromatic>-2</chromatic></transpose></attributes>
<note><pitch><step>B</step><octave>4</octave></pitch><duration>4</duration>
<type>whole</type></note></measure></part></score-partwise>"#;
        let score = scoretk_musicxml_import::read_musicxml(xml.as_bytes()).unwrap();
        let note = score.notes[0].clone();
        assert_eq!((note.pitch, note.tpc, note.tpc_transposed), (69, 19, 19));
        let atoms = compute(&score);
        let chord = atoms[0][0]
            .events
            .iter()
            .find_map(|event| event.chord.clone())
            .unwrap();
        assert_eq!(lines(&chord), vec![4]);
    }

    /// Sounding A4 lies below the middle line, written B4 on it: the
    /// automatic stem turns down. The spacing pass reads the same lines.
    #[test]
    fn stem_direction_follows_the_written_line() {
        let concert = score(None, &[&[(69, 17, 17)]]);
        assert!(chords(&concert, &EngraveOptions::default())[0].stem_up);
        let score = score(Some(B_FLAT), &[&[(69, 17, 19)]]);
        assert!(!chords(&score, &EngraveOptions::default())[0].stem_up);

        let (cr, chord) = score.measures[0]
            .segments
            .iter()
            .flat_map(|segment| segment.iter_elements())
            .find_map(|(_, item)| match item {
                SegmentItem::ChordRest(cr) => match &cr.kind {
                    ChordRestKind::Chord(chord) => Some((cr, chord)),
                    ChordRestKind::Rest(_) => None,
                },
                _ => None,
            })
            .unwrap();
        let bottom = crate::atoms::bottom_line_note(ClefType::G);
        let inverse = super::staff_inverse(&score, 0, Fraction::ZERO);
        assert!(!crate::atoms::chord_stem_up(
            chord,
            cr,
            &score,
            bottom,
            0,
            0,
            &[(0, 0, 480)],
            inverse,
            None,
        ));
    }

    /// The tie rule (`slurtielayout.cpp:3045-3066`) compares the written
    /// lines (`compareNotesPos`, `Note::line()`).
    #[test]
    fn tie_rule_reads_the_written_lines() {
        let score = score(Some(B_FLAT), &[&[(69, 17, 19)]]);
        let (notes, primary) = crate::curves::tie_notes(&score, 0, &[], NoteId::from_index(0));
        assert_eq!(
            notes[primary].line,
            crate::atoms::note_line(19, 71, 0),
            "written B4, not A4"
        );
    }

    /// `transpose_semitones` starts from the written note: up a tone from the
    /// written B4 is C-sharp 5, not the B4 a concert-based spelling gives.
    #[test]
    fn render_transposition_starts_from_the_written_spelling() {
        let score = score(Some(B_FLAT), &[&[(69, 17, 19)]]);
        let options = EngraveOptions {
            transpose_semitones: 2,
            ..EngraveOptions::default()
        };
        let chord = &chords(&score, &options)[0];
        assert_eq!(chord.notes[0].spelling, (21, 73));
        assert_eq!(lines(chord), vec![3]);
    }
}
