// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original : tests réduits des pertes restantes de
// l'aller-retour MEI (bilan `docs/agents/mei-bilan.md` §7). Rédigé en Rust en
// 2026, sans code C++ distribué.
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

use std::collections::HashSet;

use scoretk::model::inventory::{
    compare, compare_with_kinds, inventory, InventoryItem, LayerInventory,
};
use scoretk::model::{ChordRestKind, DurationType, Layers, StaffId, Track, TremoloKind};
use scoretk::{read, write, Format, Options};

/// Normalisation de la mesure, pas de l'export (`mei-bilan.md` §2 et §7).
///
/// Une armure ou une mesure est une propriété de la **portée**, pas de la
/// voix : MEI 5.1 la porte sur `<scoreDef>`/`<staffDef>` (`@keysig` : RNG
/// `mei-all-5.1.rng:20980` ; `@meter.count`/`@meter.unit`/`@meter.sym` :
/// `:21671`, `:21681`, `:21691` ; `format-ref/mei.md` §4). Le lecteur
/// LilyPond crée une signature par voix : compter les deux comme deux faits
/// sur-représente la source. Une transposition de lecture `chromatic: 0` est
/// l'identité : `att.transposition` ne porte que l'intervalle
/// écrit → sonant (`mei-all-5.1.rng:23262-23274`, `format-ref/mei.md` §4),
/// il n'existe pas d'attribut MEI « lecture seule », et un écart nul ne
/// change aucune hauteur.
fn normalized(inv: &LayerInventory) -> LayerInventory {
    let mut seen = HashSet::new();
    let mut items = Vec::new();
    for item in &inv.items {
        let key = (
            item.layer.bits(),
            format!("{:?}", item.tick),
            item.staff,
            item.kind,
            item.value.clone(),
        );
        let signature = matches!(item.kind, "key-sig" | "time-sig");
        let identity = is_identity_playback(item);
        if (signature && !seen.insert(key)) || identity {
            continue;
        }
        items.push(item.clone());
    }
    LayerInventory { items }
}

fn is_identity_playback(item: &InventoryItem) -> bool {
    item.kind == "playback-transposition" && item.value.contains("chromatic: 0")
}

/// Deux voix sur une même portée, chacune avec sa propre signature : le
/// lecteur LilyPond crée donc deux `key-sig`/`time-sig` au même tick et sur la
/// même portée. Les deux `\score` (gravure et MIDI) ont le même `\transpose`,
/// ce qui donne une transposition de lecture `chromatic: 0` (identité).
const TWO_VOICES: &str = r#"\version "2.24.0"
musique = {
  <<
    \new Staff = "sa" <<
      \new Voice = "s" { \key c \major \time 3/4 c4 d e }
      \new Voice = "a" { \key c \major \time 3/4 c4 d e }
    >>
  >>
}
\score { \transpose g e \musique \layout { } }
\score { \transpose g e \unfoldRepeats \musique \midi { } }
"#;

/// `\repeat tremolo` porte deux genres `Start`/`Stop` sur les deux accords
/// d'une même mesure. Le modèle LilyPond ne pose pas le drapeau
/// `tremolo_two_chord`, mais le genre suffit à distinguer le trémolo à deux
/// accords du trémolo simple.
const TWO_NOTE_TREMOLO: &str = r#"\version "2.24.0"
\score {
  \fixed c' {
    \time 4/4
    \repeat tremolo 4 { c'8 e'8 }
  }
}
"#;

/// Un n-olet extérieur dont le premier événement est dans un n-olet
/// imbriqué : `base_len` vient de la première note, mais `len` est la portée
/// réelle du n-olet en ticks absolus (déjà mise à l'échelle par le parent).
const NESTED_TUPLETS: &str = r#"\version "2.24.0"
\score {
  \fixed c' {
    \time 2/4
    \tuplet 3/2 {
      \tuplet 5/4 { c'16 d'16 e'16 f'16 g'16 }
      a'4 b'4
    }
  }
}
"#;

#[test]
fn nested_tuplet_lengths_are_reconstructed_in_absolute_ticks() {
    let source = read(NESTED_TUPLETS.as_bytes(), Format::Ly).expect("lecture LilyPond");
    let mei = write(&source, Format::Mei, &Options::default()).expect("écriture MEI");
    let again = read(&mei, Format::Mei).expect("relecture MEI");
    let before = inventory(&source);
    let after = inventory(&again);
    let cov = compare_with_kinds(&before, &after, Layers::ALL, Some(&["tuplet"]));
    assert_eq!(cov.total.reference, 2);
    assert_eq!(cov.total.matched, 2, "{cov:?}");
}

