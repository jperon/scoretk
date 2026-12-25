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

//! The small cue note of a trill (`TLayout::layoutOrnamentCueNote`,
//! `tlayout.cpp:4230-4268`, and the drawing of its chord).

use scoretk_core::model::{
    Accidental, AccidentalType, Chord, ChordRest, ChordRestKind, Duration, Fraction, Measure, Note,
    NoteHeadType, Part, Score, Segment, SegmentItem, SegmentType, Spanner, SpannerAnchor,
    SpannerNotation, SpannerType, Staff, Track, Trill, TrillCueNote, TrillCueNoteShow,
    TrillOrnament, TrillType,
};
use scoretk_engrave::{omitted_elements, DisplayList, Engraver, Geometry, ItemKind};

type Box4 = (i32, i32, i32, i32);

fn ornament(show: TrillCueNoteShow, cue: Option<TrillCueNote>, interval: &str) -> TrillOrnament {
    TrillOrnament {
        cue_note: cue,
        interval_above: Some(interval.into()),
        show_cue_note: show,
    }
}

fn sharp_cue() -> TrillCueNote {
    TrillCueNote {
        pitch: 75,
        tpc: 23,
        head: NoteHeadType::Quarter,
        accidental: Some(Accidental::new(AccidentalType::Sharp)),
        parentheses: true,
    }
}

/// Four quarter notes (or one rest) in 4/4, with an optional trill.
fn score_with(
    trill: Option<Trill>,
    start: Fraction,
    end: Fraction,
    rest_beat: Option<usize>,
) -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Piano", "Pno."));
    score.add_staff_with(part, Staff::new(part));
    let mut measure = Measure::new(0, Fraction::new(0, 1), Fraction::new(1, 1));
    for beat in 0usize..4 {
        let mut rest = ChordRest::chord(Duration::quarter());
        if rest_beat == Some(beat) {
            rest.kind = ChordRestKind::Rest(scoretk_core::model::Rest::default());
        } else {
            let mut chord = Chord::default();
            let note = score.add_note(Note::new(71, 19));
            chord.notes.push(note);
            rest.kind = ChordRestKind::Chord(chord);
        }
        let mut segment = Segment::new(SegmentType::ChordRest, Fraction::new(beat as i64, 4), 1);
        segment.set_element(Track::from_raw(0), SegmentItem::ChordRest(rest));
        measure.add_segment(segment);
    }
    score.add_measure(measure);
    if let Some(trill) = trill {
        let track = Track::from_raw(0);
        let mut spanner = Spanner::new(
            SpannerType::Trill,
            SpannerAnchor::new(start, track),
            SpannerAnchor::new(end, track),
        );
        spanner.notation = Some(SpannerNotation::Trill(trill));
        score.add_spanner(spanner);
    }
    score
}

/// Four quarter notes in 4/4, with an optional trill from the first to the
/// second note.
fn score(trill: Option<Trill>) -> Score {
    score_with(trill, Fraction::new(0, 1), Fraction::new(1, 4), None)
}

fn page(score: &Score) -> DisplayList {
    Engraver::from_score(score).expect("engrave").page(0)
}

fn bounds(page: &DisplayList, kind: ItemKind) -> Vec<Box4> {
    page.items
        .iter()
        .filter(|item| item.kind == kind)
        .filter_map(|item| item.bbox(page))
        .collect()
}

fn trill(ornament: Option<TrillOrnament>) -> Trill {
    Trill {
        kind: TrillType::TrillLine,
        accidental: None,
        ornament,
    }
}

fn shown_page(ornament: TrillOrnament) -> DisplayList {
    page(&score(Some(trill(Some(ornament)))))
}

#[test]
fn a_terce_draws_the_cue_head_accidental_and_parentheses_and_pushes_the_next_note() {
    let shown = shown_page(ornament(
        TrillCueNoteShow::Auto,
        Some(sharp_cue()),
        "third,major",
    ));
    let hidden = shown_page(ornament(TrillCueNoteShow::Off, None, "third,major"));

    let mut heads = bounds(&shown, ItemKind::Notehead);
    heads.sort_by_key(|b| b.0);
    let mut base = bounds(&hidden, ItemKind::Notehead);
    base.sort_by_key(|b| b.0);
    assert_eq!(heads.len(), base.len() + 1, "cue head drawn");
    assert_eq!(base.len(), 4);

    // The main note does not move; the small cue head follows it and the next
    // whole-size note is pushed right by the cue shape (parenthesis included).
    assert_eq!(heads[0].0, base[0].0, "main head");
    let cue = heads[1];
    let next = heads[2];
    assert!(
        cue.0 > heads[0].2,
        "cue head {cue:?} after main {:?}",
        heads[0]
    );
    assert!(
        next.0 > base[1].0 + scoretk_engrave::style::SP / 10,
        "next note {} vs baseline {} (cue {cue:?})",
        next.0,
        base[1].0
    );
    assert!(
        (cue.2 - cue.0) < (heads[0].2 - heads[0].0) * 4 / 5,
        "small cue head {cue:?} vs main {:?}",
        heads[0]
    );

    let accidentals = bounds(&shown, ItemKind::Accidental);
    assert_eq!(accidentals.len(), 1, "only the cue accidental");
    let accidental = accidentals[0];
    assert!(
        accidental.0 < cue.0,
        "accidental {accidental:?} left of cue {cue:?}"
    );
    assert!(
        (accidental.2 - accidental.0) < (accidental.3 - accidental.1),
        "sharp is narrow: {accidental:?}"
    );

    let parens: Vec<_> = shown
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Parenthesis)
        .filter_map(|item| match item.geometry {
            Geometry::Curve(path) => Some(path),
            _ => None,
        })
        .collect();
    assert_eq!(parens.len(), 2, "left and right parentheses");
    let left = parens.iter().map(|p| p.start.0).min().unwrap();
    let right = parens.iter().map(|p| p.start.0).max().unwrap();
    assert!(left < cue.0, "left paren {left} before cue {cue:?}");
    assert!(right > cue.2, "right paren {right} after cue {cue:?}");
    // They are taller than the cue head and centred on its line.
    let top = parens.iter().map(|p| p.start.1.min(p.end.1)).min().unwrap();
    let bottom = parens.iter().map(|p| p.start.1.max(p.end.1)).max().unwrap();
    assert!(
        top < cue.1 && bottom > cue.3,
        "parens [{top}, {bottom}] around {cue:?}"
    );
}

