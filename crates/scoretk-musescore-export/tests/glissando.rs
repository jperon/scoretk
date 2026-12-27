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

//! Placement des moitiés de glissando dans le `.mscx` écrit.
//!
//! `TWrite::writeProperties(const Note*)`
//! (`engraving/rw/write/twrite.cpp:2384-2390`) écrit chaque moitié de
//! glissando DANS la note d'ancrage de son extrémité, après les hauteurs et
//! les liaisons de prolongation : d'abord celles qui partent de la note
//! (`spannerFor`), puis celles qui y arrivent (`spannerBack`), comme dans
//! `tests/corpus/v4/copypaste_parts.mscx:402-428`. MuseScore 4.7.4 perd un
//! glissando écrit au niveau de la `<voice>`.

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

/// Ancres (tick, piste) de départ et d'arrivée des glissandos, triées pour
/// comparer indépendamment de l'ordre de l'arène.
fn ancres_glissandos(score: &Score) -> Vec<(Ancre, Ancre)> {
    let mut ancres: Vec<_> = score
        .spanners
        .iter()
        .filter(|spanner| matches!(spanner.kind, SpannerType::Glissando))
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
            attributs.push((attribut.key.0.to_owned(), String::from(valeur)));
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

/// Une moitié de glissando telle qu'écrite.
struct Moitie {
    /// Nom de l'élément qui la contient directement.
    conteneur: String,
    /// Vrai pour la moitié de départ (`<next>`).
    depart: bool,
    /// Hauteur de la note qui la contient, s'il y en a une.
    pitch: Option<String>,
    /// Vrai si la moitié suit la hauteur de sa note.
    apres_hauteur: bool,
    /// Valeurs de `<measures>` et `<fractions>` de la `<location>`.
    measures: Option<String>,
    fractions: Option<String>,
}

/// Recherche chaque moitié de `<Spanner type="Glissando">`, avec son
/// conteneur direct.
fn collecter_moities(noeud: &Noeud, sortie: &mut Vec<Moitie>) {
    for (rang, enfant) in noeud.enfants.iter().enumerate() {
        if enfant.nom == "Spanner" && enfant.attribut("type") == Some("Glissando") {
            let sens = enfant
                .enfant("next")
                .or_else(|| enfant.enfant("prev"))
                .expect("une moitié porte son sens");
            let location = sens.enfant("location");
            sortie.push(Moitie {
                conteneur: noeud.nom.clone(),
                depart: enfant.enfant("next").is_some(),
                pitch: noeud.enfant("pitch").map(|p| p.texte.clone()),
                apres_hauteur: noeud
                    .enfants
                    .iter()
                    .position(|petit| petit.nom == "pitch")
                    .is_some_and(|hauteur| rang > hauteur),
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

/// Moitiés de glissando du `.mscx` écrit.
fn moities(ecrit: &str) -> Vec<Moitie> {
    let arbre = dom(ecrit);
    let mut moities = Vec::new();
    collecter_moities(&arbre, &mut moities);
    assert!(
        !moities.is_empty(),
        "le fichier écrit doit porter des glissandos"
    );
    moities
}

/// Relit l'écrit et vérifie que les glissandos ne changent ni en nombre ni
/// en ancres, et que l'export MusicXML de la relecture est identique au
/// direct.
fn rien_perdu(partition: &Score, ecrit: &str, ancres_avant: &[(Ancre, Ancre)]) {
    let relu = lire(ecrit.as_bytes());
    assert_eq!(
        ancres_glissandos(&relu),
        ancres_avant,
        "les glissandos relus doivent garder leurs ticks et leurs pistes"
    );
    let direct = scoretk_musicxml_export::export_musicxml(partition).expect("export direct");
    let retour = scoretk_musicxml_export::export_musicxml(&relu).expect("export retour");
    assert_eq!(direct, retour, "l'aller-retour ne doit rien perdre");
}

/// Le glissando de `copypaste_parts` relie deux accords d'une même mesure :
/// la moitié de départ, avec `<next><location><fractions>1/4</fractions>`,
/// doit s'écrire dans la `<Note>` de départ (après sa hauteur), et la
/// moitié d'arrivée avec `<prev><fractions>-1/4</fractions>` dans celle
/// d'arrivée — l'exemple réel du corpus
/// (`tests/corpus/v4/copypaste_parts.mscx:402-428`). `testExcludeInvisibleElements`
/// et `layout_elements` (lu en 3.x) suivent la même règle : le nombre de
/// glissandos relus ne diminue pas.
#[test]
fn glissando_dans_les_notes_meme_mesure() {
    for (version, nom, attendus) in [
        ("v4", "copypaste_parts.mscx", 2usize),
        ("v4", "testExcludeInvisibleElements.mscx", 4),
        ("v3", "layout_elements.mscx", 4),
    ] {
        let source = corpus(version, nom);
        let partition = lire(&source);
        let ancres = ancres_glissandos(&partition);
        let ecrit = scoretk_musescore_export::write_mscx(&partition).expect("écriture");
        let moities = moities(&ecrit);
        assert_eq!(
            moities.len(),
            attendus,
            "{nom} : deux moitiés par glissando"
        );
        for moitie in &moities {
            assert_eq!(
                moitie.conteneur, "Note",
                "{nom} : une moitié de glissando doit s'écrire dans une note"
            );
            assert!(
                moitie.apres_hauteur,
                "{nom} : la moitié doit suivre la hauteur de sa note"
            );
        }
        assert!(
            moities.iter().any(|moitie| moitie.depart
                && moitie.measures.is_none()
                && moitie.fractions.as_deref() == Some("1/4")),
            "{nom} : la moitié de départ doit porter <next> avec <fractions>1/4</fractions>"
        );
        assert!(
            moities.iter().any(|moitie| !moitie.depart
                && moitie.measures.is_none()
                && moitie.fractions.as_deref() == Some("-1/4")),
            "{nom} : la moitié d'arrivée doit porter <prev> avec <fractions>-1/4</fractions>"
        );
        rien_perdu(&partition, &ecrit, &ancres);
    }
}

/// Partition minimale : un glissando d'un accord de deux notes (do-mi) vers
/// la mesure suivante. La note de départ doit être la plus haute de l'accord
/// (`Glissando::guessInitialNote`, `dom/glissando.cpp:263-275` : la note
/// supérieure), et la `<location>` doit porter `<measures>` et
/// `<fractions>` (`TWrite::write(const Location*)`,
/// `write/twrite.cpp:2355-2368`).
#[test]
fn glissando_mesure_suivante_et_accord() {
    let source = br#"<?xml version="1.0" encoding="UTF-8"?>
<museScore version="4.70">
  <programVersion>4.7.4</programVersion>
  <programRevision></programRevision>
  <Score>
    <Division>480</Division>
    <Part id="1">
      <Instrument>
        <Channel>
          <program value="0"/>
        </Channel>
      </Instrument>
      <Staff id="1">
        <StaffType group="pitched">
          <name>stdNormal</name>
        </StaffType>
        <defaultClef>G</defaultClef>
      </Staff>
    </Part>
    <Staff id="1">
      <Measure>
        <voice>
          <Chord>
            <durationType>half</durationType>
            <Note>
              <pitch>60</pitch>
              <tpc>14</tpc>
              <Spanner type="Glissando">
                <Glissando>
                  <subtype>0</subtype>
                  <lineStyle>solid</lineStyle>
                  <text>gliss.</text>
                </Glissando>
                <next>
                  <location>
                    <measures>1</measures>
                    <fractions>1/2</fractions>
                  </location>
                </next>
              </Spanner>
            </Note>
            <Note>
              <pitch>64</pitch>
              <tpc>18</tpc>
            </Note>
          </Chord>
          <Chord>
            <durationType>half</durationType>
            <Note>
              <pitch>65</pitch>
              <tpc>20</tpc>
            </Note>
          </Chord>
        </voice>
      </Measure>
      <Measure>
        <voice>
          <Rest>
            <durationType>half</durationType>
          </Rest>
          <Chord>
            <durationType>half</durationType>
            <Note>
              <pitch>67</pitch>
              <tpc>15</tpc>
              <Spanner type="Glissando">
                <prev>
                  <location>
                    <measures>-1</measures>
                    <fractions>-1/2</fractions>
                  </location>
                </prev>
              </Spanner>
            </Note>
          </Chord>
        </voice>
      </Measure>
    </Staff>
  </Score>
</museScore>"#;
    let partition = lire(source);
    let ancres = ancres_glissandos(&partition);
    assert_eq!(ancres.len(), 1, "une seule liaison de glissando");
    let ecrit = scoretk_musescore_export::write_mscx(&partition).expect("écriture");
    let moities = moities(&ecrit);
    assert_eq!(moities.len(), 2, "deux moitiés");
    let depart = moities
        .iter()
        .find(|moitie| moitie.depart)
        .expect("une moitié de départ");
    assert_eq!(depart.conteneur, "Note");
    assert_eq!(
        depart.pitch.as_deref(),
        Some("64"),
        "la note de départ doit être la plus haute de l'accord, pas le do"
    );
    assert_eq!(depart.measures.as_deref(), Some("1"));
    assert_eq!(depart.fractions.as_deref(), Some("1/2"));
    let arrivee = moities
        .iter()
        .find(|moitie| !moitie.depart)
        .expect("une moitié d'arrivée");
    assert_eq!(arrivee.conteneur, "Note");
    assert_eq!(arrivee.pitch.as_deref(), Some("67"));
    assert_eq!(arrivee.measures.as_deref(), Some("-1"));
    assert_eq!(arrivee.fractions.as_deref(), Some("-1/2"));
    rien_perdu(&partition, &ecrit, &ancres);
}

/// Extrémité sur silence : le modèle porte un glissando dont l'arrivée
/// tombe sur un `<Rest>`, qui n'a aucune note pour ancrer la moitié. Celle-ci
/// reste alors au niveau de la voix, mais les deux moitiés restent écrites :
/// aucun `<Spanner>` à moitié écrit, aucun glissando perdu à la relecture.
#[test]
fn glissando_extremite_sur_silence() {
    let source = br#"<?xml version="1.0" encoding="UTF-8"?>
<museScore version="4.70">
  <programVersion>4.7.4</programVersion>
  <programRevision></programRevision>
  <Score>
    <Division>480</Division>
    <Part id="1">
      <Instrument>
        <Channel>
          <program value="0"/>
        </Channel>
      </Instrument>
      <Staff id="1">
        <StaffType group="pitched">
          <name>stdNormal</name>
        </StaffType>
        <defaultClef>G</defaultClef>
      </Staff>
    </Part>
    <Staff id="1">
      <Measure>
        <voice>
          <Chord>
            <durationType>quarter</durationType>
            <Note>
              <pitch>60</pitch>
              <tpc>14</tpc>
              <Spanner type="Glissando">
                <Glissando>
                  <subtype>0</subtype>
                  <lineStyle>solid</lineStyle>
                  <text>gliss.</text>
                </Glissando>
                <next>
                  <location>
                    <fractions>1/4</fractions>
                  </location>
                </next>
              </Spanner>
            </Note>
          </Chord>
          <Spanner type="Glissando">
            <prev>
              <location>
                <fractions>-1/4</fractions>
              </location>
            </prev>
          </Spanner>
          <Rest>
            <durationType>quarter</durationType>
          </Rest>
          <Chord>
            <durationType>half</durationType>
            <Note>
              <pitch>67</pitch>
              <tpc>15</tpc>
            </Note>
          </Chord>
        </voice>
      </Measure>
    </Staff>
  </Score>
</museScore>"#;
    let partition = lire(source);
    let ancres = ancres_glissandos(&partition);
    assert_eq!(ancres.len(), 1, "une seule liaison de glissando");
    let ecrit = scoretk_musescore_export::write_mscx(&partition).expect("écriture");
    let moities = moities(&ecrit);
    assert_eq!(moities.len(), 2, "aucune moitié ne doit disparaître");
    let dans_note = moities
        .iter()
        .filter(|moitie| moitie.conteneur == "Note")
        .count();
    let hors_note = moities
        .iter()
        .filter(|moitie| moitie.conteneur != "Note")
        .count();
    assert_eq!(dans_note, 1, "la moitié de départ reste dans la note");
    assert_eq!(
        hors_note, 1,
        "la moitié sans note hôte reste écrite, sans ancre inventée"
    );
    assert!(
        moities.iter().any(|moitie| moitie.depart
            && moitie.conteneur == "Note"
            && moitie.pitch.as_deref() == Some("60")
            && moitie.fractions.as_deref() == Some("1/4")),
        "la moitié de départ porte <next> avec <fractions>1/4</fractions>"
    );
    assert!(
        moities
            .iter()
            .any(|moitie| !moitie.depart && moitie.conteneur == "voice"),
        "la moitié d'arrivée, sans note, reste au niveau de la voix"
    );
    rien_perdu(&partition, &ecrit, &ancres);
}

/// Cas dégénéré lu depuis LilyPond (`{ c'4\glissando g' }`) : le lecteur
/// LilyPond place l'événement `\glissando` avant l'accord qui le porte, si
/// bien que la liaison se referme sur l'accord de départ et que ses deux
/// extrémités tombent au même tick (`start.tick == end.tick`). La `<location>`
/// reste vide, mais les deux moitiés s'écrivent dans la note, la moitié de
/// départ (`spannerFor`) avant celle d'arrivée (`spannerBack`) : aucun
/// glissando n'est perdu.
#[test]
fn glissando_degenere_sans_perte() {
    let source = br#"<?xml version="1.0" encoding="UTF-8"?>
<museScore version="4.70">
  <programVersion>4.7.4</programVersion>
  <programRevision></programRevision>
  <Score>
    <Division>480</Division>
    <Part id="1">
      <Instrument>
        <Channel>
          <program value="0"/>
        </Channel>
      </Instrument>
      <Staff id="1">
        <StaffType group="pitched">
          <name>stdNormal</name>
        </StaffType>
        <defaultClef>G</defaultClef>
      </Staff>
    </Part>
    <Staff id="1">
      <Measure len="1/2">
        <voice>
          <Spanner type="Glissando">
            <Glissando>
              <subtype>0</subtype>
              <lineStyle>solid</lineStyle>
              <text></text>
            </Glissando>
            <next>
              <location/>
            </next>
          </Spanner>
          <Spanner type="Glissando">
            <prev>
              <location/>
            </prev>
          </Spanner>
          <Chord>
            <durationType>quarter</durationType>
            <Note>
              <pitch>60</pitch>
              <tpc>14</tpc>
            </Note>
          </Chord>
          <Chord>
            <durationType>quarter</durationType>
            <Note>
              <pitch>67</pitch>
              <tpc>15</tpc>
            </Note>
          </Chord>
        </voice>
      </Measure>
    </Staff>
  </Score>
</museScore>"#;
    let partition = lire(source);
    let ancres = ancres_glissandos(&partition);
    assert_eq!(
        ancres.len(),
        1,
        "une seule liaison de glissando, même dégénérée"
    );
    assert_eq!(
        ancres[0].0, ancres[0].1,
        "les deux extrémités tombent au même tick"
    );
    let ecrit = scoretk_musescore_export::write_mscx(&partition).expect("écriture");
    let moities = moities(&ecrit);
    assert_eq!(moities.len(), 2, "aucune moitié ne doit disparaître");
    for moitie in &moities {
        assert_eq!(moitie.conteneur, "Note");
        assert_eq!(
            moitie.pitch.as_deref(),
            Some("60"),
            "les deux extrémités s'écrivent dans la note de leur tick commun"
        );
    }
    assert!(
        moities[0].depart,
        "la moitié de départ (spannerFor) précède celle d'arrivée (spannerBack)"
    );
    assert!(!moities[1].depart);
    rien_perdu(&partition, &ecrit, &ancres);
}
