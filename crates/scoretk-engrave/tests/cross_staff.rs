// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/dom/note.cpp`, `dom/chord.cpp` and
// `rendering/score/chordlayout.cpp`, `beamlayout.cpp`, `systemlayout.cpp` of
// MuseScore Studio 4.7.4 (tag v4.7.4), Copyright (C) MuseScore Limited and
// others, modified (rewritten in Rust) in 2026.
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

//! Chords moved to the other staff of a piano (`staffMove`). The expected
//! placements are those of the MuseScore 4.7.4 SVG of
//! `scripts/oracle/engrave/signes/signe-portees-croisees.mscx`.

use scoretk_engrave::{DisplayItem, DisplayList, Engraver, Geometry, ItemKind, PageSpec};
use scoretk_musescore_import::{read::read_score, MsczContainer};

const SP: i32 = 1024;

/// A two-staff piano (treble, bass), one 4/4 measure; `upper` and `lower` are
/// the `<voice>` elements of the two staves.
fn piano(upper: &str, lower: &str) -> String {
    // The time signature opens the first voice.
    let measure = |voices: &str| {
        let time = "<voice><TimeSig><sigN>4</sigN><sigD>4</sigD></TimeSig>";
        format!("<Measure>{}</Measure>", voices.replacen("<voice>", time, 1))
    };
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><museScore version="4.60"><Score>
<Division>480</Division><Part id="1">
<Staff id="1"><StaffType group="pitched"><name>stdNormal</name></StaffType>
<bracket type="1" span="2" col="0"/><barLineSpan>1</barLineSpan></Staff>
<Staff id="2"><StaffType group="pitched"><name>stdNormal</name></StaffType>
<defaultClef>F</defaultClef></Staff>
<trackName>Piano</trackName><Instrument id="piano"><longName>Piano</longName>
<instrumentId>keyboard.piano</instrumentId><clef staff="2">F</clef></Instrument></Part>
<Staff id="1">{}</Staff><Staff id="2">{}</Staff></Score></museScore>"#,
        measure(upper),
        measure(lower),
    )
}

/// A quarter chord of one note, moved by `staff_move` staves.
fn note(pitch: u8, tpc: i8, staff_move: i8) -> String {
    chord(pitch, tpc, staff_move, "")
}

fn chord(pitch: u8, tpc: i8, staff_move: i8, extra: &str) -> String {
    format!(
        "<Chord><staffMove>{staff_move}</staffMove><durationType>quarter</durationType>\
         {extra}<Note><pitch>{pitch}</pitch><tpc>{tpc}</tpc></Note></Chord>"
    )
}

fn voice(events: &[String]) -> String {
    format!("<voice>{}</voice>", events.concat())
}

fn rest(duration: &str) -> String {
    format!("<Rest><durationType>{duration}</durationType></Rest>")
}

fn engrave(mscx: &str) -> DisplayList {
    let score =
        read_score(&MsczContainer::from_bytes(mscx.as_bytes()).expect("container")).expect("score");
    Engraver::new(&score, PageSpec::from_score(&score))
        .expect("engrave")
        .page(0)
}

/// Top line of the upper and of the lower staff.
fn tops(list: &DisplayList) -> (i32, i32) {
    let mut lines: Vec<i32> = list
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::StaffLine)
        .filter_map(|item| item.bbox(list))
        .map(|b| (b.1 + b.3) / 2)
        .collect();
    lines.sort_unstable();
    lines.dedup();
    assert_eq!(lines.len(), 10, "{lines:?}");
    (lines[0], lines[5])
}

fn of_kind(list: &DisplayList, kind: ItemKind) -> Vec<&DisplayItem> {
    list.items.iter().filter(|item| item.kind == kind).collect()
}

/// `(model staff, left, vertical centre)` of each notehead, left to right.
fn heads(list: &DisplayList) -> Vec<(usize, i32, i32)> {
    let mut heads: Vec<_> = of_kind(list, ItemKind::Notehead)
        .into_iter()
        .map(|item| {
            let b = item.bbox(list).expect("head box");
            (item.source.staff().expect("staff"), b.0, (b.1 + b.3) / 2)
        })
        .collect();
    heads.sort_by_key(|head| head.1);
    heads
}

/// The line, in half spaces below `top`, of a head centre.
fn line(centre: i32, top: i32) -> i32 {
    (centre - top + SP / 4).div_euclid(SP / 2)
}

