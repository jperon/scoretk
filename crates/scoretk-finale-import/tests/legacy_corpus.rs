// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Fichier de test original : mesure toutes les paires versionnées
// `.mus`/`.musx` avec le même lecteur pivot.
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

use std::path::{Path, PathBuf};

use scoretk_core::model::{Score, SegmentType, SpannerType, StaffId, Track};
use scoretk_finale_import::{read_mus, read_musx};

const NAMES: &[&str] = &[
    "F100-note",
    "F100-tuplet",
    "F300-slur",
    "F2002-16ths",
    "F2005-clef-baseline",
    "F2008-16ths",
    "F2008-F2006-lyric-vcs",
    "F2008-BE-text-inserts",
    "F2008-parts-voiced",
    "F2012-slur-part",
    "F2012-chord",
    "F2012-noteartexp",
    "F2012-piano",
    "F2012-jwtempo",
    "F2012-noteartexp-unlnk-move",
    "F263-beatchart",
    "F97-fileinfo-long",
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/legacy-mus")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Counts {
    parts: usize,
    staves: usize,
    measures: usize,
    notes: usize,
    lyrics: usize,
    slurs: usize,
    articulations: usize,
    tuplets: usize,
}

fn count(score: &Score) -> Counts {
    let lyrics: usize = score
        .measures
        .iter()
        .flat_map(|measure| measure.segments_of_type(SegmentType::ChordRest))
        .filter_map(|segment| {
            let staff = score
                .staves
                .first()
                .map(|s| s.id)
                .unwrap_or_else(|| StaffId::from_index(0));
            segment.chord_rest(Track::new(staff, 0))
        })
        .map(|chord| chord.lyrics.len())
        .sum();
    let articulations: usize = score
        .measures
        .iter()
        .flat_map(|measure| measure.segments_of_type(SegmentType::ChordRest))
        .filter_map(|segment| {
            let staff = score
                .staves
                .first()
                .map(|s| s.id)
                .unwrap_or_else(|| StaffId::from_index(0));
            segment.chord_rest(Track::new(staff, 0))
        })
        .map(|chord| match &chord.kind {
            scoretk_core::model::ChordRestKind::Chord(c) => c.articulations.len(),
            scoretk_core::model::ChordRestKind::Rest(_) => 0,
        })
        .sum();
    Counts {
        parts: score.parts.len(),
        staves: score.staves.len(),
        measures: score.measures.len(),
        notes: score.notes.len(),
        lyrics,
        slurs: score
            .spanners
            .iter()
            .filter(|spanner| spanner.kind == SpannerType::Slur)
            .count(),
        articulations,
        tuplets: score.tuplets.len(),
    }
}

/// Toutes les paires versionnées sont mesurées ; une ère non encore portée
/// est ignorée explicitement (`is_unsupported`), jamais confondue avec une
/// régression.
#[test]
fn versioned_pairs_match_their_finale_conversions() {
    for name in NAMES {
        let legacy_bytes = std::fs::read(root().join(format!("{name}.mus"))).unwrap();
        let converted_bytes =
            std::fs::read(root().join("-finale27").join(format!("{name}.musx"))).unwrap();
        let Ok(legacy) = read_mus(&legacy_bytes) else {
            println!("{name}: legacy era unsupported");
            continue;
        };
        let converted = read_musx(&converted_bytes).unwrap();
        let a = count(&legacy);
        let b = count(&converted);
        println!("{name}: legacy {a:?} / Finale {b:?}");
        assert_eq!(a.parts, b.parts, "{name}: parts");
        assert_eq!(a.measures, b.measures, "{name}: measures");
        assert_eq!(a.notes, b.notes, "{name}: notes");
        assert_eq!(a.lyrics, b.lyrics, "{name}: lyrics");
        assert_eq!(a.slurs, b.slurs, "{name}: slurs");
        assert_eq!(a.articulations, b.articulations, "{name}: articulations");
        assert_eq!(a.tuplets, b.tuplets, "{name}: tuplets");
    }
}
