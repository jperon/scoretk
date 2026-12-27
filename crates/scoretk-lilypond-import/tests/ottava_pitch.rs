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

//! Hauteur écrite des notes couvertes par `\ottava`.
//!
//! Le modèle stocke la hauteur **écrite** (`Note::pitch`, comme
//! `Note::pitch()` dans MuseScore ; le rendu ajoute le décalage via
//! `Note::ppitch()`, table `ottavaDefault` de `engraving/dom/ottava.h:67-74`).
//! Le source LilyPond épelle la hauteur **sonnante** : « leaving the sounding
//! pitch unchanged » (Notation Reference §1.3.3) — `c'''4` sous `\ottava 1`
//! sonne do 6 et s'écrit une octave plus bas. Le lecteur retire donc le
//! décalage des notes couvertes et laisse `Spanner::play` à vrai : le MIDI
//! (`scoretk-midi-export/src/render.rs::pitch_offsets`) et le MusicXML
//! (`scoretk-musicxml-export/src/ottava.rs`) le réajoutent, si bien que
//! `.ly` → `.mid` garde exactement les mêmes notes qu'avant.
//!
//! Les sources sont en mode absolu (l'octave non marquée est la troisième) :
//! `c''` = do 5, `d'''` = ré 6, comme l'exemple de référence
//! `{ c''4 \ottava 1 d''' e''' \ottava 0 f'' }`.

use scoretk_core::model::{Fraction, OttavaType, SpannerType};
use scoretk_lilypond_import::read_lilypond;

/// Lit une musique d'une portée unique, en mode absolu.
fn lire(music: &str) -> scoretk_core::model::Score {
    let source = format!(
        "\\version \"2.24.0\"\n\
         \\score {{ \\new Staff {{ {music} }} }}\n"
    );
    read_lilypond(&source).unwrap_or_else(|error| panic!("lecture : {error}"))
}

/// Hauteurs du modèle, dans l'ordre de l'arène (chronologique pour une voix).
fn hauteurs(score: &scoretk_core::model::Score) -> Vec<u8> {
    score.notes.iter().map(|note| note.pitch).collect()
}

/// Ottavas du modèle : (type, début, fin, visible, play).
fn ottavas(
    score: &scoretk_core::model::Score,
) -> Vec<(OttavaType, Fraction, Fraction, bool, bool)> {
    score
        .spanners
        .iter()
        .filter_map(|spanner| match &spanner.kind {
            SpannerType::Ottava(kind) => Some((
                *kind,
                spanner.start.tick,
                spanner.end.tick,
                spanner.visible,
                spanner.play,
            )),
            _ => None,
        })
        .collect()
}

const EXEMPLE: &str = "c''4 \\ottava 1 d'''4 e'''4 \\ottava 0 f''4";

#[test]
fn ottava_stocke_la_hauteur_ecrite() {
    // Jouées : 72 (do 5), 86 (ré 6), 88 (mi 6), 77 (fa 5). Écrites, `8va` les
    // descend d'une octave : le modèle garde do 5, ré 5, mi 5, fa 5.
    let score = lire(EXEMPLE);
    assert_eq!(hauteurs(&score), vec![72, 74, 76, 77]);
    // Le décalage d'octave ne change pas la classe tonale (`tpc` de ré).
    assert_eq!(score.notes[1].tpc, scoretk_core::model::tpc::D);
    // Début inclus (ré 5 au tick 1/4), fin exclue (fa 5 au tick 3/4).
    assert_eq!(
        ottavas(&score),
        vec![(
            OttavaType::OctaveUp,
            Fraction::new(1, 4),
            Fraction::new(3, 4),
            true,
            true
        )]
    );
}

#[test]
fn ottava_conserve_les_notes_midi() {
    // `.ly` → `.mid` doit garder exactement les mêmes notes qu'avant : le
    // MIDI réajoute le décalage (`pitch_offsets`, `spanner.play`).
    let score = lire(EXEMPLE);
    let octets = scoretk_midi_export::write_midi(&score).expect("écriture MIDI");
    let smf = midly::Smf::parse(&octets).expect("SMF valide");
    let jouees: Vec<u8> = smf
        .tracks
        .iter()
        .flat_map(|piste| piste.iter())
        .filter_map(|evenement| match evenement.kind {
            midly::TrackEventKind::Midi {
                message: midly::MidiMessage::NoteOn { key, vel },
                ..
            } if vel > 0 => Some(u8::from(key)),
            _ => None,
        })
        .collect();
    assert_eq!(jouees, vec![72, 86, 88, 77]);
}

/// `(step, octave)` de chaque `<pitch>` du MusicXML exporté.
fn pitches_musicxml(xml: &str) -> Vec<(String, u8)> {
    xml.split("<pitch>")
        .skip(1)
        .map(|bloc| {
            let bloc = &bloc[..bloc.find("</pitch>").expect("pitch fermé")];
            let step = bloc
                .split("<step>")
                .nth(1)
                .and_then(|fin| fin.split("</").next())
                .expect("step")
                .to_owned();
            let octave = bloc
                .split("<octave>")
                .nth(1)
                .and_then(|fin| fin.split("</").next())
                .and_then(|texte| texte.trim().parse::<u8>().ok())
                .expect("octave");
            (step, octave)
        })
        .collect()
}

