// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/types/symnames.cpp` (table `s_symNames`) et de
// `engraving/dom/articulation.cpp` (paires Above/Below, `setUp`) de MuseScore
// Studio, Copyright (C) MuseScore Limited and others, modifié (réécrit en
// Rust) en 2026.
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

//! Noms SMuFL exacts des articulations écrites dans `<subtype>`.
//!
//! MuseScore relit `<subtype>` par `SymNames::symIdByName`
//! (`rw/read460/tread.cpp:1947-1957`) : un nom absent de la table
//! `s_symNames` (`engraving/types/symnames.cpp`) devient `noSym` et
//! l'articulation est perdue à l'affichage. L'écrivain C++ écrit
//! `SymNames::nameForSymId(item->symId())`
//! (`rw/write/twrite.cpp:711-714`), et `Articulation::setUp`
//! (`dom/articulation.cpp:135-160`) bascule le suffixe `Above`/`Below` :
//! tout nom de la table qui existe sous les deux formes porte donc
//! toujours son suffixe. Ce test vérifie, pour chaque type du modèle et
//! chaque sens (`up`), que le nom écrit est exactement celui de la table
//! et que notre lecteur (`scoretk-musescore-import`,
//! `read/notation_names.rs`) le relit avec le même type et le même sens.

use scoretk_core::model::{
    Articulation, ArticulationAnchor, ArticulationType, ChordRest, ChordRestKind, Duration,
    Fraction, Measure, Note, Part, Score, Segment, SegmentItem, SegmentType, Track,
};
use scoretk_musescore_export::write_mscx;
use scoretk_musescore_import::MsczContainer;

fn lire(mscx: &[u8]) -> Score {
    let container = MsczContainer::from_bytes(mscx).expect("conteneur");
    scoretk_musescore_import::read::read_score(&container).expect("lecture")
}

/// Partition minimale : une partie, une mesure d'un temps, un accord
/// portant l'articulation donnée.
fn partition_avec(articulation: Articulation) -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Piano", "Pno."));
    let staff = score.add_staff(part);
    let track = Track::new(staff, 0);
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::ONE);
    let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, score.staves.len());
    let mut chord_rest = ChordRest::chord(Duration::quarter());
    let chord = chord_rest.chord_mut().expect("accord");
    chord.notes.push(score.add_note(Note::new(60, 14)));
    chord.articulations.push(articulation);
    segment.set_element(track, SegmentItem::ChordRest(chord_rest));
    measure.add_segment(segment);
    score.add_measure(measure);
    score
}

/// Bloc `<Articulation>` du document écrit.
fn bloc_articulation(xml: &str) -> &str {
    xml.split("<Articulation>")
        .nth(1)
        .and_then(|rest| rest.split("</Articulation>").next())
        .expect("bloc Articulation")
}

/// Types et sens des articulations relues du premier accord.
fn articulations_relues(score: &Score) -> Vec<(ArticulationType, bool)> {
    score
        .measures
        .iter()
        .flat_map(|measure| &measure.segments)
        .flat_map(|segment| segment.elements())
        .filter_map(|item| match item {
            Some(SegmentItem::ChordRest(chord_rest)) => match &chord_rest.kind {
                ChordRestKind::Chord(chord) => Some(chord),
                ChordRestKind::Rest(_) => None,
            },
            _ => None,
        })
        .flat_map(|chord| chord.articulations.iter())
        .map(|articulation| (articulation.kind.clone(), articulation.up))
        .collect()
}

/// Articulation visible, ancre automatique, sens `up` donné.
fn articulation(kind: ArticulationType, up: bool) -> Articulation {
    Articulation {
        kind,
        anchor: ArticulationAnchor::Auto,
        visible: true,
        up,
        play: true,
        joined: false,
    }
}

/// Un cas de test : l'articulation du modèle, le nom exact attendu dans
/// `<subtype>`, et les types et sens que la relecture du nom doit redonner.
struct Cas {
    articulation: Articulation,
    nom: String,
    relus: Vec<(ArticulationType, bool)>,
}

