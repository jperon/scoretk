// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// This program is free software: you can redistribute it and/or modify it
// under the terms of the GNU General Public License version 3 as published
// by the Free Software Foundation.
//
// This program is distributed in the hope that it will be useful, but WITHOUT
// ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or
// FITNESS FOR A PARTICULAR PURPOSE. See the GNU General Public License for
// more details.
//
// You should have received a copy of the GNU General Public License along with
// this program. If not, see the LICENSE file at the root of this repository or
// <https://www.gnu.org/licenses/gpl-3.0.html>.

//! Orthographe des notes couvertes par une ottava.
//!
//! Le modèle stocke la hauteur **écrite** (`Note::pitch`, comme
//! `Note::pitch()` dans MuseScore). Le `.ly` épelle la hauteur **sonnante** :
//! « leaving the sounding pitch unchanged » (Notation Reference §1.3.3) —
//! `c'''4` sous `\ottava 1` sonne do 6, l'orthographe du source est la
//! hauteur jouée. L'écrivain ajoute donc le décalage de l'ottava
//! (12/24 demi-tons selon le type, table `ottavaDefault` de
//! `engraving/dom/ottava.h:67-74`) à la hauteur écrite des notes couvertes :
//! c'est l'inverse exact du lecteur
//! (`scoretk-lilypond-import/src/ottava.rs`), si bien que `.ly` → `.ly`
//! retrouve les mêmes hauteurs.
//!
//! `Spanner::play` décide, comme pour le MIDI : une ottava `play = false` ne
//! décale rien et l'écriture est inchangée.

use scoretk_core::model::{
    tpc, ChordRest, ChordRestKind, Duration, Fraction, GraceChord, GraceType, Measure, Note,
    OttavaType, Part, Segment, SegmentItem, Spanner, SpannerAnchor, SpannerType, Track,
};

/// Construit une portée d'une mesure de quatre noires aux hauteurs écrites
/// données, et y ajoute un spanner.
fn partition_avec_ottava(
    ecrites: [u8; 4],
    spanner: Option<(SpannerType, Fraction, Fraction, bool, bool)>,
) -> scoretk_core::model::Score {
    let mut score = scoretk_core::model::Score::new();
    let part = score.add_part(Part::new("Piano", "Pno."));
    let staff = score.add_staff(part);
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::ONE);
    for (beat, (pitch, tpc)) in ecrites
        .into_iter()
        .zip([tpc::C, tpc::D, tpc::E, tpc::F])
        .enumerate()
    {
        let mut chord_rest = ChordRest::chord(Duration::quarter());
        if let ChordRestKind::Chord(chord) = &mut chord_rest.kind {
            chord.notes.push(score.add_note(Note::new(pitch, tpc)));
        }
        let tick = Fraction::new(beat as i64, 4);
        let mut segment = Segment::new(scoretk_core::model::SegmentType::ChordRest, tick, 1);
        segment.set_element(Track::new(staff, 0), SegmentItem::ChordRest(chord_rest));
        measure.add_segment(segment);
    }
    score.add_measure(measure);
    if let Some((kind, start, end, visible, play)) = spanner {
        let mut spanner = Spanner::new(
            kind,
            SpannerAnchor::new(start, Track::new(staff, 0)),
            SpannerAnchor::new(end, Track::new(staff, 0)),
        );
        spanner.visible = visible;
        spanner.play = play;
        score.add_spanner(spanner);
    }
    score
}

/// Corps d'une variable `\fixed c' { … }`, espaces normalisés.
fn corps(score: &scoretk_core::model::Score, variable: &str) -> String {
    let ly = scoretk_lilypond_export::write_lilypond(score).expect("écriture LilyPond");
    corps_ly(&ly, variable)
}

