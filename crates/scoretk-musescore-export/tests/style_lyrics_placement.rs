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

//! Round trip of `lyricsPlacement` between the writer and the reader.

use std::fs;
use std::path::Path;

use scoretk_core::model::{Placement, Score};
use scoretk_musescore_import::MsczContainer;

fn lire(mscx: &[u8]) -> Score {
    let container = MsczContainer::from_bytes(mscx).expect("conteneur");
    scoretk_musescore_import::read::read_score(&container).expect("lecture")
}

/// The writer emits the `above`/`below` spellings accepted by both readers;
/// the integer spellings are accepted on input as well (bug fixed in core).
#[test]
fn style_lyrics_placement_lu_et_ecrit() {
    let racine = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("tests")
        .join("corpus")
        .join("v4");
    let source = fs::read(racine.join("copypastesymbollist-lyrics.mscx")).expect("corpus");
    let mut partition = lire(&source);

    for (placement, written) in [
        (Placement::Below, "<lyricsPlacement>below</lyricsPlacement>"),
        (Placement::Above, "<lyricsPlacement>above</lyricsPlacement>"),
    ] {
        partition.engraving.style.lyrics_placement = placement;
        let ecrit = scoretk_musescore_export::write_mscx(&partition).expect("écriture");
        assert!(ecrit.contains(written), "placement mal écrit : {written}");
        assert_eq!(
            lire(ecrit.as_bytes()).engraving.style.lyrics_placement,
            placement
        );
    }
}
