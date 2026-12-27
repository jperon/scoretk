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

//! Placement des moitiés de liaisons d'expression dans le `.mscx` écrit.
//!
//! `TWrite::writeProperties(const ChordRest*)`
//! (`engraving/rw/write/twrite.cpp:1135-1155`) écrit chaque moitié de liaison
//! DANS l'accord ou le silence de son extrémité, après la durée et avant les
//! notes ; tous les autres spanners restent au niveau de la `<voice>`
//! (`TWrite::writeSegments`, condition `!s->isSlur()`, `twrite.cpp:3568` et
//! `:3579`). MuseScore 4.7.4 perd une liaison écrite au niveau de la voix.

use std::fs;
use std::path::Path;

use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;

use scoretk_core::model::{Score, SpannerType};
use scoretk_musescore_import::MsczContainer;

fn lire(mscx: &[u8]) -> Score {
    let container = MsczContainer::from_bytes(mscx).expect("conteneur");
    scoretk_musescore_import::read::read_score(&container).expect("lecture")
}

fn corpus(version: &str, nom: &str) -> Vec<u8> {
    let racine = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("tests")
        .join("corpus")
        .join(version);
    fs::read(racine.join(nom)).expect("fichier du corpus")
}

/// Ancre d'une extrémité : numérateur et dénominateur du tick, piste brute.
type Ancre = (i64, i64, u32);

/// Ancres (tick, piste) de départ et d'arrivée des liaisons d'expression,
/// triées pour comparer indépendamment de l'ordre de l'arène.
fn ancres_liaisons(score: &Score) -> Vec<(Ancre, Ancre)> {
    let mut ancres: Vec<_> = score
        .spanners
        .iter()
        .filter(|spanner| matches!(spanner.kind, SpannerType::Slur))
        .map(|spanner| {
            (
                (
                    spanner.start.tick.numerator(),
                    spanner.start.tick.denominator(),
                    spanner.start.track.raw(),
                ),
                (
                    spanner.end.tick.numerator(),
                    spanner.end.tick.denominator(),
                    spanner.end.track.raw(),
                ),
            )
        })
        .collect();
    ancres.sort();
    ancres
}

/// Nœud XML minimal, pour localiser les `<Spanner>` écrits.
struct Noeud {
    nom: String,
    attributs: Vec<(String, String)>,
    enfants: Vec<Noeud>,
    texte: String,
}

impl Noeud {
    fn new(event: &BytesStart<'_>) -> Self {
        let mut attributs = Vec::new();
        for attribut in event.attributes() {
            let attribut = attribut.expect("attribut");
            let valeur = attribut
                .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                .unwrap_or_default();
            attributs.push((
                attribut.key.0.to_owned(),
                String::from_utf8_lossy(valeur.as_bytes()).into_owned(),
            ));
        }
        Self {
            nom: event.name().as_ref().to_owned(),
            attributs,
            enfants: Vec::new(),
            texte: String::new(),
        }
    }

    fn attribut(&self, nom: &str) -> Option<&str> {
        self.attributs
            .iter()
            .find(|(cle, _)| cle == nom)
            .map(|(_, valeur)| valeur.as_str())
    }

    fn enfant(&self, nom: &str) -> Option<&Noeud> {
        self.enfants.iter().find(|enfant| enfant.nom == nom)
    }
}

/// Analyse le `.mscx` écrit en un arbre.
fn dom(xml: &str) -> Noeud {
    let mut reader = Reader::from_str(xml);
    let mut racine = Noeud {
        nom: String::new(),
        attributs: Vec::new(),
        enfants: Vec::new(),
        texte: String::new(),
    };
    let mut pile: Vec<Noeud> = Vec::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(event)) => pile.push(Noeud::new(&event)),
            Ok(Event::Empty(event)) => {
                let noeud = Noeud::new(&event);
                pile.last_mut().unwrap_or(&mut racine).enfants.push(noeud);
            }
            Ok(Event::Text(event)) => {
                if let Some(parent) = pile.last_mut() {
                    let raw = event.xml10_content();
                    parent.texte = quick_xml::escape::unescape(&raw)
                        .map(|text| text.into_owned())
                        .unwrap_or_else(|_| raw.into_owned());
                }
            }
            Ok(Event::End(_)) => {
                let noeud = pile.pop().expect("fin sans début");
                pile.last_mut().unwrap_or(&mut racine).enfants.push(noeud);
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(error) => panic!("`.mscx` illisible : {error}"),
        }
    }
    racine
}

