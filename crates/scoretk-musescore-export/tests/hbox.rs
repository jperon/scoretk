// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original : tests des cadres horizontaux (`<HBox>`).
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

//! Lecture 2.x/3.x/4.x et écriture des `<HBox>` (`HBox::computeMinWidth`,
//! `engraving/dom/box.cpp:71-74`).

use scoretk_core::model::{HorizontalFrame, Score};
use scoretk_musescore_import::MsczContainer;

fn lire(mscx: &str) -> Score {
    let container = MsczContainer::from_bytes(mscx.as_bytes()).expect("conteneur");
    scoretk_musescore_import::read::read_score(&container).expect("lecture")
}

fn partition(version: &str) -> Score {
    let measure = "<Measure><voice><Chord><durationType>whole</durationType>\
        <Note><pitch>60</pitch><tpc>14</tpc></Note></Chord></voice></Measure>";
    lire(&format!(
        r#"<museScore version="{version}"><Score><Division>480</Division>
  <Part id="1"><Instrument><Channel><program value="0"/></Channel></Instrument><Staff id="1"/></Part>
  <Staff id="1">
    <HBox><width>7</width><topGap>1</topGap><bottomGap>0.5</bottomGap></HBox>
    {measure}
    <HBox><createSystemHeader>0</createSystemHeader>
      <LayoutBreak><subtype>section</subtype></LayoutBreak></HBox>
    {measure}
    <HBox><LayoutBreak><subtype>page</subtype></LayoutBreak></HBox>
  </Staff></Score></museScore>"#
    ))
}

fn attendus(default_width: f64) -> Vec<HorizontalFrame> {
    vec![
        HorizontalFrame {
            measure: 0,
            width: 7.0,
            top_gap: 1.0,
            bottom_gap: 0.5,
            ..HorizontalFrame::default()
        },
        HorizontalFrame {
            measure: 1,
            width: default_width,
            create_system_header: false,
            section_break: true,
            ..HorizontalFrame::default()
        },
        HorizontalFrame {
            measure: 2,
            width: default_width,
            page_break: true,
            ..HorizontalFrame::default()
        },
    ]
}

#[test]
fn hbox_est_lu() {
    // 2.x : `readBox` annule la largeur par défaut (read206.cpp:3157-3165).
    for (version, width) in [("2.06", 0.0), ("3.02", 5.0), ("4.70", 5.0)] {
        let score = partition(version);
        assert_eq!(score.measures.len(), 2, "{version}");
        assert_eq!(
            score.engraving.horizontal_frames,
            attendus(width),
            "{version}"
        );
        assert!(score.measures[1].section_break_before, "{version}");
    }
}

#[test]
fn hbox_est_ecrit_et_relu() {
    let score = partition("4.70");
    let ecrit = scoretk_musescore_export::write_mscx(&score).expect("écriture");
    assert_eq!(ecrit.matches("<HBox>").count(), 3, "{ecrit}");
    // Le saut de section reste sur son cadre, sans doublon sur la mesure.
    assert_eq!(ecrit.matches("<subtype>section</subtype>").count(), 1);
    assert_eq!(ecrit.matches("<subtype>page</subtype>").count(), 1);
    let relu = lire(&ecrit);
    assert_eq!(relu.engraving.horizontal_frames, attendus(5.0));
    assert!(relu.measures[1].section_break_before);
}
