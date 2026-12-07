// SPDX-License-Identifier: GPL-3.0-only
//
// System objects (tempo, rehearsal mark) carry `systemFlag` in MuseScore
// (`styledef.cpp:1155`, RehearsalMark likewise) and are engraved once above
// the top system staff (`System::layoutSystem`). When the staff that owns the
// annotation is hidden, the mark must still appear on the first visible staff.

use scoretk_core::model::{
    Annotation, Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Fraction, Measure, Note,
    Part, RehearsalMark, Score, Segment, SegmentItem, SegmentType, Staff, Tempo, Track,
};
use scoretk_engrave::{Engraver, ItemKind, PageSpec};

fn score_with_marks(top_staff_hidden: bool) -> Score {
    let mut score = Score::new();
    let top_part = score.add_part(Part::new("Trumpet", "Tpt."));
    let bottom_part = score.add_part(Part::new("Voice", "V."));
    let mut top = Staff::new(top_part);
    top.visible = !top_staff_hidden;
    score.add_staff_with(top_part, top);
    score.add_staff_with(bottom_part, Staff::new(bottom_part));

    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(4, 4));
    let top_track = Track::from_raw(0);
    let bottom_track = Track::from_raw(4); // staff 1, voice 0
    let mut clef0 = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 2);
    clef0.set_element(top_track, SegmentItem::Clef(Clef::new(ClefType::G)));
    clef0.set_element(bottom_track, SegmentItem::Clef(Clef::new(ClefType::G)));
    measure.add_segment(clef0);

    let mut seg = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 2);
    for track in [top_track, bottom_track] {
        let n = score.add_note(Note::new(67, 14));
        let mut chord = Chord::default();
        chord.notes.push(n);
        let mut cr = ChordRest::chord(Duration::whole());
        cr.kind = ChordRestKind::Chord(chord);
        seg.set_element(track, SegmentItem::ChordRest(cr));
    }
    // Marks are on the top staff's track: visible in the normal case, hidden
    // in the bug case (the staff is hidden so its atoms are never laid out).
    seg.add_annotation(
        top_track,
        Annotation::Tempo(Tempo::new("<sym>metNoteQuarterUp</sym> = 110")),
    );
    seg.add_annotation(
        top_track,
        Annotation::RehearsalMark(RehearsalMark::new("Intro")),
    );
    measure.add_segment(seg);
    score.add_measure(measure);
    score
}

fn counts(score: &Score) -> (usize, usize) {
    let page = Engraver::new(score, PageSpec::from_score(score))
        .expect("engrave")
        .page(0);
    let tempo = page
        .items
        .iter()
        .filter(|i| i.kind == ItemKind::Tempo)
        .count();
    let mark = page
        .items
        .iter()
        .filter(|i| i.kind == ItemKind::RehearsalMark)
        .count();
    (tempo, mark)
}

#[test]
fn tempo_and_rehearsal_mark_on_hidden_staff_render_on_top_visible_staff() {
    // Marks live on staff 0's track, but staff 0 is hidden: they must be
    // drawn above staff 1 (the first visible staff), not lost.
    let (tempo, mark) = counts(&score_with_marks(true));
    assert!(
        tempo > 0,
        "tempo on hidden staff must be rendered, got {tempo}"
    );
    assert!(
        mark > 0,
        "rehearsal mark on hidden staff must be rendered, got {mark}"
    );
}

#[test]
fn system_marks_from_hidden_staff_match_normal_top_staff_rendering() {
    // Same marks, but on a visible top staff: the hidden-staff case must
    // produce the same number of rendered items (no loss, no duplication).
    let normal = counts(&score_with_marks(false));
    let hidden = counts(&score_with_marks(true));
    assert_eq!(
        hidden.0, normal.0,
        "tempo count must match normal rendering"
    );
    assert_eq!(
        hidden.1, normal.1,
        "rehearsal mark count must match normal rendering"
    );
}