/// Paires Above/Below de la table `s_symNames` : le sens du glyphe est
/// porté par le suffixe du nom.
fn cas_paires() -> Vec<Cas> {
    // (type du modèle, base du nom) ; les lignes citées sont celles de la
    // forme `Above` puis `Below` dans `engraving/types/symnames.cpp`.
    let paires: &[(ArticulationType, &str)] = &[
        (ArticulationType::Staccato, "articStaccato"), // 723, 724
        (ArticulationType::Staccatissimo, "articStaccatissimo"), // 717, 718
        (ArticulationType::Accent, "articAccent"),     // 697, 698
        (ArticulationType::Marcato, "articMarcato"),   // 703, 704
        (ArticulationType::Tenuto, "articTenuto"),     // 727, 730
        (ArticulationType::Portato, "articTenutoStaccato"), // 731, 732
        (ArticulationType::SoftAccent, "articSoftAccent"), // 709, 710
        (
            ArticulationType::SoftAccentStaccato,
            "articSoftAccentStaccato",
        ), // 711, 712
        (ArticulationType::SoftAccentTenuto, "articSoftAccentTenuto"), // 713, 714
        (
            ArticulationType::SoftAccentTenutoStaccato,
            "articSoftAccentTenutoStaccato",
        ), // 715, 716
        (ArticulationType::Stress, "articStress"),     // 725, 726
        (ArticulationType::Unstress, "articUnstress"), // 733, 734
        (ArticulationType::Spiccato, "articStaccatissimoStroke"), // 719, 720
        (ArticulationType::Fermata, "fermata"),        // 1069, 1070
        (ArticulationType::FermataShort, "fermataShort"), // 1075, 1076
        (ArticulationType::FermataLong, "fermataLong"), // 1071, 1072
        (ArticulationType::FermataVeryShort, "fermataVeryShort"), // 1081, 1082
        (ArticulationType::FermataVeryLong, "fermataVeryLong"), // 1079, 1080
        (ArticulationType::SnapPizzicato, "pluckedSnapPizzicato"), // 2615, 2616
    ];
    let mut cas = Vec::new();
    for (kind, base) in paires {
        for (up, suffixe) in [(true, "Above"), (false, "Below")] {
            // `articPortato` n'existe pas dans la table : le portato y est
            // `articTenutoStaccatoAbove`/`Below` (symnames.cpp:731-732), comme
            // le traduit `Read206::articulationNames2SymId206` (« portato »,
            // rw/read206/read206.cpp:604). Notre lecteur éclate ce nom composé
            // en staccato + tenuto (`splitArticulations`,
            // dom/articulation.cpp:735-752) : c'est sa représentation pivot du
            // portato, le type `Portato` ne survit donc pas au nom seul.
            let relus = match kind {
                ArticulationType::Portato => vec![
                    (ArticulationType::Staccato, up),
                    (ArticulationType::Tenuto, up),
                ],
                _ => vec![(kind.clone(), up)],
            };
            cas.push(Cas {
                articulation: articulation(kind.clone(), up),
                nom: format!("{base}{suffixe}"),
                relus,
            });
        }
    }
    cas
}

/// Noms de la table sans forme suffixée : le même nom sert aux deux sens et
/// le sens ne peut pas être porté par le nom. Il passe par `<anchor>` ; le
/// champ `up` du modèle ne survit pas à la relecture du nom seul (le lecteur
/// tire `up` du seul suffixe) : la perte est documentée ici, pas comblée en
/// inventant un nom suffixé absent de la table.
fn cas_noms_seuls() -> Vec<Cas> {
    let seuls: &[(ArticulationType, &str)] = &[
        (ArticulationType::BreathMark, "breathMarkComma"), // 798
        (ArticulationType::Caesura, "caesura"),            // 812
        (ArticulationType::UpBow, "stringsUpBow"),         // 2777
        (ArticulationType::DownBow, "stringsDownBow"),     // 2752
        (ArticulationType::Harmonic, "stringsHarmonic"),   // 2759
        (ArticulationType::Open, "brassMuteOpen"),         // 793
        (ArticulationType::Stopped, "brassMuteClosed"),    // 791
    ];
    let mut cas = Vec::new();
    for (kind, nom) in seuls {
        for up in [true, false] {
            cas.push(Cas {
                articulation: articulation(kind.clone(), up),
                nom: (*nom).to_owned(),
                // Le sens relu retombe toujours sur vrai, celui du nom sans
                // suffixe (`split_anchor` rend `Auto`).
                relus: vec![(kind.clone(), true)],
            });
        }
    }
    cas
}

