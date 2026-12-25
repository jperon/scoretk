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
//! `omitted_elements`: what the engraver does not draw is listed, and only that.

use scoretk_core::model::{
    Accidental, AccidentalType, BarLineType, ChordLineType, Clef, ClefType, Fermata, FermataType,
    FiguredBass, FretDiagram, FretOrientation, GraceChord, GraceType, Hairpin, HairpinType,
    Harmony, NoteHeadType, OttavaType, PedalInfo, RehearsalFrame, RehearsalMark, RichText, Segment,
    SpannerNotation, TboxText, TimeSig, TimeSigType, Track, TremoloBar, Trill, TrillType,
};
use scoretk_core::model::{
    Annotation, Arpeggio, ArpeggioType, Articulation, ArticulationType, Chord, ChordRest,
    ChordRestKind, Duration, Dynamic, Fingering, Fraction, Measure, Note, Ornament, OrnamentType,
    Part, Score, SegmentItem, SegmentType, Spanner, SpannerAnchor, SpannerType, Staff, Tremolo,
    TremoloKind,
};
use scoretk_engrave::{omitted_elements, EngraveOptions, MeasureRange};

/// Two 4/4 measures on one staff; `edit` fills the chord of the first one.
fn score(edit: impl FnOnce(&mut Chord, &mut Note), annotations: Vec<Annotation>) -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Piano", "Pno."));
    score.add_staff_with(part, Staff::new(part));
    let len = Fraction::new(1, 1);
    let mut edit = Some(edit);
    let mut annotations = Some(annotations);
    for index in 0..2 {
        let tick = Fraction::new(index as i64, 1);
        let mut chord = Chord::default();
        let mut note = Note::new(60, 14);
        if let Some(edit) = edit.take() {
            edit(&mut chord, &mut note);
        }
        chord.notes.push(score.add_note(note));
        let mut rest = ChordRest::chord(Duration::quarter());
        rest.kind = ChordRestKind::Chord(chord);
        let mut segment = Segment::new(SegmentType::ChordRest, tick, 1);
        segment.set_element(Track::from_raw(0), SegmentItem::ChordRest(rest));
        for annotation in annotations.take().unwrap_or_default() {
            segment.add_annotation(Track::from_raw(0), annotation);
        }
        let mut measure = Measure::new(index, tick, len);
        measure.add_segment(segment);
        score.add_measure(measure);
    }
    score
}

fn marked(chord: &mut Chord, note: &mut Note) {
    chord
        .articulations
        .push(Articulation::new(ArticulationType::Spiccato));
    // Drawn, so not listed.
    chord
        .articulations
        .push(Articulation::new(ArticulationType::Staccato));
    chord
        .ornaments
        .push(Ornament::new(OrnamentType::MordentLong));
    // Drawn, so not listed.
    chord.ornaments.push(Ornament::new(OrnamentType::TrillMark));
    // Drawn, so not listed.
    chord.arpeggio = Some(Arpeggio::new(ArpeggioType::Normal));
    // Drawn, so not listed.
    chord.tremolo = Some(Tremolo {
        kind: TremoloKind::Single,
        count: 3,
    });
    // Markup is not drawn, plain text is.
    note.fingerings
        .push(Fingering::new("<sym>fingering1</sym>"));
    note.fingerings.push(Fingering::new("1"));
}

fn text_line(score: &mut Score) {
    let anchor = |tick| SpannerAnchor::new(Fraction::new(tick, 4), Track::from_raw(0));
    score.add_spanner(Spanner::new(SpannerType::TextLine, anchor(0), anchor(1)));
}

fn items(score: &Score, options: &EngraveOptions) -> Vec<String> {
    let mut items: Vec<String> = omitted_elements(score, options)
        .losses
        .iter()
        .map(|loss| loss.item.to_string())
        .collect();
    items.sort();
    items
}

#[test]
fn one_loss_per_omitted_element() {
    let mut score = score(marked, vec![Annotation::Dynamic(Dynamic::new("dolce"))]);
    text_line(&mut score);
    assert_eq!(
        items(&score, &EngraveOptions::default()),
        [
            "articulation-spiccato",
            "dynamic",
            "fingering",
            "ornament",
            "text-line",
        ]
    );
    for loss in omitted_elements(&score, &EngraveOptions::default()).losses {
        assert_eq!(loss.tick, Some(Fraction::new(0, 1)), "{}", loss.item);
        assert_eq!(loss.track, Some(Track::from_raw(0)), "{}", loss.item);
    }
}