/// Une moitié de spanner telle qu'écrite.
struct Moitie {
    /// Nom de l'élément qui la contient directement.
    conteneur: String,
    /// Type du spanner (`Slur`, `Glissando`, …).
    kind: String,
    /// Vrai pour la moitié de départ (`<next>`).
    depart: bool,
    /// Nombre de `<Note>` directement contenues par le conteneur.
    notes: usize,
    /// Vrai si la moitié précède la première note de son conteneur.
    avant_les_notes: bool,
    /// Valeurs de `<measures>` et `<fractions>` de la `<location>`.
    measures: Option<String>,
    fractions: Option<String>,
}

/// Recherche chaque moitié de `<Spanner>` de l'arbre, avec son conteneur
/// direct.
fn collecter_moities(noeud: &Noeud, sortie: &mut Vec<Moitie>) {
    let premiere_note = noeud.enfants.iter().position(|enfant| enfant.nom == "Note");
    for (rang, enfant) in noeud.enfants.iter().enumerate() {
        if enfant.nom == "Spanner" {
            let sens = enfant
                .enfant("next")
                .or_else(|| enfant.enfant("prev"))
                .expect("une moitié porte son sens");
            let location = sens.enfant("location");
            sortie.push(Moitie {
                conteneur: noeud.nom.clone(),
                kind: enfant.attribut("type").expect("type du spanner").to_owned(),
                depart: enfant.enfant("next").is_some(),
                notes: noeud
                    .enfants
                    .iter()
                    .filter(|petit| petit.nom == "Note")
                    .count(),
                avant_les_notes: premiere_note.is_none_or(|note| rang < note),
                measures: location
                    .and_then(|l| l.enfant("measures"))
                    .map(|m| m.texte.clone()),
                fractions: location
                    .and_then(|l| l.enfant("fractions"))
                    .map(|f| f.texte.clone()),
            });
        }
        collecter_moities(enfant, sortie);
    }
}

/// Moitiés de liaisons d'expression du `.mscx` écrit.
fn moities_liaisons(ecrit: &str) -> Vec<Moitie> {
    let arbre = dom(ecrit);
    let mut moities = Vec::new();
    collecter_moities(&arbre, &mut moities);
    moities
        .into_iter()
        .filter(|moitie| moitie.kind == "Slur")
        .collect()
}

/// Vérifie que toutes les moitiés d'un écrit sont dans un accord ou un
/// silence, avant leurs notes, et retourne ces moitiés.
fn dans_leurs_accords(ecrit: &str) -> Vec<Moitie> {
    let moities = moities_liaisons(ecrit);
    assert!(
        !moities.is_empty(),
        "le fichier écrit doit porter des liaisons d'expression"
    );
    for moitie in &moities {
        assert!(
            moitie.conteneur == "Chord" || moitie.conteneur == "Rest",
            "une moitié de liaison doit s'écrire dans un accord ou un silence, pas dans <{}>",
            moitie.conteneur
        );
        assert!(
            moitie.avant_les_notes,
            "une moitié de liaison doit précéder les notes de son accord"
        );
    }
    moities
}

/// Relit l'écrit et vérifie que les liaisons ne changent ni en nombre ni en
/// ancres, et que l'export MusicXML de la relecture est identique au direct.
fn rien_perdu(partition: &Score, ecrit: &str, ancres_avant: &[(Ancre, Ancre)]) {
    let relu = lire(ecrit.as_bytes());
    assert_eq!(
        ancres_liaisons(&relu),
        ancres_avant,
        "les liaisons relues doivent garder leurs ticks et leurs pistes"
    );
    let direct = scoretk_musicxml_export::export_musicxml(partition).expect("export direct");
    let retour = scoretk_musicxml_export::export_musicxml(&relu).expect("export retour");
    assert_eq!(direct, retour, "l'aller-retour ne doit rien perdre");
}