/// True when the stem of the only chord goes up from its head.
fn stem_up(list: &DisplayList) -> bool {
    let head = heads(list)[0].2;
    let stem = of_kind(list, ItemKind::Stem)[0].bbox(list).expect("stem");
    (stem.1 + stem.3) / 2 < head
}

#[test]
fn moved_down_note_takes_the_bass_clef_of_the_lower_staff() {
    // G3, `note.cpp:2905-2933`: the fourth space of the bass clef.
    let list = engrave(&piano(
        &voice(&[note(55, 15, 1), rest("quarter"), rest("half")]),
        &voice(&[rest("whole")]),
    ));
    let (_, lower) = tops(&list);
    let head = heads(&list)[0];
    assert_eq!(line(head.2, lower), 1);
    // The identity stays that of the model staff.
    assert_eq!(head.0, 0);
}

#[test]
fn moved_up_note_takes_the_treble_clef_of_the_upper_staff() {
    // E5: the fourth space of the treble clef.
    let list = engrave(&piano(
        &voice(&[rest("whole")]),
        &voice(&[note(76, 18, -1), rest("quarter"), rest("half")]),
    ));
    let (upper, _) = tops(&list);
    let head = heads(&list)[0];
    assert_eq!(line(head.2, upper), 1);
    assert_eq!(head.0, 1);
}

#[test]
fn ledger_lines_are_those_of_the_destination_staff() {
    // Middle C moved down sits on the first ledger line above the bass staff.
    let list = engrave(&piano(
        &voice(&[note(60, 14, 1), rest("quarter"), rest("half")]),
        &voice(&[rest("whole")]),
    ));
    let (_, lower) = tops(&list);
    let ledgers = of_kind(&list, ItemKind::LedgerLine);
    assert_eq!(ledgers.len(), 1);
    let b = ledgers[0].bbox(&list).expect("ledger box");
    assert_eq!((b.1 + b.3) / 2, lower - SP);
}

#[test]
fn moved_chord_stems_toward_its_own_staff() {
    // `computeUp` (`chordlayout.cpp:1601-1603`): up = staffMove > 0.
    let down = engrave(&piano(
        &voice(&[note(48, 14, 1), rest("quarter"), rest("half")]),
        &voice(&[rest("whole")]),
    ));
    let up = engrave(&piano(
        &voice(&[rest("whole")]),
        &voice(&[note(72, 14, -1), rest("quarter"), rest("half")]),
    ));
    // Both pitches would stem the other way on their destination staff.
    assert!(stem_up(&down));
    assert!(!stem_up(&up));
}

#[test]
fn accidental_state_is_that_of_the_destination_staff() {
    // `cmdUpdateNotes` (`chord.cpp:1140-1215`): the lower staff already has
    // its F sharp, so the one moved there shows no sign.
    let sharp = "<Accidental><subtype>accidentalSharp</subtype></Accidental>";
    let pair = |staff_move| {
        let signed = |staff_move| {
            format!(
                "<Chord><staffMove>{staff_move}</staffMove><durationType>quarter</durationType>\
                 <Note>{sharp}<pitch>54</pitch><tpc>20</tpc></Note></Chord>"
            )
        };
        engrave(&piano(
            &voice(&[rest("quarter"), signed(staff_move), rest("half")]),
            &voice(&[signed(0), rest("quarter"), rest("half")]),
        ))
    };
    assert_eq!(of_kind(&pair(1), ItemKind::Accidental).len(), 1);
    assert_eq!(of_kind(&pair(0), ItemKind::Accidental).len(), 2);
}

#[test]
fn moved_chord_collides_with_the_voice_of_the_destination_staff() {
    // B3 moved down, stem up, against the lower staff's A3, stem down: a second.
    let other = chord(57, 17, 0, "<StemDirection>down</StemDirection>");
    let x = |lower: &str| {
        let list = engrave(&piano(
            &voice(&[note(59, 19, 1), rest("quarter"), rest("half")]),
            lower,
        ));
        let mut heads = heads(&list);
        let mut others = heads.clone();
        heads.retain(|head| head.0 == 0);
        others.retain(|head| head.0 == 1);
        (heads[0].1, others.first().map(|head| head.1))
    };
    let (moved, other_x) = x(&voice(&[other, rest("quarter"), rest("half")]));
    assert_ne!(moved, other_x.expect("own head"));
}