#[test]
fn horizontal_fret_diagram_is_still_listed() {
    // Only the vertical orientation is drawn for now; a visible horizontal
    // diagram stays in the omitted report (docs/agents/engraving.md § 137).
    let diagram = FretDiagram {
        orientation: FretOrientation::Horizontal,
        ..FretDiagram::default()
    };
    let mut chord_symbol = Harmony::new("C");
    chord_symbol.fret_diagram = Some(diagram);
    let score = score(|_, _| {}, vec![Annotation::Harmony(chord_symbol)]);
    assert_eq!(items(&score, &EngraveOptions::default()), ["fret-diagram"]);
}

#[test]
fn drawn_elements_are_not_listed() {
    let score = score(|_, _| {}, vec![Annotation::Dynamic(Dynamic::new("mf"))]);
    assert!(items(&score, &EngraveOptions::default()).is_empty());
}

#[test]
fn hidden_elements_and_empty_texts_are_not_listed() {
    let mut hidden = Dynamic::new("dolce");
    hidden.visible = false;
    let mut score = score(
        |chord, note| {
            let mut articulation = Articulation::new(ArticulationType::Staccato);
            articulation.visible = false;
            chord.articulations.push(articulation);
            let mut fingering = Fingering::new("1");
            fingering.visible = false;
            note.fingerings.push(fingering);
        },
        vec![
            Annotation::Dynamic(hidden),
            Annotation::Dynamic(Dynamic::new("")),
        ],
    );
    text_line(&mut score);
    score.spanners[0].visible = false;
    assert!(items(&score, &EngraveOptions::default()).is_empty());
}

#[test]
fn excluded_measures_parts_and_staves_are_not_listed() {
    let mut score = score(marked, vec![Annotation::Dynamic(Dynamic::new("dolce"))]);
    text_line(&mut score);
    let range = EngraveOptions {
        measure_range: Some(MeasureRange { start: 1, end: 2 }),
        ..EngraveOptions::default()
    };
    assert!(items(&score, &range).is_empty());
    let parts = EngraveOptions {
        exclude_parts: vec![0],
        ..EngraveOptions::default()
    };
    assert!(items(&score, &parts).is_empty());
    score.staves[0].visible = false;
    assert!(items(&score, &EngraveOptions::default()).is_empty());
}

/// The remaining omitted elements, one of each.
#[test]
fn every_other_omitted_element_is_listed_once() {
    let mut circled = RehearsalMark::new("A");
    circled.frame = RehearsalFrame::Circle;
    let mut chord_symbol = Harmony::new("C");
    chord_symbol.fret_diagram = Some(FretDiagram::default());
    let mut score = score(
        |chord, note| {
            chord.chord_line = Some(ChordLineType::Fall);
            let grace = GraceChord::new(GraceType::Acciaccatura, Duration::quarter());
            chord.grace_chords.push(grace);
            // A legacy head type without a MuseScore 4.7.4 table column is
            // still drawn as a plain quarter head and reported here.
            note.head = NoteHeadType::Cross;
            note.parentheses = true;
            note.ghost = true;
            // A raw unknown type is the only accidental kind still omitted;
            // composite, triple and bracketed signs are drawn.
            let mut accidental = Accidental::new(AccidentalType::Other(99));
            accidental.bracket = true;
            accidental.parentheses = true;
            note.accidental = Some(accidental);
        },
        vec![
            Annotation::FiguredBass(FiguredBass::default()),
            Annotation::TremoloBar(TremoloBar::default()),
            Annotation::Other {
                kind: "Sticking".to_string(),
                text: "L".to_string(),
                placement: Default::default(),
            },
            Annotation::Fermata(Fermata::new(FermataType::Curlew)),
            Annotation::Harmony(chord_symbol),
            Annotation::RehearsalMark(circled),
        ],
    );
    // A grace chord without a note draws no slash: give it one.
    let grace_note = score.add_note(Note::new(62, 16));
    let headers = |kind, item| {
        let mut segment = Segment::new(kind, Fraction::new(0, 1), 1);
        segment.set_element(Track::from_raw(0), item);
        segment
    };
    let measure = &mut score.measures[0];
    let chord_segment = &mut measure.segments[0];
    if let Some(SegmentItem::ChordRest(cr)) = chord_segment.element_mut(Track::from_raw(0)) {
        if let ChordRestKind::Chord(chord) = &mut cr.kind {
            chord.grace_chords[0].chord.notes.push(grace_note);
        }
    }
    let mut time = TimeSig::new(2, 2);
    time.kind = TimeSigType::CutBach;
    measure.segments.splice(
        0..0,
        [
            headers(
                SegmentType::Clef,
                SegmentItem::Clef(Clef::new(ClefType::Perc)),
            ),
            headers(SegmentType::TimeSig, SegmentItem::TimeSig(time)),
        ],
    );
    measure.end_bar_line = BarLineType::Dashed;
    score.measures[1].start_bar_line = BarLineType::Double;
    score
        .engraving
        .tbox_texts
        .push(TboxText::new(RichText::new("Frame"), 0));
    let anchor =
        |measure, track| SpannerAnchor::new(Fraction::new(measure, 1), Track::from_raw(track));
    for kind in [
        SpannerType::Ottava(OttavaType::OctaveUp),
        SpannerType::TextLine,
        SpannerType::Volta,
        SpannerType::Other("Vibrato".to_string()),
    ] {
        score.add_spanner(Spanner::new(kind, anchor(0, 0), anchor(1, 0)));
    }
    // A pedal and a trill line of the sorts that are not drawn.
    let mut pedal = Spanner::new(SpannerType::Pedal, anchor(0, 0), anchor(1, 0));
    pedal.pedal = Some(PedalInfo {
        begin_text: "sost.".into(),
        ..PedalInfo::new()
    });
    score.add_spanner(pedal);
    let mut trill = Spanner::new(SpannerType::Trill, anchor(0, 0), anchor(1, 0));
    trill.notation = Some(SpannerNotation::Trill(Trill::new(
        TrillType::UpperPrallLine,
    )));
    score.add_spanner(trill);
    // No chord in voice 2 to anchor this slur.
    score.add_spanner(Spanner::new(SpannerType::Slur, anchor(0, 1), anchor(1, 1)));
    assert_eq!(
        items(&score, &EngraveOptions::default()),
        [
            "accidental",
            "accidental-bracket",
            "accidental-parentheses",
            "annotation",
            "barline-start",
            "clef",
            "fermata",
            "figured-bass",
            "ghost-note",
            "grace-slash",
            "note-head",
            "pedal",
            "slur",
            "spanner",
            "tbox-text",
            "text-line",
            "time-sig",
            "tremolo-bar",
            "trill",
            "volta",
        ]
    );
}

