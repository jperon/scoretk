// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original : test d'intégration des groupes de portées lus
// depuis du LilyPond et conservés dans le modèle, puis écrits en MusicXML,
// MEI et SVG.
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

//! `\new StaffGroup << \new PianoStaff << … >> \new Staff … >>` : le crochet
//! du groupe extérieur et l'accolade du piano doivent survivre à la lecture
//! LilyPond et aux trois écrivains. Le test SVG s'exécute avec la feature
//! `engrave` (`cargo test -p scoretk --features engrave --test ly_groups`).

use scoretk::{read, write, Format, Options};

const NESTED_GROUPS: &str = "\\version \"2.24.0\"\n\\score { \\new StaffGroup << \\new PianoStaff << \\new Staff { c''1 } \\new Staff { \\clef bass c1 } >> \\new Staff { g'1 } >> }\n";

fn score() -> scoretk_core::model::Score {
    read(NESTED_GROUPS.as_bytes(), Format::Ly).expect("lecture LilyPond")
}

#[test]
fn nested_groups_are_kept_in_the_model_and_exported() {
    let score = score();
    assert_eq!(score.staves.len(), 3, "trois portées");
    assert_eq!(score.parts.len(), 1, "une partie partagée par le groupe");
    let brackets: Vec<_> = score.staves[0]
        .brackets
        .iter()
        .map(|bracket| (bracket.kind, bracket.span))
        .collect();
    assert_eq!(brackets, vec![(0, 3), (1, 2)], "crochet puis accolade");
    assert!(score.staves[0].bar_line_span, "barres traversantes");

    let xml = String::from_utf8(
        write(&score, Format::MusicXml, &Options::default()).expect("écriture MusicXML"),
    )
    .expect("UTF-8");
    let bracket_start = xml
        .find("<part-group type=\"start\" number=\"1\">")
        .expect("début du crochet");
    let brace_start = xml
        .find("<part-group type=\"start\" number=\"2\">")
        .expect("début de l'accolade");
    assert!(
        bracket_start < brace_start,
        "groupes imbriqués dans l'ordre"
    );
    assert!(
        bracket_start < brace_start
            && xml[bracket_start..brace_start].contains("<group-symbol>bracket</group-symbol>")
            && xml[brace_start..].contains("<group-symbol>brace</group-symbol>"),
        "symboles bracket/brace : {xml}"
    );
    assert_eq!(xml.matches("<group-barline>yes</group-barline>").count(), 2);
    assert!(!xml.contains("<group-symbol>none</group-symbol>"), "{xml}");
    assert!(
        xml.find("<part-group type=\"stop\" number=\"2\"/>")
            .expect("fin de l'accolade")
            < xml
                .find("<part-group type=\"stop\" number=\"1\"/>")
                .expect("fin du crochet"),
        "les groupes se ferment du plus interne au plus externe"
    );

    let mei =
        String::from_utf8(write(&score, Format::Mei, &Options::default()).expect("écriture MEI"))
            .expect("UTF-8");
    let outer = mei
        .find("<staffGrp symbol=\"bracket\" bar.thru=\"true\">")
        .expect("crochet MEI");
    let inner = mei
        .find("<staffGrp symbol=\"brace\" bar.thru=\"true\">")
        .expect("accolade MEI");
    assert!(
        outer < inner,
        "l'accolade est contenue dans le crochet : {mei}"
    );
    assert!(mei[outer..].contains("</staffGrp>"));
}

#[test]
fn standalone_group_kinds_and_choir_with_piano_are_written() {
    for (context, kind, spanning) in [
        ("StaffGroup", 0, true),
        ("ChoirStaff", 0, false),
        ("PianoStaff", 1, true),
        ("GrandStaff", 1, true),
    ] {
        let source = format!(
            "\\version \"2.24.0\"\n\\score {{ \\new {context} << \\new Staff {{ c''1 }} \\new Staff {{ e''1 }} >> }}"
        );
        let score = read(source.as_bytes(), Format::Ly).expect("lecture LilyPond");
        assert_eq!(score.staves[0].brackets[0].kind, kind, "{context}");
        assert_eq!(score.staves[0].bar_line_span, spanning, "{context}");
        let mei = String::from_utf8(write(&score, Format::Mei, &Options::default()).expect("MEI"))
            .expect("UTF-8");
        let symbol = if kind == 1 { "brace" } else { "bracket" };
        assert!(
            mei.contains(&format!("symbol=\"{symbol}\"")),
            "symbole {symbol} de {context} : {mei}"
        );
    }

    let source = "\\version \"2.24.0\"\n\\score { \\new ChoirStaff << \\new PianoStaff << \\new Staff { c''1 } \\new Staff { \\clef bass c1 } >> \\new Staff { g'1 } >> }";
    let score = read(source.as_bytes(), Format::Ly).expect("lecture LilyPond");
    assert_eq!(
        score.parts.len(),
        2,
        "le PianoStaff garde ses deux portées ensemble"
    );
    assert_eq!(
        score.staves[0]
            .brackets
            .iter()
            .map(|bracket| (bracket.kind, bracket.span))
            .collect::<Vec<_>>(),
        vec![(0, 3), (1, 2)]
    );
    let xml =
        String::from_utf8(write(&score, Format::MusicXml, &Options::default()).expect("MusicXML"))
            .expect("UTF-8");
    assert!(xml.contains("<group-symbol>bracket</group-symbol>"));
    assert!(xml.contains("<group-symbol>brace</group-symbol>"));
}

#[cfg(feature = "engrave")]
#[test]
fn nested_groups_are_drawn_in_svg() {
    let score = score();
    let svg =
        String::from_utf8(write(&score, Format::Svg, &Options::default()).expect("écriture SVG"))
            .expect("UTF-8");
    // Le crochet est un rectangle, l'accolade un glyphe mis à l'échelle
    // (`DisplayItem::scaled`) ; les deux portent la classe `Bracket`.
    assert!(
        svg.contains("<rect class=\"Bracket\" x="),
        "crochet du StaffGroup : {svg}"
    );
    assert!(
        svg.contains("<path class=\"Bracket\" transform=") && svg.contains(" scale("),
        "accolade du PianoStaff : {svg}"
    );
    assert!(
        svg.contains("<rect class=\"BarLine\""),
        "barres de mesure du groupe : {svg}"
    );
}
