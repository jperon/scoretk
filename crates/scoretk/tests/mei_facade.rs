// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original : tests du branchement MEI dans la façade.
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

use std::fs;
use std::path::Path;

use scoretk::model::{inventory, BarLineType, Fraction, SegmentType};
use scoretk::{read, write, Format, Options};

const MEI: &[u8] = br#"<?xml version="1.0" encoding="UTF-8"?>
<mei xmlns="http://www.music-encoding.org/ns/mei" meiversion="5.1+basic">
  <meiHead><fileDesc><titleStmt><title>Tiny</title></titleStmt>
    <pubStmt><date isodate="2026-01-01T00:00:00"/></pubStmt></fileDesc></meiHead>
  <music><body><mdiv><score>
    <scoreDef><staffGrp><staffDef n="1" lines="5" meter.count="4" meter.unit="4">
      <clef shape="G" line="2"/></staffDef></staffGrp></scoreDef>
    <section><measure n="1"><staff n="1"><layer n="1">
      <note dur="4" pname="c" oct="4"/><note dur="4" pname="e" oct="4"/>
      <rest dur="2"/>
    </layer></staff></measure></section>
  </score></mdiv></body></music>
</mei>"#;

#[test]
fn mei_is_detected_by_extension_and_namespace() {
    assert_eq!(Format::from_extension("mei"), Some(Format::Mei));
    assert_eq!(Format::detect(MEI), Some(Format::Mei));
    assert!(Format::Mei.supports_read());
    assert!(Format::Mei.supports_write());
}

/// Un `<title/>` vide est l'emplacement du titre principal : il précède le
/// sous-titre, qui ne doit pas être lu comme le titre de l'œuvre.
#[test]
fn empty_title_slot_keeps_the_subtitle_separate() {
    const MEI: &[u8] = br#"<mei xmlns="http://www.music-encoding.org/ns/mei" meiversion="5.1">
      <meiHead><fileDesc><titleStmt>
        <title/><title type="subordinate">Sous-titre</title>
      </titleStmt></fileDesc></meiHead>
      <music><body><mdiv><score><section><measure n="1"><staff n="1"><layer n="1">
        <note dur="4" pname="c" oct="4"/>
      </layer></staff></measure></section></score></mdiv></body></music>
    </mei>"#;
    let score = read(MEI, Format::Mei).expect("MEI import");
    assert_eq!(score.metadata.work_title, "");
    assert_eq!(score.metadata.subtitle, "Sous-titre");
}

#[test]
fn mei_round_trip_through_the_facade() {
    let score = read(MEI, Format::Mei).expect("MEI import");
    assert_eq!(score.metadata.work_title, "Tiny");
    assert_eq!(score.notes.len(), 2);
    let bytes = write(&score, Format::Mei, &Options::default()).expect("MEI export");
    let text = String::from_utf8(bytes).expect("UTF-8 MEI");
    assert!(text.contains("xmlns=\"http://www.music-encoding.org/ns/mei\""));
    assert!(text.contains("<note"));
    let again = read(text.as_bytes(), Format::Mei).expect("MEI re-import");
    assert_eq!(again.notes.len(), 2);
    assert_eq!(again.notes[0].pitch, score.notes[0].pitch);
}

/// Une mesure finale incomplète fermée par `\bar "|."` ne doit recevoir
/// qu'une barre finale : le porteur MEI est `@right="end"` sur `<measure>`
/// (`mei_att.measure.log.attribute.right`, `data.BARRENDITION`), pas un
/// `<barLine>` de milieu de mesure doublant la barre finale reconstruite par
/// le lecteur (cf. `ly_short_final_measure.rs`).
#[test]
fn mei_round_trip_keeps_one_final_bar_line_in_a_short_measure() {
    const SHORT: &str = r#"\version "2.24.0"
\language "english"
\score {
  \new Staff {
    \fixed c' {
      \time 3/4
      \partial 4
      c'4 | d'2. | e'2 \bar "|."
    }
  }
}
"#;
    let source = read(SHORT.as_bytes(), Format::Ly).expect("lecture .ly");
    assert_eq!(
        source.measures.last().expect("dernière mesure").len,
        Fraction::new(1, 2)
    );
    let written = write(&source, Format::Mei, &Options::default()).expect("écriture MEI");
    let text = String::from_utf8(written).expect("UTF-8 MEI");
    assert!(
        !text.contains("<barLine"),
        "the score's final bar line must be @right, not a layer element: {text}"
    );
    let again = read(text.as_bytes(), Format::Mei).expect("relecture MEI");
    let last = again.measures.last().expect("dernière mesure");
    assert_eq!(last.len, Fraction::new(1, 2));
    assert_eq!(last.end_bar_line, BarLineType::End);
    assert!(
        !last
            .segments
            .iter()
            .any(|segment| segment.kind == SegmentType::BarLine && segment.tick == last.end_tick()),
        "no mid-measure bar line may duplicate the final one: {text}"
    );
    assert_eq!(inventory(&again).count_kind("barline-end"), 1);
}

/// L'armure initiale est écrite sur chaque `<staffDef>` (MEI 5.1
/// `att.staffDef.log/@keysig`), comme dans `writeStaffDef`
/// (meiexporter.cpp:716) ; sans elle, l'aller-retour perd l'armure.
#[test]
fn mei_round_trip_keeps_the_initial_key_signature() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("tests")
        .join("corpus")
        .join("v3")
        .join("moonlight.mscx");
    let reference = read(&fs::read(&path).expect("mscx"), Format::Mscx).expect("MuseScore import");
    let written = write(&reference, Format::Mei, &Options::default()).expect("MEI export");
    let text = String::from_utf8(written).expect("UTF-8 MEI");
    assert!(
        text.contains("keysig=\"4s\""),
        "initial key must be written"
    );
    let again = read(text.as_bytes(), Format::Mei).expect("MEI import");
    let before = inventory(&reference);
    let after = inventory(&again);
    assert_eq!(before.count_kind("key-sig"), after.count_kind("key-sig"));
}

/// MuseScore 4.7.4 n'exporte pas complètement les n-olets imbriqués
/// (`writeTuplet`, meiexporter.cpp:1554-1560). L'écrivain scoretk utilise la
/// structure imbriquée de MEI 5.1 pour que l'aller-retour conserve les notes
/// et leur appartenance au n-olet le plus interne.
#[test]
fn mei_round_trip_keeps_nested_tuplets() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("tests")
        .join("corpus")
        .join("v3")
        .join("testTuplets8.mscx");
    let reference = read(&fs::read(&path).expect("mscx"), Format::Mscx).expect("MuseScore import");
    let written = write(&reference, Format::Mei, &Options::default()).expect("MEI export");
    let text = String::from_utf8(written).expect("UTF-8 MEI");
    let pairs = text.matches("<tuplet ").count();
    assert!(pairs > 2, "nested tuplets must be written: {pairs}");
    let again = read(text.as_bytes(), Format::Mei).expect("MEI import");
    assert_eq!(again.tuplets.len(), reference.tuplets.len());
    assert!(again.tuplets.iter().any(|tuplet| tuplet.parent.is_some()));
    let before = inventory(&reference);
    let after = inventory(&again);
    for kind in ["note", "tuplet-member"] {
        assert_eq!(before.count_kind(kind), after.count_kind(kind), "{kind}");
    }
}