#[test]
fn only_a_glissando_across_staves_is_listed() {
    let anchor = |tick, track| SpannerAnchor::new(Fraction::new(tick, 4), Track::from_raw(track));
    let listed = |end_track| {
        let mut score = score(|_, _| {}, Vec::new());
        score.add_spanner(Spanner::new(
            SpannerType::Glissando,
            anchor(0, 0),
            anchor(1, end_track),
        ));
        items(&score, &EngraveOptions::default())
    };
    assert!(listed(0).is_empty());
    // Track 4 is the first voice of the second staff.
    assert_eq!(listed(4), ["glissando"]);
}

#[test]
fn only_the_hairpins_not_drawn_are_listed() {
    let anchor = |tick| SpannerAnchor::new(Fraction::new(tick, 4), Track::from_raw(0));
    let spanner = |hairpin: Hairpin| {
        let mut spanner = Spanner::new(
            SpannerType::Hairpin(HairpinType::Crescendo),
            anchor(0),
            anchor(1),
        );
        spanner.hairpin = Some(hairpin);
        spanner
    };
    let listed = |hairpin| {
        let mut score = score(|_, _| {}, Vec::new());
        score.add_spanner(spanner(hairpin));
        items(&score, &EngraveOptions::default())
    };
    assert!(listed(Hairpin::new()).is_empty());
    let mut line = Hairpin::new();
    line.line = true;
    assert!(listed(line.clone()).is_empty());
    line.begin_text = "<sym>dynamicForte</sym>".into();
    assert_eq!(listed(line), ["hairpin"]);
    let mut text = Hairpin::new();
    text.begin_text = "cresc.".into();
    assert!(listed(text.clone()).is_empty());
    text.begin_text = "<font size=\"20\"/>x".into();
    assert_eq!(listed(text), ["hairpin"]);
}

#[test]
fn a_tremolo_across_staves_is_not_drawn() {
    // Only two chords on their own staff take strokes.
    let score = score(
        |chord, _| {
            chord.tremolo = Some(Tremolo {
                kind: TremoloKind::Start,
                count: 2,
            });
            chord.tremolo_two_chord = true;
            chord.staff_move = 1;
        },
        Vec::new(),
    );
    assert!(items(&score, &EngraveOptions::default()).contains(&String::from("tremolo")));
}