#[test]
fn move_out_of_the_part_is_cancelled() {
    // `checkStaffMoveValidity` (`chordrest.cpp:1297-1333`).
    let list = engrave(&piano(
        &voice(&[rest("whole")]),
        &voice(&[note(48, 14, 1), rest("quarter"), rest("half")]),
    ));
    let (_, lower) = tops(&list);
    assert_eq!(line(heads(&list)[0].2, lower), 5);
}

#[test]
fn staff_receiving_moved_chords_is_not_hidden() {
    // `systemlayout.cpp:654-660`.
    let mscx = piano(
        &voice(&[note(55, 15, 1), rest("quarter"), rest("half")]),
        &voice(&[rest("whole")]),
    );
    let score =
        read_score(&MsczContainer::from_bytes(mscx.as_bytes()).expect("container")).expect("score");
    let mut spec = PageSpec::from_score(&score);
    spec.hide_empty_staves = true;
    spec.dont_hide_staves_in_first_system = false;
    let list = Engraver::new(&score, spec).expect("engrave").page(0);
    let (_, lower) = tops(&list);
    assert_eq!(line(heads(&list)[0].2, lower), 1);
}

/// An explicit beam over chords given as `(value, pitch, tpc, staff move)`.
fn beamed(chords: &[(&str, u8, i8, i8)]) -> String {
    let chords: String = chords
        .iter()
        .map(|&(duration, pitch, tpc, staff_move)| {
            chord(pitch, tpc, staff_move, "").replace("quarter", duration)
        })
        .collect();
    format!("<Beam></Beam>{chords}")
}

/// Engraves a beam alone on the upper staff, over a silent lower one.
fn upper_beam(chords: &[(&str, u8, i8, i8)]) -> DisplayList {
    let events = [beamed(chords), rest("half"), rest("quarter")];
    engrave(&piano(&voice(&events), &voice(&[rest("whole")])))
}

/// `(y1, y2)` of the centre line of each beam, in drawing order.
fn beams(list: &DisplayList) -> Vec<(i32, i32)> {
    of_kind(list, ItemKind::Beam)
        .into_iter()
        .map(|item| match item.geometry {
            Geometry::Beam { y1, y2, width, .. } => (y1 + width / 2, y2 + width / 2),
            _ => panic!("not a beam"),
        })
        .collect()
}

/// `(top, bottom)` of each stem, left to right.
fn stems(list: &DisplayList) -> Vec<(i32, i32)> {
    let mut stems: Vec<_> = of_kind(list, ItemKind::Stem)
        .into_iter()
        .map(|item| item.bbox(list).expect("stem"))
        .collect();
    stems.sort_by_key(|b| b.0);
    stems.into_iter().map(|b| (b.1, b.3)).collect()
}

#[test]
fn cross_beam_stems_point_toward_the_beam_from_both_staves() {
    // `computeUpBeamCase` (`chordlayout.cpp:1276-1279`).
    let list = upper_beam(&[("eighth", 72, 14, 0), ("eighth", 55, 15, 1)]);
    let beam = beams(&list)[0];
    let (heads, stems) = (heads(&list), stems(&list));
    assert!(heads[0].2 < beam.0 && heads[1].2 > beam.1);
    // Down from the upper head to the beam, up from the lower one.
    assert!((stems[0].0 - heads[0].2).abs() < SP / 2 && stems[0].1 > heads[0].2 + SP);
    assert!((stems[1].1 - heads[1].2).abs() < SP / 2 && stems[1].0 < heads[1].2 - SP);
}

#[test]
fn cross_beam_lies_midway_between_the_default_stem_tips() {
    // `calculateAnchorsCross` (`beamtremololayout.cpp:920-945`): C5 stems
    // down 3.5 sp from line 3, C3 up 3.5 sp from line 5, each tip pulled
    // back half a beam. Two notes: the slant follows their distance (`:952`).
    let list = upper_beam(&[("eighth", 72, 14, 0), ("eighth", 48, 14, 1)]);
    let (upper, lower) = tops(&list);
    let (y1, y2) = beams(&list)[0];
    assert!(((y1 + y2) / 2 - upper - ((lower - upper) / 2 + 2 * SP)).abs() <= 2);
    // Falling to the right, by whole quarter spaces.
    assert!(y2 > y1 && (y2 - y1) % (SP / 4) == 0, "{}", y2 - y1);
}

