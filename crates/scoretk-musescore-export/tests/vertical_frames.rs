// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original : tests d'écriture des cadres verticaux (`<VBox>`)
// et de texte (`<TBox>`) MuseScore.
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

//! Round trip of `Engraving::vertical_frames`: one `<VBox>` per `VBox` frame
//! with all its credits, one `<TBox>` per text frame, without writing the
//! credits, text frames or breaks a second time.

use std::fs;
use std::path::{Path, PathBuf};

use scoretk_core::model::{CreditJustify, Placement, Score, VerticalFrameKind};
use scoretk_musescore_import::MsczContainer;

fn lire(mscx: &[u8]) -> Score {
    let container = MsczContainer::from_bytes(mscx).expect("conteneur");
    scoretk_musescore_import::read::read_score(&container).expect("lecture")
}

fn corpus(version: &str, name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("tests")
        .join("corpus")
        .join(version)
        .join(name)
}

fn reecrire(score: &Score) -> (String, Score) {
    let ecrit = scoretk_musescore_export::write_mscx(score).expect("écriture");
    let relu = lire(ecrit.as_bytes());
    (ecrit, relu)
}

fn verifie_aller_retour(score: &Score) -> String {
    let (ecrit, relu) = reecrire(score);
    assert_eq!(score, &relu, "{ecrit}");
    let vertical = score
        .engraving
        .vertical_frames
        .iter()
        .filter(|frame| frame.kind == VerticalFrameKind::Vertical)
        .count();
    let text = score
        .engraving
        .vertical_frames
        .iter()
        .filter(|frame| frame.kind == VerticalFrameKind::Text)
        .count();
    assert_eq!(
        ecrit.matches("<VBox>").count(),
        vertical,
        "un VBox par cadre Vertical : {ecrit}"
    );
    assert_eq!(
        ecrit.matches("<TBox>").count(),
        text,
        "un TBox par cadre Text : {ecrit}"
    );
    ecrit
}

#[test]
fn trois_credits_dans_un_seul_vbox() {
    let source = fs::read(corpus("v4", "dynamics.mscx")).expect("corpus");
    let score = lire(&source);
    assert_eq!(score.engraving.vertical_frames.len(), 1);
    assert_eq!(score.engraving.vertical_frames[0].credit_count, 3);
    let ecrit = verifie_aller_retour(&score);
    assert_eq!(ecrit.matches("<VBox>").count(), 1, "{ecrit}");
}

#[test]
fn cadres_du_corpus_autour_des_mesures() {
    for name in ["repeat65.mscx", "repeat66.mscx"] {
        let source = fs::read(corpus("v4", name)).expect("corpus");
        let score = lire(&source);
        assert!(
            !score.engraving.vertical_frames.is_empty(),
            "v4/{name} : cadres attendus"
        );
        verifie_aller_retour(&score);
    }
}

#[test]
fn testtboxwords1_garde_ses_cadres_au_milieu_et_a_la_fin() {
    let source = fs::read(corpus("v3", "testTboxWords1.mscx")).expect("corpus");
    let score = lire(&source);
    let mesures: Vec<usize> = score
        .engraving
        .vertical_frames
        .iter()
        .map(|frame| frame.measure)
        .collect();
    assert!(
        mesures.windows(2).any(|pair| pair[0] > 0),
        "cadres au milieu : {mesures:?}"
    );
    assert_eq!(score.engraving.tbox_texts.len(), 4);
    // The 3.x model also carries losses outside the frames (staff text
    // offsets, legacy hairpin positions); the frames, their credits and their
    // text frames must survive the round trip unchanged.
    let (ecrit, relu) = reecrire(&score);
    assert_eq!(
        score.engraving.vertical_frames, relu.engraving.vertical_frames,
        "{ecrit}"
    );
    assert_eq!(score.engraving.credits, relu.engraving.credits, "{ecrit}");
    assert_eq!(
        score.engraving.tbox_texts, relu.engraving.tbox_texts,
        "{ecrit}"
    );
    assert_eq!(
        score.engraving.style.page_count,
        relu.engraving.style.page_count
    );
    let vertical = score
        .engraving
        .vertical_frames
        .iter()
        .filter(|frame| frame.kind == VerticalFrameKind::Vertical)
        .count();
    let text = score
        .engraving
        .vertical_frames
        .iter()
        .filter(|frame| frame.kind == VerticalFrameKind::Text)
        .count();
    assert_eq!(ecrit.matches("<VBox>").count(), vertical, "{ecrit}");
    assert_eq!(ecrit.matches("<TBox>").count(), text, "{ecrit}");
}

const PARTIE: &str = r#"<Part id="1"><Instrument><Channel><program value="0"/></Channel></Instrument>
      <Staff id="1"/></Part>"#;

const MESURE: &str = r#"<Measure><voice><Chord><durationType>whole</durationType>
      <Note><pitch>60</pitch><tpc>14</tpc></Note></Chord></voice></Measure>"#;

fn partition(cadres: &str, mesures: usize) -> Score {
    let musique = MESURE.repeat(mesures);
    let mscx = format!(
        r#"<museScore version="4.70"><Score><Division>480</Division>
      {PARTIE}
      <Staff id="1">{cadres}{musique}</Staff>
    </Score></museScore>"#
    );
    lire(mscx.as_bytes())
}

