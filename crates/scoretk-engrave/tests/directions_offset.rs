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

//! Le décalage utilisateur d'une annotation s'ajoute après l'autoplace.
//!
//! `EngravingItem::pos()` vaut `ldata()->pos() + m_offset`
//! (`engraving/dom/engravingitem.h`) : le `<offset>` lu du `.mscx` ne
//! participe pas au calcul automatique (5.0 mesure `systemPos() - offset()`,
//! `autoplace.cpp:210`) et décale le dessin une fois celui-ci terminé.

use scoretk_core::model::{
    Annotation, Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Dynamic, Fraction,
    Lyrics, LyricsSyllabic, Measure, Note, Part, Segment, SegmentItem, SegmentType, Staff, TimeSig,
    Track, UserOffset,
};
use scoretk_engrave::{Engraver, PageSpec, SP};

fn score_with_dynamic(offset: Option<UserOffset>, lyrics: bool) -> scoretk_core::model::Score {
    let mut score = scoretk_core::model::Score::new();
    let part = score.add_part(Part::new("Part", "P."));
    score.add_staff_with(part, Staff::new(part));
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 4));
    let track = Track::from_raw(0);
    let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
    clef.set_element(track, SegmentItem::Clef(Clef::new(ClefType::G)));
    measure.add_segment(clef);
    let mut time = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
    time.set_element(track, SegmentItem::TimeSig(TimeSig::new(4, 4)));
    measure.add_segment(time);
    let note = score.add_note(Note::new(67, 14));
    let mut chord = Chord::default();
    chord.notes.push(note);
    let mut rest = ChordRest::chord(Duration::quarter());
    rest.kind = ChordRestKind::Chord(chord);
    if lyrics {
        rest.lyrics.push(Lyrics::new(
            0,
            LyricsSyllabic::Single,
            "a rather long syllable",
        ));
    }
    let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
    segment.set_element(track, SegmentItem::ChordRest(rest));
    segment.add_annotation(track, Annotation::Dynamic(Dynamic::new("mf")));
    if offset.is_some() {
        segment.annotations.last_mut().expect("the dynamic").offset = offset;
    }
    measure.add_segment(segment);
    score.add_measure(measure);
    score
}

fn dynamic_origin(score: &scoretk_core::model::Score) -> (i32, i32) {
    let page = Engraver::new(score, PageSpec::default())
        .expect("engrave")
        .page(0);
    page.items
        .iter()
        .find(|item| item.kind.as_str() == "Dynamic")
        .expect("the mf dynamic")
        .origin()
}

#[test]
fn le_decalage_utilisateur_deplace_la_direction_apres_l_autoplace() {
    let base = dynamic_origin(&score_with_dynamic(None, false));
    let moved = dynamic_origin(&score_with_dynamic(
        Some(UserOffset { x: -2.0, y: 3.0 }),
        false,
    ));
    assert_eq!(
        (moved.0 - base.0, moved.1 - base.1),
        (-2 * SP, 3 * SP),
        "the user offset is added to the autoplaced origin: base={base:?} moved={moved:?}"
    );
}

#[test]
fn l_offset_ne_repousse_pas_la_direction_qui_le_porte() {
    // With a lyric under the staff, a +4 sp dynamic would collide with the
    // syllable if the offset were part of the autoplace shape (4.7.4 reads
    // `systemPos()`, which includes it). It must instead land exactly 4 sp
    // below the autoplaced position of the same dynamic without offset.
    let base = dynamic_origin(&score_with_dynamic(None, true));
    let moved = dynamic_origin(&score_with_dynamic(
        Some(UserOffset { x: 0.0, y: 4.0 }),
        true,
    ));
    assert_eq!(
        moved.1 - base.1,
        4 * SP,
        "the offset is applied after autoplace, not rebased by it: base={base:?} moved={moved:?}"
    );
}
