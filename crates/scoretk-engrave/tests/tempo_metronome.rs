// SPDX-License-Identifier: GPL-3.0-only
//! Tempo metronome marks: the SMuFL note glyph (eighth, dotted quarter, …)
//! must be rendered, not dropped. The MuseScore import parses `<sym>` tags
//! into PUA chars (`RichText::from_markup`), which `tempo_parts` must accept.
//! Source: MuseScore 4.7.4 tempo text uses `<sym>metNote*Up</sym>`
//! (`engraving/dom/tempotext.cpp`); SMuFL "Metronome marks" U+ECA0-U+ECBF.

use scoretk_core::model::{
    Annotation, Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Fraction, Measure, Note,
    Part, Score, Segment, SegmentItem, SegmentType, Staff, Tempo, Track,
};
use scoretk_engrave::{Engraver, ItemKind, PageSpec};
use scoretk_smufl::text_symbol_index;

fn engrave_tempo(markup: &str) -> scoretk_engrave::DisplayList {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Piano", "Pno."));
    score.add_staff_with(part, Staff::new(part));
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(4, 4));
    let track = Track::from_raw(0);
    let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
    clef.set_element(track, SegmentItem::Clef(Clef::new(ClefType::G)));
    measure.add_segment(clef);
    let note = score.add_note(Note::new(67, 14));
    let mut chord = Chord::default();
    chord.notes.push(note);
    let mut chord_rest = ChordRest::chord(Duration::whole());
    chord_rest.kind = ChordRestKind::Chord(chord);
    let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
    segment.set_element(track, SegmentItem::ChordRest(chord_rest));
    // Markup goes through RichText parsing (like the MuseScore importer),
    // which turns <sym>metNote8thUp</sym> into the SMuFL PUA char.
    segment.add_annotation(track, Annotation::Tempo(Tempo::new(markup)));
    measure.add_segment(segment);
    score.add_measure(measure);
    Engraver::new(&score, PageSpec::from_score(&score))
        .expect("engrave")
        .page(0)
}

fn tempo_glyphs(page: &scoretk_engrave::DisplayList) -> Vec<u16> {
    page.items
        .iter()
        .filter(|it| it.kind == ItemKind::Tempo)
        .filter_map(|it| match it.geometry {
            scoretk_engrave::Geometry::Glyph { glyph, .. }
            | scoretk_engrave::Geometry::Path { glyph, .. } => Some(glyph),
            _ => None,
        })
        .collect()
}

#[test]
fn tempo_renders_eighth_and_dotted_quarter_metronome_glyphs() {
    // Eighth note (croche) — the reported case.
    let page = engrave_tempo("<sym>metNote8thUp</sym> = 80");
    let eighth = text_symbol_index("metNote8thUp").expect("text glyph in subset");
    assert!(
        tempo_glyphs(&page).contains(&eighth),
        "eighth-note metronome glyph must be drawn for <sym>metNote8thUp</sym>"
    );

    // Dotted quarter (noire pointée) = quarter + metAugmentationDot.
    let page = engrave_tempo("<sym>metNoteQuarterUp</sym><sym>metAugmentationDot</sym> = 80");
    let quarter = text_symbol_index("metNoteQuarterUp").expect("text glyph in subset");
    let dot = text_symbol_index("metAugmentationDot").expect("text glyph in subset");
    let glyphs = tempo_glyphs(&page);
    assert!(
        glyphs.contains(&quarter),
        "quarter glyph missing in dotted quarter tempo: {glyphs:?}"
    );
    assert!(
        glyphs.contains(&dot),
        "augmentation dot missing in dotted quarter tempo: {glyphs:?}"
    );
}