#[test]
fn hauteur_marges_ecarts_non_par_defaut() {
    let score = partition(
        r#"<VBox>
          <height>18</height>
          <topGap>2.5</topGap>
          <bottomGap>3.5</bottomGap>
          <leftMargin>1.25</leftMargin>
          <rightMargin>2.25</rightMargin>
          <topMargin>3.25</topMargin>
          <bottomMargin>4.25</bottomMargin>
          <Text><style>title</style><text>Titre</text></Text>
          <Text><style>composer</style><align>left,top</align><text>Compositrice</text></Text>
        </VBox>
        <TBox>
          <height>3</height>
          <topGap>1.5</topGap>
          <bottomGap>2.5</bottomGap>
          <leftMargin>0.5</leftMargin>
          <rightMargin>0.75</rightMargin>
          <topMargin>1.0</topMargin>
          <bottomMargin>1.25</bottomMargin>
          <Text><style>frame</style><align>right,top</align><size>9</size>
            <text>Cadre</text></Text>
        </TBox>"#,
        2,
    );
    let cadre = &score.engraving.vertical_frames[0];
    assert_eq!(
        (
            cadre.height,
            cadre.top_gap,
            cadre.bottom_gap,
            cadre.left_margin,
            cadre.right_margin,
            cadre.top_margin,
            cadre.bottom_margin
        ),
        (18.0, Some(2.5), Some(3.5), 1.25, 2.25, 3.25, 4.25)
    );
    let texte = &score.engraving.vertical_frames[1];
    assert_eq!(texte.kind, VerticalFrameKind::Text);
    assert_eq!(
        (
            texte.height,
            texte.top_gap,
            texte.bottom_gap,
            texte.left_margin,
            texte.right_margin,
            texte.top_margin,
            texte.bottom_margin
        ),
        (3.0, Some(1.5), Some(2.5), 0.5, 0.75, 1.0, 1.25)
    );
    assert_eq!(texte.texts[0].justify, CreditJustify::Right);
    assert_eq!(texte.texts[0].font_size, Some(9.0));
    assert_eq!(score.engraving.credits.len(), 2);
    verifie_aller_retour(&score);
}

#[test]
fn sauts_de_page_et_de_section_sur_les_cadres() {
    let score = partition(
        r#"<VBox>
          <height>10</height>
          <LayoutBreak><subtype>section</subtype><startWithMeasureOne>0</startWithMeasureOne></LayoutBreak>
          <Text><style>title</style><text>Partie</text></Text>
        </VBox>
        <Measure><voice><Chord><durationType>whole</durationType>
          <Note><pitch>60</pitch><tpc>14</tpc></Note></Chord></voice></Measure>
        <TBox>
          <height>1</height>
          <LayoutBreak><subtype>page</subtype></LayoutBreak>
          <Text><style>frame</style><text>Dessous</text></Text>
        </TBox>
        <VBox>
          <height>12</height>
          <Text><style>title</style><text>Page deux</text></Text>
        </VBox>
        <Measure><voice><Chord><durationType>whole</durationType>
          <Note><pitch>62</pitch><tpc>16</tpc></Note></Chord></voice></Measure>
        <VBox>
          <height>8</height>
          <LayoutBreak><subtype>line</subtype></LayoutBreak>
          <Text><style>title</style><text>Fin</text></Text>
        </VBox>"#,
        0,
    );
    assert!(score.measures[0].section_break_before);
    assert!(score.measures[0].section_keeps_numbering);
    assert!(score.engraving.vertical_frames[0].section_break);
    assert!(score.engraving.vertical_frames[1].page_break);
    assert!(score.engraving.vertical_frames[3].line_break);
    assert_eq!(score.engraving.vertical_frames[3].measure, 2);
    assert_eq!(score.engraving.tbox_texts[0].placement, Placement::Below);
    assert_eq!(score.engraving.style.page_count, 2);
    let ecrit = verifie_aller_retour(&score);
    assert_eq!(
        ecrit.matches("<subtype>section</subtype>").count(),
        1,
        "{ecrit}"
    );
    assert_eq!(
        ecrit.matches("<subtype>page</subtype>").count(),
        1,
        "{ecrit}"
    );
    assert_eq!(
        ecrit.matches("<subtype>line</subtype>").count(),
        1,
        "{ecrit}"
    );
    assert_eq!(ecrit.matches("<startWithMeasureOne>").count(), 1, "{ecrit}");
}

#[test]
fn sans_cadres_les_credits_gardent_l_ecriture_actuelle() {
    let source = fs::read(corpus("v4", "dynamics.mscx")).expect("corpus");
    let mut score = lire(&source);
    score.engraving.vertical_frames.clear();
    let ecrit = scoretk_musescore_export::write_mscx(&score).expect("écriture");
    assert_eq!(ecrit.matches("<VBox>").count(), 3, "{ecrit}");
    let relu = lire(ecrit.as_bytes());
    assert_eq!(score.engraving.credits, relu.engraving.credits, "{ecrit}");
    assert_eq!(score.engraving.tbox_texts, relu.engraving.tbox_texts);
}