#[test]
fn two_note_tremolo_keeps_its_start_and_stop_kinds() {
    let source = read(TWO_NOTE_TREMOLO.as_bytes(), Format::Ly).expect("lecture LilyPond");
    let mei = write(&source, Format::Mei, &Options::default()).expect("écriture MEI");
    let text = String::from_utf8(mei.clone()).expect("UTF-8 MEI");
    assert!(
        !text.contains("<bTrem>"),
        "trémolo à deux accords écrit en trémolo simple : {text}"
    );
    // MEI 5.1 : `mei_fTrem` porte exactement deux événements, écrits avec le
    // double de la valeur sonante, et `@unitdur` donne la figure jouée
    // (`mei-all-5.1.rng:10429`, `:9719` ; `cmn.html` §"Fingered tremolo").
    assert!(
        text.contains("<fTrem unitdur=\"32\">"),
        "porteur fTrem/unitdur absent : {text}"
    );
    assert!(
        !text.contains("mscore-tremolo-two-chord-"),
        "porteur privé redondant : {text}"
    );
    let ftrem = text
        .split("<fTrem")
        .nth(1)
        .expect("fTrem")
        .split("</fTrem>")
        .next()
        .expect("fin fTrem");
    assert_eq!(ftrem.matches("<note").count(), 2, "{ftrem}");
    assert_eq!(ftrem.matches("dur=\"4\"").count(), 2, "{ftrem}");

    let again = read(&mei, Format::Mei).expect("relecture MEI");
    let before = inventory(&source);
    let after = inventory(&again);
    assert_eq!(before.count_kind("tremolo"), 2);
    let cov = compare(&before, &after, Layers::ALL);
    assert_eq!(cov.total.reference - cov.total.matched, 0, "{cov:?}");
    let tremolos: Vec<_> = again.measures[0]
        .segments
        .iter()
        .filter_map(|segment| segment.element(Track::new(StaffId::from_index(0), 0)))
        .filter_map(|item| item.as_chord_rest())
        .filter_map(|cr| match &cr.kind {
            ChordRestKind::Chord(chord) => Some(chord),
            _ => None,
        })
        .collect();
    assert_eq!(tremolos.len(), 2, "deux accords sur la mesure");
    let marked: Vec<_> = tremolos
        .iter()
        .filter(|chord| chord.tremolo.is_some())
        .collect();
    assert_eq!(marked.len(), 2);
    assert!(marked.iter().all(|chord| chord.tremolo_two_chord));
    assert_eq!(marked[0].tremolo.unwrap().kind, TremoloKind::Start);
    assert_eq!(marked[1].tremolo.unwrap().kind, TremoloKind::Stop);
    // La durée écrite des accords reste une croche après division par deux.
    let durations: Vec<_> = again.measures[0]
        .segments
        .iter()
        .filter_map(|segment| segment.element(Track::new(StaffId::from_index(0), 0)))
        .filter_map(|item| item.as_chord_rest())
        .map(|cr| (cr.duration.kind, cr.duration.dots))
        .collect();
    assert_eq!(
        durations
            .iter()
            .filter(|(kind, dots)| *kind == DurationType::Eighth && *dots == 0)
            .count(),
        2,
        "{durations:?}"
    );
}

#[test]
fn morandi_signatures_are_one_fact_per_staff_after_normalization() {
    let source = read(TWO_VOICES.as_bytes(), Format::Ly).expect("lecture LilyPond");
    let mei = write(&source, Format::Mei, &Options::default()).expect("écriture MEI");
    let again = read(&mei, Format::Mei).expect("relecture MEI");

    let before = inventory(&source);
    let after = inventory(&again);
    assert_eq!(before.count_kind("key-sig"), 2);
    assert_eq!(before.count_kind("time-sig"), 2);
    assert_eq!(after.count_kind("key-sig"), 1);
    assert_eq!(after.count_kind("time-sig"), 1);
    assert!(before
        .items
        .iter()
        .any(|item| item.kind == "playback-transposition"
            && item.value == "PlaybackTransposition { chromatic: 0 }"));

    let raw = compare(&before, &after, Layers::ALL);
    assert_eq!(raw.total.reference - raw.total.matched, 3, "{raw:?}");
    // La mesure doit normaliser les signatures dupliquées par voix et
    // l'identité de transposition de lecture : ce ne sont pas des faits
    // musicaux supplémentaires que MEI devrait porter.
    let compared = compare(&normalized(&before), &normalized(&after), Layers::ALL);
    assert_eq!(compared.total.reference, 11);
    assert_eq!(
        compared.total.matched, compared.total.reference,
        "{compared:?}"
    );
}
