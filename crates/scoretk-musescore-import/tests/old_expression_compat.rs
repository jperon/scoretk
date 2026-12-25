// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `engraving/rw/compat/compatutils.cpp`
// (`replaceOldWithNewExpressions`) and `engraving/dom/expression.cpp`
// (`mapPropertiesFromOldExpressions`) of MuseScore Studio 4.7.4, Copyright
// (C) MuseScore Limited and others, modified (rewritten in Rust) in 2026.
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
// <https://www.gnu.org/licenses/gpl.html>.

//! Old `StaffText` expressions become `Expression` before 4.10
//! (`rw/compat/compatutils.cpp:166-168,370-412`: `mscVersion() < 410`).

use scoretk_core::model::{Annotation, Fraction, Score, SegmentAnnotation, SegmentType};
use scoretk_musescore_import::{read::read_score, MsczContainer};

fn score_with_rest(version: &str, voice: &str) -> Score {
    let mscx = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<museScore version="{version}"><Score><Division>480</Division>
<Part><Staff id="1"/><trackName>Flute</trackName></Part>
<Staff id="1"><Measure><voice>
  <TimeSig><sigN>4</sigN><sigD>4</sigD></TimeSig>
  {voice}
</voice></Measure></Staff></Score></museScore>"#
    );
    let container = MsczContainer::from_bytes(mscx.as_bytes()).expect("container");
    read_score(&container).expect("score")
}

fn score(version: &str, voice: &str) -> Score {
    score_with_rest(
        version,
        &format!(
            "{voice}<Rest><durationType>measure</durationType><duration>4/4</duration></Rest>"
        ),
    )
}

fn annotations(score: &Score) -> &[SegmentAnnotation] {
    score.measures[0]
        .segments
        .iter()
        .find(|segment| segment.kind == SegmentType::ChordRest)
        .map(|segment| segment.annotations.as_slice())
        .unwrap_or(&[])
}

#[test]
fn staff_text_expression_is_converted_in_3x() {
    let score = score(
        "3.01",
        "<StaffText><style>Expression</style><text>Expression</text></StaffText>",
    );
    let entries = annotations(&score);
    assert_eq!(entries.len(), 1);
    assert!(
        matches!(&entries[0].annotation, Annotation::Expression(_)),
        "{:?}",
        entries[0].annotation
    );
}

#[test]
fn staff_text_expression_is_converted_in_4_00() {
    let score = score(
        "4.00",
        "<StaffText><style>expression</style><text>expr text</text></StaffText>",
    );
    let entries = annotations(&score);
    assert_eq!(entries.len(), 1);
    assert!(
        matches!(&entries[0].annotation, Annotation::Expression(_)),
        "{:?}",
        entries[0].annotation
    );
}

#[test]
fn staff_text_expression_is_kept_from_4_10() {
    let score = score(
        "4.10",
        "<StaffText><style>expression</style><text>expr text</text></StaffText>",
    );
    let entries = annotations(&score);
    assert_eq!(entries.len(), 1);
    assert!(
        matches!(&entries[0].annotation, Annotation::StaffText(_)),
        "{:?}",
        entries[0].annotation
    );
}

#[test]
fn converted_expression_moves_to_the_end_of_the_segment() {
    let score = score(
        "3.02",
        "<StaffText><style>Expression</style><text>dolce</text></StaffText>
         <Dynamic><subtype>mf</subtype></Dynamic>",
    );
    let entries = annotations(&score);
    assert_eq!(entries.len(), 2);
    assert!(
        matches!(&entries[0].annotation, Annotation::Dynamic(_)),
        "{:?}",
        entries[0].annotation
    );
    assert!(
        matches!(&entries[1].annotation, Annotation::Expression(_)),
        "{:?}",
        entries[1].annotation
    );
}

#[test]
fn explicit_offset_keeps_its_offset_and_disables_snapping() {
    let score = score(
        "3.02",
        "<StaffText><style>Expression</style><offset x=\"1\" y=\"5\"/><text>dolce</text></StaffText>",
    );
    let entries = annotations(&score);
    assert_eq!(entries.len(), 1);
    let offset = entries[0].offset.expect("offset");
    assert_eq!((offset.x, offset.y), (1.0, 5.0));
    let Annotation::Expression(text) = &entries[0].annotation else {
        panic!("expression");
    };
    assert!(!text.snap_to_dynamics);
}

#[test]
fn staff_text_expression_at_tick_without_chordrest_is_kept_in_3x() {
    let score = score_with_rest(
        "3.02",
        "<Rest><durationType>quarter</durationType></Rest>
         <location><fractions>1/4</fractions></location>
         <StaffText><style>Expression</style><text>dolce</text></StaffText>",
    );
    let segment = score.measures[0]
        .segments
        .iter()
        .find(|segment| {
            segment.kind == SegmentType::ChordRest && segment.tick == Fraction::new(1, 2)
        })
        .expect("segment created when the old expression is read");
    assert_eq!(segment.annotations.len(), 1);
    assert!(matches!(
        &segment.annotations[0].annotation,
        Annotation::Expression(_)
    ));
}

#[test]
fn staff_text_expression_at_tick_without_chordrest_is_kept_in_4_00() {
    let score = score_with_rest(
        "4.00",
        "<Rest><durationType>quarter</durationType></Rest>
         <location><fractions>1/4</fractions></location>
         <StaffText><style>expression</style><text>dolce</text></StaffText>",
    );
    let segment = score.measures[0]
        .segments
        .iter()
        .find(|segment| {
            segment.kind == SegmentType::ChordRest && segment.tick == Fraction::new(1, 2)
        })
        .expect("segment created when the old expression is read");
    assert_eq!(segment.annotations.len(), 1);
    assert!(matches!(
        &segment.annotations[0].annotation,
        Annotation::Expression(_)
    ));
}

#[test]
fn explicit_default_offset_stays_snapped_and_is_not_copied() {
    for (placement, offset) in [("below", 2.5), ("above", -1.5)] {
        let score = score(
            "3.02",
            &format!(
                "<StaffText><style>Expression</style>\
                 <placement>{placement}</placement>\
                 <offset x=\"0\" y=\"{offset}\"/>\
                 <text>dolce</text></StaffText>"
            ),
        );
        let entries = annotations(&score);
        assert_eq!(entries.len(), 1);
        assert!(entries[0].offset.is_none(), "{placement}");
        let Annotation::Expression(text) = &entries[0].annotation else {
            panic!("expression");
        };
        assert!(text.snap_to_dynamics, "{placement}");
    }
}

#[test]
fn expression_reads_snap_to_dynamics() {
    let score = score(
        "4.60",
        "<Expression><snapToDynamics>0</snapToDynamics><text>dolce</text></Expression>",
    );
    let entries = annotations(&score);
    let Annotation::Expression(text) = &entries[0].annotation else {
        panic!("expression");
    };
    assert!(!text.snap_to_dynamics);
}
