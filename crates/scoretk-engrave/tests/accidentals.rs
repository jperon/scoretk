// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/accidentalslayout.cpp` of MuseScore
// Studio 4.7.4 (tag v4.7.4), Copyright (C) MuseScore Limited and others,
// modified (rewritten in Rust) in 2026.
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

//! Accidentals of the chords of one tick on a staff (`AccidentalsLayout`).

use scoretk_engrave::{DisplayList, Engraver, ItemKind, PageSpec};
use scoretk_musescore_import::{read::read_score, MsczContainer};

const SP: i32 = 1024;

type Box4 = (i32, i32, i32, i32);

/// One 4/4 measure per element of `measures`, each holding its `<voice>`s.
fn engrave(measures: &[String]) -> DisplayList {
    let body: String = measures
        .iter()
        .enumerate()
        .map(|(index, voices)| {
            let time = "<voice><TimeSig><sigN>4</sigN><sigD>4</sigD></TimeSig>";
            let voices = if index == 0 {
                voices.replacen("<voice>", time, 1)
            } else {
                voices.clone()
            };
            format!("<Measure>{voices}</Measure>")
        })
        .collect();
    let mscx = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><museScore version="4.60"><Score>
<Division>480</Division><Part id="1">
<Staff id="1"><StaffType group="pitched"><name>stdNormal</name></StaffType></Staff>
<trackName>Flute</trackName><Instrument id="flute"><longName>Flute</longName></Instrument></Part>
<Staff id="1">{body}</Staff></Score></museScore>"#
    );
    let score =
        read_score(&MsczContainer::from_bytes(mscx.as_bytes()).expect("container")).expect("score");
    Engraver::new(&score, PageSpec::from_score(&score))
        .expect("engrave")
        .page(0)
}

/// A quarter chord of `(pitch, tpc)` notes, each with its sign.
fn chord(notes: &[(u8, i8)]) -> String {
    let notes: String = notes
        .iter()
        .map(|&(pitch, tpc)| {
            let sign = match tpc {
                20..=26 => "<Accidental><subtype>accidentalSharp</subtype></Accidental>",
                6..=12 => "<Accidental><subtype>accidentalFlat</subtype></Accidental>",
                _ => "",
            };
            format!("<Note>{sign}<pitch>{pitch}</pitch><tpc>{tpc}</tpc></Note>")
        })
        .collect();
    format!("<Chord><durationType>quarter</durationType>{notes}</Chord>")
}

fn voice(events: &[String]) -> String {
    format!("<voice>{}</voice>", events.concat())
}

fn rest(duration: &str) -> String {
    format!("<Rest><durationType>{duration}</durationType></Rest>")
}

/// A measure of one chord followed by rests.
fn alone(notes: &[(u8, i8)]) -> Vec<String> {
    vec![voice(&[chord(notes), rest("quarter"), rest("half")])]
}

fn boxes(list: &DisplayList, kind: ItemKind) -> Vec<Box4> {
    let mut boxes: Vec<Box4> = list
        .items
        .iter()
        .filter(|item| item.kind == kind)
        .filter_map(|item| item.bbox(list))
        .collect();
    // Top to bottom.
    boxes.sort_by_key(|b| (b.1 + b.3, b.0));
    boxes
}

/// Overlap of two boxes beyond what the SMuFL cut-outs allow.
fn collide(a: Box4, b: Box4) -> bool {
    let slack = SP / 4;
    a.2.min(b.2) - a.0.max(b.0) > slack && a.3.min(b.3) - a.1.max(b.1) > slack
}

/// No sign touches another sign or a notehead.
fn assert_clear(list: &DisplayList, count: usize) -> Vec<Box4> {
    let signs = boxes(list, ItemKind::Accidental);
    assert_eq!(signs.len(), count, "{signs:?}");
    for (index, &sign) in signs.iter().enumerate() {
        for &other in &signs[index + 1..] {
            assert!(!collide(sign, other), "{sign:?} {other:?}");
        }
        for head in boxes(list, ItemKind::Notehead) {
            assert!(!collide(sign, head), "{sign:?} on {head:?}");
        }
    }
    signs
}

