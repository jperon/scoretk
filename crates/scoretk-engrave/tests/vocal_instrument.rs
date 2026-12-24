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

//! Which instruments are vocal, hence have their dynamics above the staff
//! (MuseScore 4.7.4 `Instrument::isVocalInstrument`, `dom/instrument.cpp:792`).

use scoretk_core::model::Score;
use scoretk_engrave::{DisplayItem, Engraver, Geometry, ItemKind, PageSpec};
use scoretk_musescore_import::{read::read_score, MsczContainer};

fn read_mscx(bytes: &[u8]) -> scoretk_musescore_import::Result<Score> {
    read_score(&MsczContainer::from_bytes(bytes)?)
}

/// `(dynamic glyph y, top staff line y of the first system)` of page 0.
fn first_dynamic_and_staff(score: &Score) -> (i32, i32) {
    let spec = PageSpec::from_score(score);
    let page = Engraver::new(score, spec).expect("engrave").page(0);
    let y_of = |item: &DisplayItem| match item.geometry {
        Geometry::Rect { y, .. } | Geometry::Glyph { y, .. } | Geometry::Path { y, .. } => y,
        _ => panic!("unexpected geometry"),
    };
    let top = page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::StaffLine)
        .map(y_of)
        .min()
        .expect("staff lines");
    let dynamic = page
        .items
        .iter()
        .find(|item| item.kind.as_str() == "Dynamic")
        .expect("a dynamic");
    (y_of(dynamic), top)
}

fn vocal_mask(score: &Score) -> u64 {
    PageSpec::from_score(score).vocal_parts_mask
}

#[test]
fn witnesses_without_template_id_are_not_vocal() {
    for bytes in [
        include_bytes!("../../../tests/corpus/v3/testWedge4.mscx").as_slice(),
        include_bytes!("../../../tests/corpus/v3/testHairpinDynamics.mscx").as_slice(),
    ] {
        let score = read_mscx(bytes).expect("read witness");
        assert_eq!(score.parts[0].instrument.id, "voice.vocals");
        assert_eq!(score.parts[0].instrument.musescore_id.as_deref(), Some(""));
        assert_eq!(vocal_mask(&score), 0);
    }
    let score = read_mscx(include_bytes!(
        "../../../tests/corpus/v3/testHairpinDynamics.mscx"
    ))
    .expect("read witness");
    let (dynamic, top) = first_dynamic_and_staff(&score);
    assert!(dynamic > top, "below the staff: y={dynamic} top={top}");
}

const SOPRANO_4X: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<museScore version="4.60">
  <Score>
    <Division>480</Division>
    <Part id="1">
      <Staff id="1"/>
      <Instrument id="soprano">
        <instrumentId>voice.soprano</instrumentId>
      </Instrument>
    </Part>
    <Staff id="1">
      <Measure>
        <voice>
          <Dynamic><subtype>mf</subtype></Dynamic>
          <Chord>
            <durationType>whole</durationType>
            <Note><pitch>72</pitch><tpc>14</tpc></Note>
          </Chord>
        </voice>
      </Measure>
    </Staff>
  </Score>
</museScore>
"#;

#[test]
fn vocal_template_id_puts_dynamics_above() {
    let score = read_mscx(SOPRANO_4X.as_bytes()).expect("read soprano");
    assert_eq!(
        score.parts[0].instrument.musescore_id.as_deref(),
        Some("soprano")
    );
    assert_eq!(vocal_mask(&score), 1);
    let (dynamic, top) = first_dynamic_and_staff(&score);
    assert!(dynamic < top, "above the staff: y={dynamic} top={top}");
}

#[test]
fn musicxml_voice_sound_stays_vocal() {
    let xml = br#"<score-partwise version="4.0">
  <part-list><score-part id="P1"><part-name>S</part-name>
    <score-instrument id="P1-I1"><instrument-name>S</instrument-name>
      <instrument-sound>voice.vocals</instrument-sound></score-instrument>
  </score-part></part-list>
  <part id="P1"><measure number="1">
    <attributes><divisions>1</divisions></attributes>
    <note><pitch><step>C</step><octave>5</octave></pitch><duration>4</duration><type>whole</type></note>
  </measure></part>
</score-partwise>"#;
    let score = scoretk_musicxml_import::read_musicxml(xml).expect("read MusicXML");
    assert_eq!(score.parts[0].instrument.musescore_id, None);
    assert_eq!(score.parts[0].instrument.id, "voice.vocals");
    assert_eq!(vocal_mask(&score), 1);
}

