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

//! `Sid::dynamicsHairpinsAboveForVocalStaves` écrit hors de son défaut.

use std::fs;
use std::path::Path;

use scoretk_core::model::Score;
use scoretk_musescore_import::MsczContainer;

fn lire(mscx: &[u8]) -> Score {
    let container = MsczContainer::from_bytes(mscx).expect("conteneur");
    scoretk_musescore_import::read::read_score(&container).expect("lecture")
}

/// `Sid::dynamicsHairpinsAboveForVocalStaves` (`style/styledef.cpp:758`,
/// défaut vrai) est lu par `StyleSettings::set_value` ; sans réécriture, un
/// fichier 4.20 relu en 4.70 reprenait le défaut vrai et la direction des
/// nuances de voix changeait.
#[test]
fn dynamics_above_vocal_staves_ecrit_hors_defaut() {
    let racine = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("tests")
        .join("corpus")
        .join("v4");
    let source = fs::read(racine.join("dynamics.mscx")).expect("corpus");
    let mut partition = lire(&source);
    assert!(!partition.engraving.style.dynamics_above_vocal_staves);

    let ecrit = scoretk_musescore_export::write_mscx(&partition).expect("écriture");
    assert!(
        ecrit.contains(
            "<dynamicsHairpinsAboveForVocalStaves>0</dynamicsHairpinsAboveForVocalStaves>"
        ),
        "la valeur fausse doit être réécrite"
    );
    let relu = lire(ecrit.as_bytes());
    assert!(!relu.engraving.style.dynamics_above_vocal_staves);

    // Cas non concerné : le défaut vrai n'ajoute pas le tag.
    partition.engraving.style.dynamics_above_vocal_staves = true;
    let ecrit = scoretk_musescore_export::write_mscx(&partition).expect("écriture");
    assert!(!ecrit.contains("<dynamicsHairpinsAboveForVocalStaves>"));
}