#[test]
fn altered_second_takes_two_columns() {
    // F#4 G#4: the upper sign stays next to the chord (`computeOrdering`).
    let signs = assert_clear(&engrave(&alone(&[(66, 20), (68, 22)])), 2);
    assert!(signs[0].0 > signs[1].0, "{signs:?}");
    assert!(signs[1].2 <= signs[0].0 + SP / 4, "{signs:?}");
}

#[test]
fn cluster_of_three_sharps_takes_three_columns() {
    let signs = assert_clear(&engrave(&alone(&[(66, 20), (68, 22), (70, 24)])), 3);
    let mut lefts: Vec<i32> = signs.iter().map(|b| b.0).collect();
    lefts.sort_unstable();
    assert!(lefts.windows(2).all(|w| w[1] - w[0] > SP / 2), "{signs:?}");
}

#[test]
fn octave_shares_one_column() {
    let signs = assert_clear(&engrave(&alone(&[(61, 21), (73, 21)])), 2);
    assert_eq!(signs[0].0, signs[1].0, "{signs:?}");
}

#[test]
fn flats_a_fourth_apart_share_a_column_or_stay_clear() {
    let signs = assert_clear(&engrave(&alone(&[(63, 11), (68, 10)])), 2);
    // `AccidentalsLayout::stackAccidental` kerns the lower flat under the
    // bowl of the upper one: far less than one column apart.
    assert!((signs[0].0 - signs[1].0).abs() < SP, "{signs:?}");
}

#[test]
fn voices_of_a_tick_stack_together() {
    let list = engrave(&[[
        voice(&[chord(&[(75, 23)]), rest("quarter"), rest("half")]),
        voice(&[chord(&[(73, 21)]), rest("quarter"), rest("half")]),
    ]
    .concat()]);
    assert_clear(&list, 2);
}

#[test]
fn first_altered_note_stands_bar_accidental_distance_from_the_barline() {
    // `horizontalspacing.cpp:1185-1215`: the sign, not the head, is measured.
    let list = engrave(&[voice(&[rest("measure")]), alone(&[(66, 20)]).concat()]);
    let sign = boxes(&list, ItemKind::Accidental)[0];
    let barline = boxes(&list, ItemKind::BarLine)
        .into_iter()
        .filter(|b| b.2 <= sign.0)
        .map(|b| b.2)
        .max()
        .expect("barline before the sign");
    let distance = sign.0 - barline;
    assert!((distance - SP * 65 / 100).abs() <= SP / 10, "{distance}");
}

/// Distance between the first two heads of a measure opening on two 64ths,
/// short enough that the sign does not fit in their duration.
fn head_step(first: (u8, i8), second: (u8, i8)) -> i32 {
    let short = |note| chord(&[note]).replace("quarter", "64th");
    let list = engrave(&[voice(&[short(first), short(second), rest("half")])]);
    let mut lefts: Vec<i32> = boxes(&list, ItemKind::Notehead)
        .iter()
        .map(|b| b.0)
        .collect();
    lefts.sort_unstable();
    lefts[1] - lefts[0]
}

#[test]
fn a_sign_only_widens_the_segment_when_the_heights_cross() {
    // C4 then F5 / F#5: the sign passes above the previous head.
    assert_eq!(head_step((60, 14), (78, 20)), head_step((60, 14), (77, 13)));
    // F5 then F#5: the sign must clear the head.
    assert!(head_step((77, 13), (78, 20)) > head_step((77, 13), (77, 13)));
}

