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

//! Aller-retour de l'accord auxiliaire (`<Ornament>`) d'un `<Trill>`
//! (`rw/read460/tread.cpp:1907-1940, 4642-4648`, `rw/write/twrite.cpp:725-748`).

use scoretk_core::model::{
    AccidentalType, NoteHeadType, SpannerNotation, SpannerType, Trill, TrillCueNote,
    TrillCueNoteShow, TrillOrnament,
};
use scoretk_musescore_import::MsczContainer;

fn lire(mscx: &[u8]) -> scoretk_core::model::Score {
    let container = MsczContainer::from_bytes(mscx).expect("conteneur");
    scoretk_musescore_import::read::read_score(&container).expect("lecture")
}

fn trill(score: &scoretk_core::model::Score) -> &scoretk_core::model::Trill {
    let spanner = score
        .spanners
        .iter()
        .find(|spanner| spanner.kind == SpannerType::Trill)
        .expect("trille");
    match &spanner.notation {
        Some(SpannerNotation::Trill(trill)) => trill,
        _ => panic!("notation trille"),
    }
}

const SOURCE: &[u8] = br#"<museScore version="4.40">
  <Score>
    <Division>480</Division>
    <Part id="1"><Staff id="1"/><trackName>Flute</trackName></Part>
    <Staff id="1">
      <Measure>
        <voice>
          <Spanner type="Trill">
            <Trill>
              <subtype>trill</subtype>
              <Ornament>
                <Chord>
                  <small>1</small>
                  <Note>
                    <Accidental><subtype>accidentalSharp</subtype></Accidental>
                    <Symbol><name>noteheadParenthesisLeft</name></Symbol>
                    <Symbol><name>noteheadParenthesisRight</name></Symbol>
                    <pitch>75</pitch>
                    <tpc>23</tpc>
                    <headType>quarter</headType>
                  </Note>
                </Chord>
                <intervalAbove>third,major</intervalAbove>
                <subtype>ornamentTrill</subtype>
              </Ornament>
            </Trill>
            <next><location><fractions>1/4</fractions></location></next>
          </Spanner>
          <Chord><durationType>quarter</durationType>
            <Note><pitch>71</pitch><tpc>19</tpc></Note>
          </Chord>
          <Spanner type="Trill">
            <prev><location><fractions>-1/4</fractions></location></prev>
          </Spanner>
        </voice>
      </Measure>
    </Staff>
  </Score>
</museScore>"#;

#[test]
fn le_ornement_du_trille_survit_a_l_aller_retour() {
    let score = lire(SOURCE);
    let ornament = trill(&score).ornament.as_ref().expect("ornement");
    let cue = ornament.cue_note.as_ref().expect("note auxiliaire");
    assert_eq!(
        (cue.pitch, cue.tpc, cue.head),
        (75, 23, NoteHeadType::Quarter)
    );
    assert!(cue.parentheses);
    assert_eq!(cue.accidental.map(|a| a.kind), Some(AccidentalType::Sharp));
    assert_eq!(ornament.interval_above.as_deref(), Some("third,major"));
    assert_eq!(ornament.show_cue_note, TrillCueNoteShow::Auto);
    assert!(trill(&score).shows_cue_note(false));

    let written = scoretk_musescore_export::write_mscx(&score).expect("ecriture");
    assert!(written.contains("<Ornament>"));
    assert!(written.contains("<pitch>75</pitch>"));
    assert!(written.contains("<tpc>23</tpc>"));
    assert!(written.contains("<intervalAbove>third,major</intervalAbove>"));
    assert!(written.contains("<name>noteheadParenthesisLeft</name>"));
    let reread = lire(written.as_bytes());
    assert_eq!(trill(&reread), trill(&score));

    // Un trille sans ornement, ou en mode off, n'affiche pas de note
    // auxiliaire et ne gagne pas d'`<Ornament>`.
    let mut plain = score.clone();
    plain
        .spanners
        .retain(|spanner| spanner.kind != SpannerType::Trill);
    let written_plain = scoretk_musescore_export::write_mscx(&plain).expect("ecriture");
    assert!(!written_plain.contains("<Ornament>"));

    let mut off = score.clone();
    for spanner in &mut off.spanners {
        if let Some(SpannerNotation::Trill(trill)) = &mut spanner.notation {
            if let Some(ornament) = &mut trill.ornament {
                ornament.show_cue_note = TrillCueNoteShow::Off;
            }
        }
    }
    assert!(!trill(&off).shows_cue_note(true));
    let written_off = scoretk_musescore_export::write_mscx(&off).expect("ecriture");
    assert!(written_off.contains("<ornamentShowCueNote>off</ornamentShowCueNote>"));
    let reread_off = lire(written_off.as_bytes());
    assert_eq!(trill(&reread_off).ornament, trill(&off).ornament);

    // Mode on : dessinée même pour une seconde.
    let on = Trill {
        kind: scoretk_core::model::TrillType::TrillLine,
        accidental: None,
        ornament: Some(TrillOrnament {
            cue_note: Some(TrillCueNote::new(73, 21)),
            interval_above: Some("second,minor".into()),
            show_cue_note: TrillCueNoteShow::On,
        }),
    };
    assert!(on.shows_cue_note(false));
    let second = Trill {
        ornament: Some(TrillOrnament {
            cue_note: Some(TrillCueNote::new(73, 21)),
            interval_above: Some("second,minor".into()),
            show_cue_note: TrillCueNoteShow::Auto,
        }),
        ..on.clone()
    };
    assert!(!second.shows_cue_note(false));
    assert!(second.shows_cue_note(true));
}