/// Corps d'une variable `\fixed c' { … }` d'un `.ly` écrit, espaces normalisés.
fn corps_ly(ly: &str, variable: &str) -> String {
    let en_tete = format!("{variable} = \\fixed c' {{");
    let debut = ly.find(&en_tete).expect("variable attendue") + en_tete.len();
    let fin = debut + ly[debut..].find("\n}").expect("fin de la variable");
    ly[debut..fin]
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Modèle tel que le lecteur le produit pour
/// `{ c''4 \ottava 1 d''' e''' \ottava 0 f'' }` : hauteurs écrites
/// do 5, ré 5, mi 5, fa 5 (72, 74, 76, 77) et spanner `8va` joué sur
/// [1/4, 3/4[.
fn exemple_lu() -> scoretk_core::model::Score {
    partition_avec_ottava(
        [72, 74, 76, 77],
        Some((
            SpannerType::Ottava(OttavaType::OctaveUp),
            Fraction::new(1, 4),
            Fraction::new(3, 4),
            true,
            true,
        )),
    )
}

#[test]
fn ottava_epelle_la_hauteur_jouee() {
    // La convention du `.ly` épelle la hauteur qui sonne : sous `\ottava 1`,
    // les notes écrites ré 5 et mi 5 s'écrivent ré 6 (`d''` en `\fixed c'`)
    // et mi 6 (`e''`), do 5 et fa 5 restent `c'` et `f'`. Le `.ly` écrit
    // retrouve exactement les hauteurs du `.ly` lu.
    let ly = corps(&exemple_lu(), "staffOneVoiceOne");
    assert!(
        ly.contains("c'4 \\ottava 1 d''4 e''4 \\ottava 0 f'4"),
        "la hauteur jouée est épélée sous l'ottava : {ly}"
    );
}

#[test]
fn ottava_hors_de_la_portee_ne_decale_pas_les_autres_portees() {
    // Une ottava ne couvre que sa portée : la seconde portée de la partition
    // garde ses hauteurs écrites.
    let mut score = exemple_lu();
    let part = score.add_part(Part::new("Violon", "Vln."));
    let staff = score.add_staff(part);
    let note_id = score.add_note(Note::new(74, tpc::D));
    let mut chord_rest = ChordRest::chord(Duration::quarter());
    if let ChordRestKind::Chord(chord) = &mut chord_rest.kind {
        chord.notes.push(note_id);
    }
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::ONE);
    let mut segment = Segment::new(
        scoretk_core::model::SegmentType::ChordRest,
        Fraction::ZERO,
        2,
    );
    segment.set_element(Track::new(staff, 0), SegmentItem::ChordRest(chord_rest));
    measure.add_segment(segment);
    score.add_measure(measure);
    let ly = scoretk_lilypond_export::write_lilypond(&score).expect("écriture LilyPond");
    let seconde = corps_ly(&ly, "staffTwoVoiceOne");
    assert!(
        seconde.contains("d'4") && !seconde.contains("d''4"),
        "la seconde portée garde la hauteur écrite : {seconde}"
    );
}

#[test]
fn ottava_decale_toutes_les_voix_de_la_portee() {
    // `\ottava` est une propriété du contexte `Staff`
    // (`ly/music-functions-init.ly`) : une note de la voix 2 couverte par
    // l'ottava posée sur la voix 1 porte le même décalage à l'écriture.
    let mut score = exemple_lu();
    let staff = score.staves[0].id;
    let note_id = score.add_note(Note::new(76, tpc::E));
    let mut chord_rest = ChordRest::chord(Duration::quarter());
    if let ChordRestKind::Chord(chord) = &mut chord_rest.kind {
        chord.notes.push(note_id);
    }
    let measure = score.measures.last_mut().expect("mesure");
    let mut segment = Segment::new(
        scoretk_core::model::SegmentType::ChordRest,
        Fraction::new(1, 4),
        1,
    );
    segment.set_element(Track::new(staff, 1), SegmentItem::ChordRest(chord_rest));
    measure.add_segment(segment);
    let ly = scoretk_lilypond_export::write_lilypond(&score).expect("écriture LilyPond");
    let seconde = corps_ly(&ly, "staffOneVoiceTwo");
    assert!(
        seconde.contains("e''4"),
        "la voix 2 couverte est décalée : {seconde}"
    );
}

