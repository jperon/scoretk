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

use scoretk::model::inventory::{compare, inventory, InventoryItem, LayerInventory};
use scoretk::model::Layers;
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
