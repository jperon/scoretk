// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original : tests réduits des textes que Verovio grave dans
// les deux voies MusicXML et MEI. Rédigé en Rust en 2026.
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

use scoretk_core::model::{
    Fraction, Jump, Marker, MarkerType, Measure, Part, Placement, RepeatMark, Score, StaffId, Track,
};
use scoretk_gabc_import::read_gabc;
use scoretk_mei_export::write_mei;
use scoretk_mei_import::read_mei;

#[test]
fn jump_prints_its_text_and_keeps_its_target() {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Voice", "V"));
    let staff = score.add_staff(part);
    score
        .measures
        .push(Measure::new(0, Fraction::ZERO, Fraction::ONE));
    let jump = Jump::new(
        "D.S. al Fine",
        "segno",
        "fine",
        "",
        Placement::Above,
        Track::new(StaffId::from_index(staff.index()), 0),
    );
    score.measures[0].repeat_marks.push(RepeatMark::Jump(jump));

    let mei = write_mei(&score).expect("MEI export");
    assert!(
        mei.contains(">D.S. al Fine</repeatMark>"),
        "Verovio engraves the repeatMark text: {mei}"
    );
    assert!(mei.contains("label=\"segno\""), "{mei}");

    let back = read_mei(mei.as_bytes()).expect("MEI import");
    let Some(RepeatMark::Jump(jump)) = back.measures[0].repeat_marks.first() else {
        panic!("no jump after the MEI round trip");
    };
    assert_eq!(jump.text, "D.S. al Fine");
    assert_eq!(jump.jump_to, "segno");
}

#[test]
fn marker_prints_its_text_and_keeps_its_label() {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Voice", "V"));
    let staff = score.add_staff(part);
    score
        .measures
        .push(Measure::new(0, Fraction::ZERO, Fraction::ONE));
    let marker = Marker {
        kind: MarkerType::Fine,
        label: "fine".to_owned(),
        text: "Fine".to_owned(),
        placement: Placement::Above,
        track: Track::new(StaffId::from_index(staff.index()), 0),
        tick: None,
        visible: true,
    };
    score.measures[0]
        .repeat_marks
        .push(RepeatMark::Marker(marker));

    let mei = write_mei(&score).expect("MEI export");
    assert!(
        mei.contains(">Fine</repeatMark>"),
        "MusicXML engraves 'Fine', not the internal label: {mei}"
    );
    assert!(mei.contains("label=\"fine\""), "{mei}");

    let back = read_mei(mei.as_bytes()).expect("MEI import");
    let Some(RepeatMark::Marker(marker)) = back.measures[0].repeat_marks.first() else {
        panic!("no marker after the MEI round trip");
    };
    assert_eq!(marker.label, "fine");
    assert_eq!(marker.text, "Fine");
}

#[test]
fn gregorian_above_text_is_engraved_as_a_direction() {
    let chant = "name: Test;\n%%\n(c3) ([alt:Organum]k)ý(g)ri(e)ie(g) (;)\n";
    let score = read_gabc(chant).expect("GABC import");
    let mei = write_mei(&score).expect("CMN MEI export");
    assert!(
        mei.contains(">Organum</dir>"),
        "MusicXML engraves the [alt:] text as a direction: {mei}"
    );
}
