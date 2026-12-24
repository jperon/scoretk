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
//! MuseScore 4.50 spaced a bit narrower: `MStyle::read` forces
//! `spacingDensity` to 1.30 when reading the style of such a file
//! (`style/style.cpp:678-681`).

use scoretk_musescore_import::{read::read_score, MsczContainer};

fn density(version: &str, style: &str) -> f64 {
    let mscx = format!(
        r#"<museScore version="{version}"><Score><Division>480</Division>{style}
<Part><Staff id="1"/><trackName>Flute</trackName></Part>
<Staff id="1"><Measure><voice>
  <Rest><durationType>measure</durationType><duration>4/4</duration></Rest>
</voice></Measure></Staff></Score></museScore>"#
    );
    let container = MsczContainer::from_bytes(mscx.as_bytes()).expect("container");
    let score = read_score(&container).expect("score");
    score.engraving.style.spacing_density
}

#[test]
fn only_450_files_are_spaced_narrower() {
    let written = "<Style><spacingDensity>1</spacingDensity></Style>";
    assert_eq!(density("4.50", "<Style/>"), 1.30);
    assert_eq!(density("4.50", ""), 1.0);
    assert_eq!(density("4.50", written), 1.30);
    assert_eq!(density("4.40", "<Style/>"), 1.0);
    assert_eq!(density("4.60", written), 1.0);
}
