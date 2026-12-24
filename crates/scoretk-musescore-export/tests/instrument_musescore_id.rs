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

//! `Instrument::musescore_id` conservé dans l'attribut `id` du `<Instrument>`.

use std::fs;
use std::path::Path;

use scoretk_core::model::Score;
use scoretk_musescore_import::MsczContainer;

fn lire(mscx: &[u8]) -> Score {
    let container = MsczContainer::from_bytes(mscx).expect("conteneur");
    scoretk_musescore_import::read::read_score(&container).expect("lecture")
}

/// `TWrite::write(const Instrument*)` (`write/twrite.cpp:1911`) écrit
/// `item->id()`, l'identifiant de modèle MuseScore (`musescore_id`), dans
/// l'attribut `id`, et `item->musicXmlId()` dans `<instrumentId>`
/// (`write/twrite.cpp:1940`). Écrire `instrument.id` dans l'attribut faisait
/// perdre le premier à la relecture.
#[test]
fn identifiant_musescore_ecrit_dans_attribut() {
    let racine = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("tests")
        .join("corpus")
        .join("v4");
    let source = fs::read(racine.join("dynamics.mscx")).expect("corpus");
    let mut partition = lire(&source);
    let instrument = &partition.parts[0].instrument;
    assert_eq!(instrument.musescore_id.as_deref(), Some("violin"));
    assert_eq!(instrument.id, "strings.violin");

    let ecrit = scoretk_musescore_export::write_mscx(&partition).expect("écriture");
    assert!(
        ecrit.contains("<Instrument id=\"violin\">"),
        "l'attribut id doit porter musescore_id"
    );
    assert!(
        ecrit.contains("<instrumentId>strings.violin</instrumentId>"),
        "<instrumentId> garde l'identifiant MusicXML"
    );
    let relu = lire(ecrit.as_bytes());
    assert_eq!(
        relu.parts[0].instrument.musescore_id.as_deref(),
        Some("violin"),
        "le modèle doit survivre à l'aller-retour"
    );

    // Cas non concerné : sans identifiant MuseScore, l'attribut garde la
    // valeur écrite auparavant (l'identifiant MusicXML).
    partition.parts[0].instrument.musescore_id = None;
    let ecrit = scoretk_musescore_export::write_mscx(&partition).expect("écriture");
    assert!(ecrit.contains("<Instrument id=\"strings.violin\">"));
}
