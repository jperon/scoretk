// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original : test de non-duplication des couplets à la
// relecture MEI (cas réduit d'une chorale à plusieurs couplets).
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

use scoretk::model::inventory::inventory;
use scoretk::{read, write, Format, Options};

/// Cas minimal réduit d'une chorale à deux couplets sur une même portée :
/// chaque syllabe porte deux `<verse>` dans l'export MEI. Le lecteur ne doit
/// les conserver qu'une fois : `read_note`/`read_chord` appellent déjà
/// `read_verses`, et `read_control_event("verse")` ne doit pas le rappeler.
const TWO_VERSES: &str = r#"\version "2.24.0"
\score {
  <<
    \new Voice = "v" { \fixed c' { c4 d e f } }
    \new Lyrics \lyricsto "v" { Cou -- rons à la fête }
    \new Lyrics \lyricsto "v" { Quit -- tons nos houlettes }
  >>
}
"#;

#[test]
fn mei_round_trip_does_not_duplicate_two_verses() {
    let source = read(TWO_VERSES.as_bytes(), Format::Ly).expect("lecture LilyPond");
    let written = write(&source, Format::Mei, &Options::default()).expect("écriture MEI");
    let text = String::from_utf8(written).expect("UTF-8 MEI");
    assert_eq!(text.matches("<verse").count(), 8, "{text}");

    let again = read(text.as_bytes(), Format::Mei).expect("relecture MEI");
    let before = inventory(&source);
    let after = inventory(&again);
    assert_eq!(before.count_kind("lyric"), 8);
    assert_eq!(
        after.count_kind("lyric"),
        before.count_kind("lyric"),
        "les couplets sont lus deux fois à la relecture MEI : {text}"
    );
    for item in &after.items {
        if item.kind == "lyric" {
            assert!(
                item.value.starts_with("0:") || item.value.starts_with("1:"),
                "{item:?}"
            );
        }
    }
}