#[test]
fn a_second_hides_the_cue_in_auto_mode() {
    let auto = shown_page(ornament(
        TrillCueNoteShow::Auto,
        Some(sharp_cue()),
        "second,minor",
    ));
    let hidden = shown_page(ornament(TrillCueNoteShow::Off, None, "second,minor"));
    assert_eq!(auto.items, hidden.items);
}

#[test]
fn off_never_draws_the_cue() {
    let off = shown_page(ornament(
        TrillCueNoteShow::Off,
        Some(sharp_cue()),
        "third,major",
    ));
    let none = shown_page(ornament(TrillCueNoteShow::Off, None, "third,major"));
    assert_eq!(off.items, none.items);
}

#[test]
fn on_draws_the_cue_even_for_a_second() {
    let on = shown_page(ornament(
        TrillCueNoteShow::On,
        Some(sharp_cue()),
        "second,minor",
    ));
    let hidden = shown_page(ornament(TrillCueNoteShow::Auto, None, "second,minor"));
    assert_eq!(bounds(&on, ItemKind::Notehead).len(), 5);
    assert_eq!(bounds(&on, ItemKind::Parenthesis).len(), 2);
    assert_eq!(bounds(&hidden, ItemKind::Notehead).len(), 4);
    assert_eq!(bounds(&hidden, ItemKind::Parenthesis).len(), 0);
}

#[test]
fn a_missing_cue_chord_is_reported_not_invented() {
    let score = score(Some(trill(Some(ornament(
        TrillCueNoteShow::Auto,
        None,
        "third,major",
    )))));
    assert_eq!(bounds(&page(&score), ItemKind::Notehead).len(), 4);
    let report = omitted_elements(&score, &Default::default());
    assert!(
        report
            .losses
            .iter()
            .any(|loss| loss.item == "trill-cue-note"),
        "{:?}",
        report.losses
    );
}
#[test]
fn an_end_bar_line_keeps_clear_of_the_cue_parenthesis() {
    let score = score_with(
        Some(trill(Some(ornament(
            TrillCueNoteShow::Auto,
            Some(sharp_cue()),
            "third,major",
        )))),
        Fraction::new(3, 4),
        Fraction::new(1, 1),
        None,
    );
    let page = page(&score);
    let parens = bounds(&page, ItemKind::Parenthesis);
    assert_eq!(parens.len(), 2, "the cue parentheses are drawn");
    let paren_right = parens.iter().map(|b| b.2).max().unwrap();
    let bar_left = bounds(&page, ItemKind::BarLine)
        .into_iter()
        .map(|b| b.0)
        .min()
        .expect("end bar line");
    assert!(
        bar_left > paren_right,
        "bar line {bar_left} must not overlap the cue parenthesis right edge {paren_right}"
    );
}

#[test]
fn a_following_rest_is_pushed_by_the_cue_note() {
    let visible = page(&score_with(
        Some(trill(Some(ornament(
            TrillCueNoteShow::Auto,
            Some(sharp_cue()),
            "third,major",
        )))),
        Fraction::new(0, 1),
        Fraction::new(1, 4),
        Some(1),
    ));
    let hidden = page(&score_with(
        Some(trill(Some(ornament(
            TrillCueNoteShow::Off,
            None,
            "third,major",
        )))),
        Fraction::new(0, 1),
        Fraction::new(1, 4),
        Some(1),
    ));
    let rest_x = |list: &DisplayList| {
        bounds(list, ItemKind::Rest)
            .into_iter()
            .map(|b| b.0)
            .min()
            .expect("following rest")
    };
    assert!(
        rest_x(&visible) > rest_x(&hidden),
        "rest {} must move right of {}",
        rest_x(&visible),
        rest_x(&hidden)
    );
}