#[test]
fn ottava_exporte_la_hauteur_jouee_en_musicxml() {
    // Le MusicXML écrit la hauteur sonnante (`pitch2xml` corrige l'octave de
    // `ppitch - pitch`) : ré 6 sous `8va` donne `<octave>6</octave>`, la
    // notation reste portée par `<octave-shift>`.
    let score = lire(EXEMPLE);
    let xml = scoretk_musicxml_export::export_musicxml(&score).expect("export MusicXML");
    assert_eq!(
        pitches_musicxml(&xml),
        vec![
            ("C".to_owned(), 5),
            ("D".to_owned(), 6),
            ("E".to_owned(), 6),
            ("F".to_owned(), 5),
        ]
    );
    assert!(xml.contains("<octave-shift"), "pas d'octave-shift :\n{xml}");
}

#[test]
fn ottava_15ma_retire_deux_octaves() {
    // `15ma` (`\ottava 2`) : décalage joué de 24 demi-tons
    // (`ottavaDefault`, `engraving/dom/ottava.h:70`).
    let score = lire("\\ottava 2 d'''4 \\ottava 0 e''4");
    assert_eq!(hauteurs(&score), vec![62, 76]);
    assert_eq!(
        ottavas(&score),
        vec![(
            OttavaType::FifteenthUp,
            Fraction::ZERO,
            Fraction::new(1, 4),
            true,
            true
        )]
    );
}

#[test]
fn ottava_8vb_augmente_la_hauteur_ecrite() {
    // `8vb` (`\ottava -1`) : la note sonne une octave plus bas que sa
    // hauteur écrite, donc celle-ci monte de 12 demi-tons.
    let score = lire("d''4 \\ottava -1 e''4 \\ottava 0 f''4");
    assert_eq!(hauteurs(&score), vec![74, 88, 77]);
    assert_eq!(
        ottavas(&score),
        vec![(
            OttavaType::OctaveDown,
            Fraction::new(1, 4),
            Fraction::new(1, 2),
            true,
            true
        )]
    );
}

#[test]
fn ottava_decale_toutes_les_voix_de_la_portee() {
    // `\ottava` est une propriété du contexte `Staff`
    // (`ly/music-functions-init.ly`) : le décalage couvre la portée entière,
    // pas seulement la voix qui porte la commande. L'ottava porte sur la voix
    // qui la commande, les deux notes de la portée sont décalées.
    let score = lire("<< { \\ottava 1 c'''4 \\ottava 0 } \\\\ { e''4 } >>");
    let mut trie: Vec<u8> = hauteurs(&score);
    trie.sort_unstable();
    // Jouées : do 6 (84) et mi 5 (76) ; écrites : do 5 (72) et mi 4 (64).
    assert_eq!(trie, vec![64, 72]);
}

#[test]
fn ottava_decale_les_agrements() {
    // L'agrément (`\grace`) sonne sous l'ottava : sa hauteur écrite porte le
    // même décalage que la note qu'il orne (l'arène range l'agrément après
    // la note principale, d'où le tri).
    let score = lire("\\ottava 1 \\grace d'''8 e'''4 \\ottava 0 f''4");
    let mut trie: Vec<u8> = hauteurs(&score);
    trie.sort_unstable();
    assert_eq!(trie, vec![74, 76, 77]);
}

#[test]
fn ottava_successive_ferme_le_premier_spanner_ou_le_second_commence() {
    // `\ottava 1` puis `\ottava 2` sans `\ottava 0` : le premier spanner se
    // ferme là où le second commence ; le second, jamais fermé, n'aboutit à
    // aucun spanner et ne décale rien.
    let score = lire("\\ottava 1 d'''4 \\ottava 2 e''''4");
    assert_eq!(hauteurs(&score), vec![74, 100], "ré 5 écrit, mi 7 joué");
    assert_eq!(
        ottavas(&score),
        vec![(
            OttavaType::OctaveUp,
            Fraction::ZERO,
            Fraction::new(1, 4),
            true,
            true
        )]
    );
}

#[test]
fn ottava_jamais_fermee_ne_decale_rien() {
    let score = lire("\\ottava 1 d'''4");
    assert!(ottavas(&score).is_empty(), "aucun spanner");
    assert_eq!(hauteurs(&score), vec![86]);
}

#[test]
fn ottava_de_duree_nulle_ne_decale_rien() {
    // `\ottava 0` au même tick que `\ottava 1` : durée nulle, pas de spanner.
    let score = lire("\\ottava 1 \\ottava 0 d'''4");
    assert!(ottavas(&score).is_empty(), "aucun spanner");
    assert_eq!(hauteurs(&score), vec![86]);
}

#[test]
fn ottava_invisible_decale_quand_meme() {
    // `\once \override OttavaBracket.transparent = ##t` masque le crochet,
    // pas le décalage (`scm/define-grobs.scm:2708`) : la hauteur écrite reste
    // décalée, le spanner est `play` et `visible = false`.
    let score = lire("\\override OttavaBracket.transparent = ##t \\ottava 1 d'''4 \\ottava 0 e''4");
    assert_eq!(hauteurs(&score), vec![74, 76]);
    assert_eq!(
        ottavas(&score),
        vec![(
            OttavaType::OctaveUp,
            Fraction::ZERO,
            Fraction::new(1, 4),
            false,
            true
        )]
    );
}

#[test]
fn sans_ottava_les_hauteurs_ne_changent_pas() {
    let score = lire("d'''4");
    assert!(ottavas(&score).is_empty());
    assert_eq!(hauteurs(&score), vec![86]);
}