#[test]
fn cross_beam_slant_follows_the_two_staves() {
    // Witness, measure 4: the first beam's staves contradict each other and
    // it is flat, the second rises by half a space in MuseScore.
    let flat = upper_beam(&[
        ("eighth", 72, 14, 0),
        ("eighth", 76, 18, 0),
        ("eighth", 55, 15, 1),
        ("eighth", 52, 18, 1),
    ]);
    let (y1, y2) = beams(&flat)[0];
    assert_eq!(y1, y2);
    let rising = upper_beam(&[
        ("eighth", 52, 18, 1),
        ("eighth", 55, 15, 1),
        ("eighth", 72, 14, 0),
        ("eighth", 76, 18, 0),
    ]);
    let (y1, y2) = beams(&rising)[0];
    assert_eq!(y1 - y2, SP / 2);
}

#[test]
fn second_beam_across_staves_lengthens_the_stems_it_lies_beyond() {
    // `createBeamSegment` (`beamlayout.cpp:1172-1205`): one stem each way,
    // the tie goes to the beam's own direction, down, so the sixteenth beam
    // lies above; the lower stem reaches it (`:1147-1163`).
    let list = upper_beam(&[("16th", 72, 14, 0), ("16th", 55, 15, 1)]);
    let beams = beams(&list);
    assert_eq!(beams.len(), 2);
    assert_eq!(beams[0].0 - beams[1].0, 3 * SP / 4);
    let stems = stems(&list);
    assert!(
        (stems[1].0 - beams[1].1).abs() <= SP / 8,
        "{stems:?} {beams:?}"
    );
}

#[test]
fn a_beam_between_two_staves_keeps_both_stems_at_their_minimum_length() {
    // `minVertSpaceForCrossStaffBeams` (`systemlayout.cpp:2601-2680`): C3
    // under the treble staff (line 17) with a stem of 11 quarter spaces, C5
    // over the bass one (line -9) with another, less the beam both cross:
    // 8.5 + 2.75 + 4.5 + 2.75 - 0.5 = 18 sp between the staff tops.
    let events = [
        beamed(&[("eighth", 48, 14, 0), ("eighth", 72, 14, 1)]),
        rest("half"),
        rest("quarter"),
    ];
    let score = piano(&voice(&events), &voice(&[rest("whole")])).replace(
        "</Division>",
        "</Division><Style><enableVerticalSpread>0</enableVerticalSpread></Style>",
    );
    let (upper, lower) = tops(&engrave(&score));
    assert_eq!(lower - upper, 18 * SP);
}

#[test]
fn a_slur_on_its_own_staff_ignores_the_chords_moved_off_it() {
    // `slurtielayout.cpp:1198`: the slur between the two F4 does not dip to
    // the chords drawn on the bass staff.
    let slur = |side: &str, fraction: &str| {
        let kind = if side == "next" { "<Slur></Slur>" } else { "" };
        format!(
            r#"<Spanner type="Slur">{kind}<{side}><location><fractions>{fraction}</fractions></location></{side}></Spanner>"#
        )
    };
    let events = [
        chord(65, 13, 0, &slur("next", "3/4")),
        chord(48, 14, 1, ""),
        chord(48, 14, 1, ""),
        chord(65, 13, 0, &slur("prev", "-3/4")),
    ];
    let list = engrave(&piano(&voice(&events), &voice(&[rest("whole")])));
    let slur = of_kind(&list, ItemKind::Slur)[0].bbox(&list).expect("slur");
    let (upper, lower) = tops(&list);
    assert!(
        slur.3 < (upper + 4 * SP + lower) / 2,
        "{slur:?} {upper} {lower}"
    );
}

#[test]
fn a_beamed_tuplet_over_two_staves_has_no_bracket() {
    // `isCross` (`tuplet.cpp:228-231`): the n-olet holds the whole beam, so
    // only its number is drawn, whatever the stem directions.
    let eighth =
        |pitch, tpc, staff_move| chord(pitch, tpc, staff_move, "").replace("quarter", "eighth");
    let triplet = format!(
        "<Tuplet><normalNotes>2</normalNotes><actualNotes>3</actualNotes>\
         <baseNote>eighth</baseNote></Tuplet><Beam></Beam>{}{}{}<endTuplet/>",
        eighth(52, 18, 1),
        eighth(64, 18, 0),
        eighth(68, 22, 0),
    );
    let events = [triplet, rest("quarter"), rest("half")];
    let list = engrave(&piano(&voice(&events), &voice(&[rest("whole")])));
    let marks = of_kind(&list, ItemKind::Tuplet);
    assert_eq!(marks.len(), 1, "{marks:?}");
}