#[test]
fn ottava_decale_les_agrements() {
    // L'agrément sonne sous l'ottava : son orthographe porte le décalage de
    // la note qu'il orne (mi 5 écrit, `8va` : `\appoggiatura` mi 6).
    let mut score = exemple_lu();
    let staff = score.staves[0].id;
    let note_id = score.add_note(Note::new(76, tpc::E));
    let mut grace = GraceChord::new(GraceType::Appoggiatura, Duration::eighth());
    grace.chord.notes.push(note_id);
    let measure = score.measures.last_mut().expect("mesure");
    let index = measure
        .segments
        .iter()
        .position(|segment| segment.tick == Fraction::new(1, 2))
        .expect("segment du mi");
    if let Some(item) = measure.segments[index].element_mut(Track::new(staff, 0)) {
        if let Some(chord_rest) = item.as_chord_rest_mut() {
            if let ChordRestKind::Chord(chord) = &mut chord_rest.kind {
                chord.grace_chords.push(grace);
            }
        }
    }
    let ly = scoretk_lilypond_export::write_lilypond(&score).expect("écriture LilyPond");
    assert!(
        ly.contains("\\appoggiatura { e''8 }"),
        "l'agrément est décalé comme sa note principale :\n{ly}"
    );
}

#[test]
fn ottava_15ma_epelle_deux_octaves_plus_haut() {
    // `15ma` : 24 demi-tons (`ottavaDefault`, `engraving/dom/ottava.h:70`) ;
    // ré 5 écrit s'épelle ré 7 (`d'''`).
    let score = partition_avec_ottava(
        [72, 74, 76, 77],
        Some((
            SpannerType::Ottava(OttavaType::FifteenthUp),
            Fraction::new(1, 4),
            Fraction::new(3, 4),
            true,
            true,
        )),
    );
    let ly = corps(&score, "staffOneVoiceOne");
    assert!(
        ly.contains("\\ottava 2 d'''4 e'''4"),
        "la 15ma épelle deux octaves plus haut : {ly}"
    );
}

#[test]
fn ottava_8vb_epelle_plus_bas() {
    // `8vb` : la note sonne une octave plus bas que sa hauteur écrite, donc
    // ré 5 s'épelle ré 4 (`d`).
    let score = partition_avec_ottava(
        [72, 74, 76, 77],
        Some((
            SpannerType::Ottava(OttavaType::OctaveDown),
            Fraction::new(1, 4),
            Fraction::new(3, 4),
            true,
            true,
        )),
    );
    let ly = corps(&score, "staffOneVoiceOne");
    assert!(
        ly.contains("\\ottava -1 d4 e4"),
        "la 8vb épelle une octave plus bas : {ly}"
    );
}

#[test]
fn ottava_invisible_decale_quand_meme() {
    // Une ottava masquée décale l'écriture : seul son crochet est caché
    // (`scm/define-grobs.scm:2708`, `OttavaBracket.transparent`).
    let score = partition_avec_ottava(
        [72, 74, 76, 77],
        Some((
            SpannerType::Ottava(OttavaType::OctaveUp),
            Fraction::new(1, 4),
            Fraction::new(3, 4),
            false,
            true,
        )),
    );
    let ly = corps(&score, "staffOneVoiceOne");
    assert!(
        ly.contains("OttavaBracket.transparent = ##t \\ottava 1 d''4"),
        "le crochet est masqué et le décalage reste : {ly}"
    );
}

#[test]
fn ottava_sans_play_ne_decale_rien() {
    // `play = false` : pas de décalage, le résultat d'écriture est celui
    // d'avant (une ottava `play = false` ne change pas la hauteur jouée).
    let score = partition_avec_ottava(
        [72, 74, 76, 77],
        Some((
            SpannerType::Ottava(OttavaType::OctaveUp),
            Fraction::new(1, 4),
            Fraction::new(3, 4),
            true,
            false,
        )),
    );
    let ly = corps(&score, "staffOneVoiceOne");
    assert!(
        ly.contains("\\ottava 1 d'4 e'4") && !ly.contains("d''4"),
        "sans play, l'orthographe est inchangée : {ly}"
    );
}

#[test]
fn sans_ottava_les_hauteurs_ne_changent_pas() {
    let score = partition_avec_ottava([72, 74, 76, 77], None);
    let ly = corps(&score, "staffOneVoiceOne");
    assert!(
        ly.contains("c'4 d'4 e'4 f'4"),
        "sans ottava, l'orthographe est inchangée : {ly}"
    );
}
