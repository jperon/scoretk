// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original : test réduit de la double barre de reprise écrite
// deux fois en MEI. Rédigé en Rust en 2026, sans code C++ distribué.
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

//! `partituer.ly` grave trois barres doubles là où le MusicXML n'en grave que
//! deux : `@right="rptend"` sur la mesure *et* `<barLine form="rptend"/>` dans
//! la couche. Les deux porteurs sont lus par Verovio et produisent chacun une
//! barre. Le `<barLine>` suffit : le lecteur MEI en déduit à la fois
//! `Measure::end_bar_line` et le segment `EndBarLine` (`read_bar_line`).

use scoretk::model::{
    BarLine, BarLineType, ChordRest, Duration, Fraction, Measure, Part, Score, Segment,
    SegmentItem, SegmentType, Track,
};
use scoretk::{read, write, Format, Options};

#[test]
fn a_repeat_end_bar_is_engraved_once() {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Voice", "V"));
    let staff = score.add_staff(part);
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 1));
    measure.end_bar_line = BarLineType::EndRepeat;
    let track = Track::new(staff, 0);
    let mut note = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
    note.set_element(
        track,
        SegmentItem::ChordRest(ChordRest::rest(Duration::whole())),
    );
    measure.add_segment(note);
    let tick = measure.end_tick();
    let mut segment = Segment::new(SegmentType::EndBarLine, tick, 1);
    segment.set_element(
        track,
        SegmentItem::BarLine(BarLine::new(BarLineType::EndRepeat)),
    );
    measure.add_segment(segment);
    score.add_measure(measure);

    let mei = write(&score, Format::Mei, &Options::default()).expect("écriture MEI");
    let text = String::from_utf8(mei.clone()).expect("UTF-8 MEI");
    assert!(text.contains("<barLine form=\"rptend\"/>"), "{text}");
    assert!(
        !text.contains("right=\"rptend\""),
        "the measure-level carrier would engrave a second double bar: {text}"
    );

    let again = read(&mei, Format::Mei).expect("relecture MEI");
    assert_eq!(again.measures[0].end_bar_line, BarLineType::EndRepeat);
    assert!(again.measures[0].segments.iter().any(|segment| {
        segment.kind == SegmentType::EndBarLine
            && matches!(
                segment.element(Track::new(staff, 0)),
                Some(SegmentItem::BarLine(bar)) if bar.kind == BarLineType::EndRepeat
            )
    }));
}