/// La liaison de `copypaste_parts` couvre deux accords de la même mesure :
/// la moitié de départ, avec `<next><location><fractions>1/4</fractions>`,
/// doit s'écrire dans le `<Chord>` de départ (avant ses `<Note>`), et la
/// moitié d'arrivée avec `<prev><fractions>-1/4</fractions>` dans celui
/// d'arrivée — l'exemple réel du corpus
/// (`tests/corpus/v4/copypaste_parts.mscx:147-175`).
#[test]
fn liaison_dans_laccord_meme_mesure() {
    let source = corpus("v4", "copypaste_parts.mscx");
    let partition = lire(&source);
    let ancres = ancres_liaisons(&partition);
    let ecrit = scoretk_musescore_export::write_mscx(&partition).expect("écriture");
    let moities = dans_leurs_accords(&ecrit);
    assert!(
        moities.iter().any(|moitie| moitie.depart
            && moitie.measures.is_none()
            && moitie.fractions.as_deref() == Some("1/4")),
        "la moitié de départ doit porter <next> avec <fractions>1/4</fractions>"
    );
    assert!(
        moities.iter().any(|moitie| !moitie.depart
            && moitie.measures.is_none()
            && moitie.fractions.as_deref() == Some("-1/4")),
        "la moitié d'arrivée doit porter <prev> avec <fractions>-1/4</fractions>"
    );
    rien_perdu(&partition, &ecrit, &ancres);

    // Cas non concerné : les autres spanners restent au niveau de la voix
    // (`!s->isSlur()`), sans changer d'un octet de place. Les liaisons de
    // prolongation (`Tie`) et les glissandos restent, eux, dans les notes.
    let arbre = dom(&ecrit);
    let mut toutes = Vec::new();
    collecter_moities(&arbre, &mut toutes);
    for moitie in toutes {
        match moitie.kind.as_str() {
            "Slur" | "Tie" | "Glissando" => {}
            _ => assert_eq!(
                moitie.conteneur, "voice",
                "seules les liaisons d'expression entrent dans les accords"
            ),
        }
    }
}

/// `moonlight` (lu en 3.x) porte une liaison d'une mesure à l'autre et une
/// liaison ancrée à un accord de deux notes : la moitié doit porter
/// `<measures>1</measures><fractions>3/4</fractions>` dans l'accord de
/// départ (`TWrite::write(const Location*)`, `twrite.cpp:2355-2368`).
#[test]
fn liaison_mesure_suivante_et_accord() {
    let source = corpus("v3", "moonlight.mscx");
    let partition = lire(&source);
    let ancres = ancres_liaisons(&partition);
    let ecrit = scoretk_musescore_export::write_mscx(&partition).expect("écriture");
    let moities = dans_leurs_accords(&ecrit);
    assert!(
        moities.iter().any(|moitie| moitie.depart
            && moitie.measures.as_deref() == Some("1")
            && moitie.fractions.as_deref() == Some("3/4")),
        "une liaison vers la mesure suivante doit écrire <measures> et <fractions>"
    );
    assert!(
        moities
            .iter()
            .any(|moitie| !moitie.depart
                && moitie.measures.as_deref() == Some("-1")
                && moitie.fractions.as_deref() == Some("-3/4")),
        "la moitié d'arrivée doit porter le miroir <measures>-1</measures><fractions>-3/4</fractions>"
    );
    assert!(
        moities
            .iter()
            .any(|moitie| moitie.conteneur == "Chord" && moitie.notes >= 2),
        "une liaison ancrée à un accord de plusieurs notes reste dans l'accord"
    );
    rien_perdu(&partition, &ecrit, &ancres);
}

/// `changevisibility` termine une liaison sur un silence : la moitié
/// d'arrivée doit s'écrire dans le `<Rest>`, comme le fait MuseScore
/// (`TWrite::write(const Rest*)` appelle `writeProperties(ChordRest*)`,
/// `twrite.cpp:2648` ; exemple `tests/corpus/v4/changevisibility.mscx:206`).
#[test]
fn liaison_darrivee_sur_silence() {
    let source = corpus("v4", "changevisibility.mscx");
    let partition = lire(&source);
    let ancres = ancres_liaisons(&partition);
    let ecrit = scoretk_musescore_export::write_mscx(&partition).expect("écriture");
    let moities = dans_leurs_accords(&ecrit);
    assert!(
        moities.iter().any(|moitie| moitie.conteneur == "Rest"
            && !moitie.depart
            && moitie.fractions.as_deref() == Some("-1/8")),
        "la moitié d'arrivée sur un silence doit s'écrire dans le <Rest>"
    );
    rien_perdu(&partition, &ecrit, &ancres);
}
