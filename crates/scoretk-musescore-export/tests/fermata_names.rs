// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/types/symnames.cpp` (table `s_symNames`) et de
// `engraving/dom/fermata.cpp` (`setProperty(Pid::PLACEMENT)`, `fermataType`)
// de MuseScore Studio, Copyright (C) MuseScore Limited and others, modifié
// (réécrit en Rust) en 2026.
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

//! Noms SMuFL exacts des points d'orgue écrits dans `<Fermata><subtype>`.
//!
//! MuseScore relit `<subtype>` par `SymNames::symIdByName` : un nom absent
//! de la table `s_symNames` (`engraving/types/symnames.cpp`) devient `noSym`
//! et le point d'orgue est perdu. L'écrivain C++ écrit
//! `SymNames::nameForSymId(item->symId())`
//! (`rw/write/twrite.cpp:1353-1357`), et `Fermata::setProperty(Pid::PLACEMENT)`
//! (`dom/fermata.cpp:158-172`) bascule le suffixe `Above`/`Below` du nom à
//! chaque changement de placement : le nom porte donc toujours le côté
//! effectif. Ce test vérifie, pour chaque forme du modèle et chaque
//! placement (voix paire et impaire, dont le défaut de
//! `Fermata::propertyDefault` diffère), que le nom écrit est exactement
//! celui de la table, que la règle de `<placement>` est inchangée, et que
//! notre lecteur (`scoretk-musescore-import`, `read/notation_names.rs`)
//! relit le même type et le même placement.

use scoretk_core::model::{
    Annotation, ChordRest, Duration, Fermata, FermataType, Fraction, Measure, Note, Part,
    Placement, Score, Segment, SegmentItem, SegmentType, Track,
};
use scoretk_musescore_export::write_mscx;
use scoretk_musescore_import::MsczContainer;

fn lire(mscx: &[u8]) -> Score {
    let container = MsczContainer::from_bytes(mscx).expect("conteneur");
    scoretk_musescore_import::read::read_score(&container).expect("lecture")
}

/// Partition minimale : une partie, une mesure, une ronde par voix jusqu'à
/// `voice`, et le point d'orgue porté par la voix `voice` (0 paire, 1
/// impaire : le défaut de placement de `Fermata::propertyDefault`
/// (`dom/fermata.cpp:193`) en dépend).
fn partition_avec(fermata: Fermata, voice: u8) -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Piano", "Pno."));
    let staff = score.add_staff(part);
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::ONE);
    let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, score.staves.len());
    for index in 0..=voice {
        let track = Track::new(staff, index);
        let mut chord_rest = ChordRest::chord(Duration::whole());
        chord_rest
            .chord_mut()
            .expect("accord")
            .notes
            .push(score.add_note(Note::new(64, 18)));
        segment.set_element(track, SegmentItem::ChordRest(chord_rest));
    }
    segment.add_annotation(Track::new(staff, voice), Annotation::Fermata(fermata));
    measure.add_segment(segment);
    score.add_measure(measure);
    score
}

/// Bloc `<Fermata>` du document écrit.
fn bloc_fermata(xml: &str) -> &str {
    xml.split("<Fermata>")
        .nth(1)
        .and_then(|rest| rest.split("</Fermata>").next())
        .expect("bloc Fermata")
}

/// Type et placement du premier point d'orgue relu.
fn fermata_relue(score: &Score) -> (FermataType, Placement) {
    score
        .measures
        .iter()
        .flat_map(|measure| &measure.segments)
        .flat_map(|segment| &segment.annotations)
        .find_map(|entry| match &entry.annotation {
            Annotation::Fermata(fermata) => Some((fermata.kind, fermata.placement)),
            _ => None,
        })
        .expect("point d'orgue relu")
}

#[test]
fn noms_smufl_exacts_relus_type_et_placement() {
    // (forme du modèle, base du nom) ; les lignes citées sont celles de la
    // forme `Above` puis `Below` dans `engraving/types/symnames.cpp`.
    let formes: &[(FermataType, &str)] = &[
        (FermataType::Normal, "fermata"),               // 1069, 1070
        (FermataType::Short, "fermataShort"),           // 1075, 1076
        (FermataType::Long, "fermataLong"),             // 1071, 1072
        (FermataType::VeryShort, "fermataVeryShort"),   // 1081, 1082
        (FermataType::VeryLong, "fermataVeryLong"),     // 1079, 1080
        (FermataType::LongHenze, "fermataLongHenze"),   // 1073, 1074
        (FermataType::ShortHenze, "fermataShortHenze"), // 1077, 1078
        // `curlewSign` n'a pas de forme suffixée dans la table (:928) : le
        // même nom sert aux deux côtés.
        (FermataType::Curlew, "curlewSign"),
    ];
    for (forme, base) in formes {
        for (placement, suffixe) in [(Placement::Above, "Above"), (Placement::Below, "Below")] {
            for voice in [0u8, 1] {
                let mut fermata = Fermata::new(*forme);
                fermata.placement = placement;
                let ecrit = write_mscx(&partition_avec(fermata, voice)).expect("écriture");
                let bloc = bloc_fermata(&ecrit);
                let attendu = if *forme == FermataType::Curlew {
                    (*base).to_owned()
                } else {
                    format!("{base}{suffixe}")
                };
                assert!(
                    bloc.contains(&format!("<subtype>{attendu}</subtype>")),
                    "le nom écrit doit être exactement `{attendu}` (table `s_symNames`) : {bloc}",
                );
                // Règle `<placement>` inchangée (`Fermata::propertyDefault`,
                // `dom/fermata.cpp:193`) : écrite seulement si elle diffère du
                // défaut de parité de la voix.
                let defaut = if voice % 2 == 1 {
                    Placement::Below
                } else {
                    Placement::Above
                };
                if placement == defaut {
                    assert!(
                        !bloc.contains("<placement>"),
                        "le placement égal au défaut ne s'écrit pas : {bloc}",
                    );
                } else {
                    let etiquette = match placement {
                        Placement::Below => "<placement>below</placement>",
                        Placement::Above => "<placement>above</placement>",
                    };
                    assert!(
                        bloc.contains(etiquette),
                        "un placement contraire au défaut s'écrit : {bloc}",
                    );
                }
                let (forme_relue, placement_relu) = fermata_relue(&lire(ecrit.as_bytes()));
                assert_eq!(
                    forme_relue, *forme,
                    "la relecture de `{attendu}` doit redonner la même forme",
                );
                assert_eq!(
                    placement_relu, placement,
                    "la relecture de `{attendu}` doit redonner le même placement",
                );
            }
        }
    }
}
