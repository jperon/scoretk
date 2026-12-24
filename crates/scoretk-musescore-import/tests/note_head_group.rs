// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `TRead::read(Note*)` (`engraving/rw/read400/tread.cpp:3080-3081`)
// et `TConv::fromXml` (`engraving/types/typesconv.cpp:1252-1270`) :
// `<head>` porte le groupe de têtes, par son nom ou par un entier de
// compatibilité de l'énumération `NoteHeadGroup`.

use scoretk_core::model::{ChordRestKind, NoteHeadGroup, SegmentItem};
use scoretk_musescore_import::MsczContainer;

const SCORE: &str = r#"<museScore version="3.02"><Score>
<Division>480</Division>
<Part><Staff id="1"/><trackName>Voix</trackName>
  <Instrument id="voice.soprano"><longName>Voix</longName>
    <trackName>Voix</trackName><instrumentId>voice.soprano</instrumentId>
    <Channel><program value="52"/></Channel></Instrument></Part>
<Staff id="1">
  <Measure><voice>
    <Chord><durationType>quarter</durationType>
      <Note><pitch>64</pitch><tpc>14</tpc><head>cross</head></Note>
      <Note><pitch>67</pitch><tpc>18</tpc><head>19</head></Note>
    </Chord>
  </voice></Measure>
</Staff>
</Score></museScore>
"#;

#[test]
fn head_group_3x_lit_le_nom_ou_l_entier_de_compatibilite() {
    let container = MsczContainer::from_bytes(SCORE.as_bytes()).expect("conteneur 3.x");
    let score = scoretk_musescore_import::read::read_score(&container).expect("lecture 3.x");
    let heads: Vec<NoteHeadGroup> = score.measures[0]
        .segments
        .iter()
        .flat_map(|segment| segment.iter_elements())
        .find_map(|(_, item)| match item {
            SegmentItem::ChordRest(chord_rest) => match &chord_rest.kind {
                ChordRestKind::Chord(chord) => Some(
                    chord
                        .notes
                        .iter()
                        .map(|id| score.note(*id).head_group.clone())
                        .collect(),
                ),
                ChordRestKind::Rest(_) => None,
            },
            _ => None,
        })
        .expect("accord lu");
    assert_eq!(heads, vec![NoteHeadGroup::Cross, NoteHeadGroup::Fa]);
}
