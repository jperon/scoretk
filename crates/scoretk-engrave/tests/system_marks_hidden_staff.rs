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
use scoretk_engrave::{EngraveOptions, Engraver, ItemKind, PageSpec};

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

#[test]
fn system_marks_follow_per_system_top_staff_when_empty_staves_hidden() {
    // Staff 0: hidden, owns the marks. Staff 1: visible but empty (no notes)
    // so hide-empty-staves drops it. Staff 2: visible with notes, so it is the
    // system's top visible staff. The system objects must land on staff 2, not
    // on the hidden staff 1. // Port of `System::layoutSystem`: systemFlag
    // objects are placed on the system's top staff.
    let mut score = Score::new();
    let p0 = score.add_part(Part::new("Hidden", "H."));
    let p1 = score.add_part(Part::new("Empty", "E."));
    let p2 = score.add_part(Part::new("Voice", "V."));
    let mut s0 = Staff::new(p0);
    s0.visible = false;
    score.add_staff_with(p0, s0);
    score.add_staff_with(p1, Staff::new(p1));
    score.add_staff_with(p2, Staff::new(p2));

    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(4, 4));
    let t0 = Track::from_raw(0);
    let t1 = Track::from_raw(4);
    let t2 = Track::from_raw(8);
    let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 3);
    for t in [t0, t1, t2] {
        clef.set_element(t, SegmentItem::Clef(Clef::new(ClefType::G)));
    }
    measure.add_segment(clef);
    let mut seg = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 3);
    // Staff 0 carries the marks (hidden source).
    let n0 = score.add_note(Note::new(67, 14));
    let mut c0 = Chord::default();
    c0.notes.push(n0);
    let mut cr0 = ChordRest::chord(Duration::whole());
    cr0.kind = ChordRestKind::Chord(c0);
    seg.set_element(t0, SegmentItem::ChordRest(cr0));
    seg.add_annotation(
        t0,
        Annotation::Tempo(Tempo::new("<sym>metNoteQuarterUp</sym> = 110")),
    );
    seg.add_annotation(t0, Annotation::RehearsalMark(RehearsalMark::new("Intro")));
    // Staff 1 is empty (rest only) -> hidden by empty-staff hiding.
    seg.set_element(
        t1,
        SegmentItem::ChordRest(ChordRest::rest(Duration::whole())),
    );
    // Staff 2 has notes -> visible top of the system.
    let n2 = score.add_note(Note::new(67, 14));
    let mut c2 = Chord::default();
    c2.notes.push(n2);
    let mut cr2 = ChordRest::chord(Duration::whole());
    cr2.kind = ChordRestKind::Chord(c2);
    seg.set_element(t2, SegmentItem::ChordRest(cr2));
    measure.add_segment(seg);
    score.add_measure(measure);

    let options = EngraveOptions {
        hide_empty_staves: true,
        ..Default::default()
    };
    let page = Engraver::new_with_options(&score, PageSpec::from_score(&score), &options)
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
    assert!(
        tempo > 0,
        "tempo must render on the system's top visible staff, got {tempo}"
    );
    assert!(
        mark > 0,
        "rehearsal mark must render on the system's top visible staff, got {mark}"
    );
}

#[test]
fn system_marks_survive_empty_staff_hiding_of_a_globally_visible_staff() {
    // Adeste witness: the marking staff is visible in the model but rests
    // through the system, so hide-empty-staves drops it there. Its tempo and
    // rehearsal mark must still be engraved on the system's top visible
    // staff (`System::layoutSystem`): only a staff actually laid out in the
    // system owns its system objects.
    let mut score = Score::new();
    let top_part = score.add_part(Part::new("Voix", "V."));
    let bottom_part = score.add_part(Part::new("Orgue", "O."));
    score.add_staff_with(top_part, Staff::new(top_part));
    score.add_staff_with(bottom_part, Staff::new(bottom_part));

    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(4, 4));
    let top_track = Track::from_raw(0);
    let bottom_track = Track::from_raw(4);
    let mut clef0 = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 2);
    clef0.set_element(top_track, SegmentItem::Clef(Clef::new(ClefType::G)));
    clef0.set_element(bottom_track, SegmentItem::Clef(Clef::new(ClefType::G)));
    measure.add_segment(clef0);

    let mut seg = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 2);
    // Top staff: rest only, so it is empty and hidden in this system.
    seg.set_element(
        top_track,
        SegmentItem::ChordRest(ChordRest::rest(Duration::whole())),
    );
    seg.add_annotation(
        top_track,
        Annotation::Tempo(Tempo::new("<sym>metNoteQuarterUp</sym> = 110")),
    );
    seg.add_annotation(
        top_track,
        Annotation::RehearsalMark(RehearsalMark::new("Intro")),
    );
    // Bottom staff: notes, so it stays visible and becomes the system top.
    let note = score.add_note(Note::new(67, 14));
    let mut chord = Chord::default();
    chord.notes.push(note);
    let mut cr = ChordRest::chord(Duration::whole());
    cr.kind = ChordRestKind::Chord(chord);
    seg.set_element(bottom_track, SegmentItem::ChordRest(cr));
    measure.add_segment(seg);
    score.add_measure(measure);

    score.engraving.style.hide_empty_staves = true;
    score.engraving.style.dont_hide_staves_in_first_system = false;
    let page = Engraver::from_score(&score).expect("engrave").page(0);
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
    assert!(tempo > 0, "tempo must follow the system's top staff");
    assert!(
        mark > 0,
        "rehearsal mark must follow the system's top staff"
    );
}