/// A quarter chord whose only note carries an explicit MuseScore accidental
/// subtype (`<Accidental><subtype>…</subtype></Accidental>`).
fn chord_with_subtype(pitch: u8, tpc: i8, subtype: &str) -> String {
    format!(
        "<Chord><durationType>quarter</durationType><Note><Accidental><subtype>{subtype}</subtype></Accidental><pitch>{pitch}</pitch><tpc>{tpc}</tpc></Note></Chord>"
    )
}

fn glyph_names(list: &DisplayList, kind: ItemKind) -> Vec<&'static str> {
    list.items
        .iter()
        .filter(|item| item.kind == kind)
        .filter_map(|item| list.glyph_name(item))
        .collect()
}

#[test]
fn composite_and_triple_accidentals_draw_their_own_glyph() {
    for (subtype, pitch, tpc) in [
        ("accidentalNaturalFlat", 66, 8),
        ("accidentalNaturalSharp", 66, 20),
        ("accidentalTripleFlat", 64, -6),
        ("accidentalTripleSharp", 70, 36),
    ] {
        let list = engrave(&[voice(&[
            chord_with_subtype(pitch, tpc, subtype),
            rest("quarter"),
            rest("half"),
        ])]);
        assert_eq!(glyph_names(&list, ItemKind::Accidental), [subtype]);
    }
}

/// A quarter chord of notes whose accidental XML is given verbatim (the
/// content of `<Accidental>`), e.g. `<bracket>1</bracket><subtype>…</subtype>`.
fn chord_with_accidentals(notes: &[(u8, i8, &str)]) -> String {
    let notes: String = notes
        .iter()
        .map(|&(pitch, tpc, sign)| {
            let sign = if sign.is_empty() {
                String::new()
            } else {
                format!("<Accidental>{sign}</Accidental>")
            };
            format!("<Note>{sign}<pitch>{pitch}</pitch><tpc>{tpc}</tpc></Note>")
        })
        .collect();
    format!("<Chord><durationType>quarter</durationType>{notes}</Chord>")
}

#[test]
fn parenthesized_and_bracketed_accidentals_draw_three_glyphs() {
    for (bracket, left, right) in [
        (1, "accidentalParensLeft", "accidentalParensRight"),
        (2, "accidentalBracketLeft", "accidentalBracketRight"),
    ] {
        let sign = format!("<bracket>{bracket}</bracket><subtype>accidentalFlat</subtype>");
        let c = chord_with_accidentals(&[(66, 8, &sign)]);
        let list = engrave(&[voice(&[c, rest("quarter"), rest("half")])]);
        assert_eq!(
            glyph_names(&list, ItemKind::Accidental),
            [left, "accidentalFlat", right],
            "bracket {bracket}"
        );
        let xs: Vec<i32> = list
            .items
            .iter()
            .filter(|item| item.kind == ItemKind::Accidental)
            .map(|item| item.bbox(&list).unwrap().0)
            .collect();
        assert!(xs[0] < xs[1] && xs[1] < xs[2], "{xs:?}");
    }
}

#[test]
fn parenthesized_flats_a_fourth_apart_stack_without_colliding() {
    // `isExceptionOfFourth` only yields to square brackets
    // (`accidentalslayout.cpp:883-886`); parentheses keep the fourth kerning,
    // but the full shape with both parentheses still has to clear.
    let upper = "<bracket>1</bracket><subtype>accidentalFlat</subtype>";
    let lower = "<bracket>1</bracket><subtype>accidentalFlat</subtype>";
    let c = chord_with_accidentals(&[(63, 11, upper), (68, 10, lower)]);
    let list = engrave(&[voice(&[c, rest("quarter"), rest("half")])]);
    assert_clear(&list, 6);
    let names = glyph_names(&list, ItemKind::Accidental);
    assert_eq!(
        names
            .iter()
            .filter(|n| **n == "accidentalParensLeft")
            .count(),
        2
    );
    assert_eq!(names.iter().filter(|n| **n == "accidentalFlat").count(), 2);
    assert_eq!(
        names
            .iter()
            .filter(|n| **n == "accidentalParensRight")
            .count(),
        2
    );
}