/// `Other(name)` : le nom porté par le modèle est écrit tel quel, son
/// suffixe porte le sens (`articLaissezVibrerAbove`/`Below`,
/// symnames.cpp:701-702).
fn cas_other() -> Vec<Cas> {
    let mut cas = Vec::new();
    for (nom, up) in [
        ("articLaissezVibrerAbove", true),
        ("articLaissezVibrerBelow", false),
    ] {
        cas.push(Cas {
            articulation: articulation(ArticulationType::Other(nom.to_owned()), up),
            nom: nom.to_owned(),
            relus: vec![(ArticulationType::Other(nom.to_owned()), up)],
        });
    }
    cas
}

#[test]
fn noms_smufl_exacts_relus_au_meme_type_et_sens() {
    for cas in cas_paires()
        .into_iter()
        .chain(cas_noms_seuls())
        .chain(cas_other())
    {
        let ecrit = write_mscx(&partition_avec(cas.articulation.clone())).expect("écriture");
        let bloc = bloc_articulation(&ecrit);
        assert!(
            bloc.contains(&format!("<subtype>{}</subtype>", cas.nom)),
            "le nom écrit doit être exactement `{}` (table `s_symNames`) : {bloc}",
            cas.nom,
        );
        let relus = articulations_relues(&lire(ecrit.as_bytes()));
        assert_eq!(
            relus, cas.relus,
            "la relecture de `{}` doit redonner le même type et le même sens",
            cas.nom,
        );
    }
}

#[test]
fn sens_sans_suffixe_passe_par_anchor() {
    // `breathMarkComma` n'a pas de forme suffixée (symnames.cpp:798) : le
    // sens ne peut pas être porté par le nom, il passe par `<anchor>`
    // (`Pid::ARTICULATION_ANCHOR`, `dom/articulation.h:59`). Un ancrage
    // explicite survit à la relecture ; le champ `up` du modèle, lui, ne
    // survit pas (documenté, pas inventé).
    let articulation = Articulation {
        kind: ArticulationType::BreathMark,
        anchor: ArticulationAnchor::Down,
        visible: true,
        up: false,
        play: true,
        joined: false,
    };
    let ecrit = write_mscx(&partition_avec(articulation)).expect("écriture");
    let bloc = bloc_articulation(&ecrit);
    assert!(
        bloc.contains("<subtype>breathMarkComma</subtype>"),
        "pas de suffixe inventé : {bloc}"
    );
    assert!(
        bloc.contains("<anchor>1</anchor>"),
        "le sens passe par <anchor> : {bloc}"
    );
    let relue = lire(ecrit.as_bytes());
    let (kind, up) = articulations_relues(&relue)
        .first()
        .cloned()
        .expect("relue");
    assert_eq!(kind, ArticulationType::BreathMark);
    assert!(up, "le champ `up` du modèle ne survit pas au nom seul : la relecture retombe sur vrai, le sens ne vit que dans `<anchor>`");
    let anchor = relue
        .measures
        .iter()
        .flat_map(|measure| &measure.segments)
        .flat_map(|segment| segment.elements())
        .filter_map(|item| match item {
            Some(SegmentItem::ChordRest(chord_rest)) => match &chord_rest.kind {
                ChordRestKind::Chord(chord) => Some(chord),
                ChordRestKind::Rest(_) => None,
            },
            _ => None,
        })
        .flat_map(|chord| chord.articulations.iter())
        .map(|articulation| articulation.anchor)
        .next()
        .expect("ancre");
    assert_eq!(anchor, ArticulationAnchor::Down);
}
