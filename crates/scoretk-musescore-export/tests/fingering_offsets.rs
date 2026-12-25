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

//! `<offset>` and `<autoplace>` of a fingering survive a `.mscx` round trip
//! (`TRead::read(Fingering*)`, `rw/read400/tread.cpp:2595-2602` and
//! `rw/read410/tread.cpp:2788-2795`; `TWrite::write(const Fingering*)`,
//! `rw/write/twrite.cpp:1428-1436`).

use std::fs;
use std::path::Path;

use scoretk_core::model::{Fingering, Score, UserOffset};
use scoretk_musescore_import::MsczContainer;

fn lire(mscx: &[u8]) -> Score {
    let container = MsczContainer::from_bytes(mscx).expect("conteneur");
    scoretk_musescore_import::read::read_score(&container).expect("lecture")
}

fn fingerings(score: &Score) -> Vec<&Fingering> {
    score
        .notes
        .iter()
        .flat_map(|note| note.fingerings.iter())
        .collect()
}

#[test]
fn fingering_offset_and_autoplace_round_trip() {
    let source = fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("tests")
            .join("corpus")
            .join("v3")
            .join("voices.mscx"),
    )
    .expect("corpus");

    // 3.x reader: `<Fingering><offset x="1.05809" y="-4.67501"/><text>2</text>`.
    let partition = lire(&source);
    let before = fingerings(&partition);
    assert_eq!(before.len(), 2);
    for fingering in &before {
        let offset = fingering.offset.expect("offset");
        assert!((offset.x - 1.05809).abs() < 1e-9, "{offset:?}");
        assert!((offset.y + 4.67501).abs() < 1e-9, "{offset:?}");
        assert!(fingering.autoplace);
    }

    let written = scoretk_musescore_export::write_mscx(&partition).expect("écriture");
    assert!(written.contains("<offset x=\"1.05809\" y=\"-4.67501\"/>"));
    assert!(!written.contains("<autoplace>1</autoplace>"));

    // 4.x reader on the written 4.70 document.
    let reread = lire(written.as_bytes());
    let after = fingerings(&reread);
    assert_eq!(after.len(), before.len());
    for (left, right) in before.iter().zip(&after) {
        let left_offset = left.offset.expect("offset");
        let right_offset = right.offset.expect("offset");
        assert!((left_offset.x - right_offset.x).abs() < 1e-9);
        assert!((left_offset.y - right_offset.y).abs() < 1e-9);
        assert_eq!(left.autoplace, right.autoplace);
    }

    // 3.x reader: `<autoplace>0</autoplace>` inside the element.
    let patched = String::from_utf8(source).expect("UTF-8").replacen(
        "<Fingering>",
        "<Fingering><autoplace>0</autoplace>",
        1,
    );
    let patched_score = lire(patched.as_bytes());
    assert!(fingerings(&patched_score)
        .iter()
        .any(|fingering| !fingering.autoplace));
    let patched_written = scoretk_musescore_export::write_mscx(&patched_score).expect("écriture");
    assert!(patched_written.contains("<autoplace>0</autoplace>"));
    let patched_reread = lire(patched_written.as_bytes());
    let flags: Vec<bool> = fingerings(&patched_score)
        .iter()
        .map(|fingering| fingering.autoplace)
        .collect();
    let reread_flags: Vec<bool> = fingerings(&patched_reread)
        .iter()
        .map(|fingering| fingering.autoplace)
        .collect();
    assert_eq!(flags, reread_flags);

    // A changed offset and autoplace are written and read back as well.
    let mut changed = partition;
    let changed_note = changed
        .notes
        .iter_mut()
        .find(|note| !note.fingerings.is_empty())
        .expect("note with fingering");
    changed_note.fingerings[0].offset = Some(UserOffset { x: 0.25, y: -1.5 });
    changed_note.fingerings[0].autoplace = false;
    let changed_written = scoretk_musescore_export::write_mscx(&changed).expect("écriture");
    assert!(changed_written.contains("<offset x=\"0.25\" y=\"-1.5\"/>"));
    assert!(changed_written.contains("<autoplace>0</autoplace>"));
    let changed_reread = lire(changed_written.as_bytes());
    let changed_fingering = fingerings(&changed_reread)
        .into_iter()
        .find(|fingering| fingering.offset == Some(UserOffset { x: 0.25, y: -1.5 }))
        .expect("changed fingering");
    assert!(!changed_fingering.autoplace);
}