/// MuseScore 4.7.4 fixes the direction of the dynamics of a file older than
/// 4.40 when reading it: the vocal rule does not apply to them (measured with
/// `mscore`, changing only the file version).
#[test]
fn vocal_rule_starts_with_file_version_440() {
    for (version, placement, above) in [
        ("3.01", "", false),
        ("4.20", "", false),
        ("4.40", "", true),
        // An explicit placement of an old file is kept.
        ("3.01", "<placement>above</placement>", true),
        ("4.20", "<placement>above</placement>", true),
    ] {
        let xml = SOPRANO_4X
            .replace("4.60", version)
            .replace(r#"id="soprano""#, r#"id="voice""#)
            .replace("<Dynamic>", &format!("<Dynamic>{placement}"));
        let score = read_mscx(xml.as_bytes()).expect("read");
        assert_eq!(vocal_mask(&score), 1);
        let (dynamic, top) = first_dynamic_and_staff(&score);
        assert_eq!(
            dynamic < top,
            above,
            "version {version} {placement}: y={dynamic} top={top}"
        );
    }
}

/// Whether the hairpin of the one-bar file is above the staff.
fn hairpin_above(version: &str, instrument: &str, side: &str) -> bool {
    let hairpin = format!(
        r#"<Spanner type="HairPin"><HairPin><subtype>0</subtype>{side}</HairPin>
<next><location><fractions>1/2</fractions></location></next></Spanner>
<Chord><durationType>half</durationType><Note><pitch>72</pitch><tpc>14</tpc></Note></Chord>
<Spanner type="HairPin"><prev><location><fractions>-1/2</fractions></location></prev></Spanner>
<Chord><durationType>half</durationType><Note><pitch>72</pitch><tpc>14</tpc></Note></Chord>"#
    );
    // 2.x has no `<voice>` and ties a spanner to its end by number.
    let body = if version.starts_with('2') {
        format!(
            r#"<HairPin id="2"><subtype>0</subtype>{side}</HairPin>
<Chord><durationType>half</durationType><Note><pitch>72</pitch><tpc>14</tpc></Note></Chord>
<endSpanner id="2"/>
<Chord><durationType>half</durationType><Note><pitch>72</pitch><tpc>14</tpc></Note></Chord>"#
        )
    } else {
        format!("<voice>{hairpin}</voice>")
    };
    let xml = format!(
        r#"<museScore version="{version}"><Score><Division>480</Division>
<Part id="1"><Staff id="1"/><Instrument id="{instrument}"/></Part>
<Staff id="1"><Measure>{body}</Measure></Staff></Score></museScore>"#
    );
    let score = read_mscx(xml.as_bytes()).expect("read");
    let spec = PageSpec::from_score(&score);
    let page = Engraver::new(&score, spec).expect("engrave").page(0);
    let top = page
        .items
        .iter()
        .find_map(|item| match item.geometry {
            Geometry::Rect { y, .. } if item.kind == ItemKind::StaffLine => Some(y),
            _ => None,
        })
        .expect("staff lines");
    let wedge = page
        .items
        .iter()
        .find_map(|item| match item.geometry {
            Geometry::Beam { y1, .. } if item.kind == ItemKind::Hairpin => Some(y1),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no hairpin: {version} {instrument} {side}"));
    wedge < top
}

/// `<placement>` (files before 4.10) and `<direction>` set the `DIRECTION` of
/// a hairpin (`rw/read400/tread.cpp:323-327`, `rw/read410/tread.cpp`), which
/// wins over the automatic side (`setPlacementBasedOnVoiceAssignment`,
/// `dom/engravingitem.cpp`): without it, vocal staves of a 4.40 file go above.
#[test]
fn hairpin_side_from_the_file_wins_over_the_vocal_staff() {
    let placement = |side: &str| format!("<placement>{side}</placement>");
    let direction = |side: &str| format!("<direction>{side}</direction>");
    let cases = [
        ("3.01", "soprano", String::new(), false),
        ("3.01", "soprano", placement("above"), true),
        ("3.01", "soprano", placement("below"), false),
        ("3.01", "flute", String::new(), false),
        ("3.01", "flute", placement("above"), true),
        ("3.01", "flute", placement("below"), false),
        // The segment's own placement does not move the hairpin.
        (
            "3.01",
            "flute",
            format!("<Segment>{}</Segment>", placement("above")),
            false,
        ),
        ("4.60", "soprano", String::new(), true),
        ("4.60", "soprano", direction("up"), true),
        ("4.60", "soprano", direction("down"), false),
        ("4.60", "soprano", placement("below"), false),
        ("4.60", "flute", String::new(), false),
        ("4.60", "flute", direction("up"), true),
        ("4.60", "flute", direction("down"), false),
        ("4.60", "flute", placement("above"), true),
        ("2.06", "flute", placement("above"), true),
    ];
    for (version, instrument, side, above) in cases {
        assert_eq!(
            hairpin_above(version, instrument, &side),
            above,
            "{version} {instrument} {side}"
        );
    }
}
