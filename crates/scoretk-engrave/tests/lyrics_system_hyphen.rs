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
// this program. If not, see <https://www.gnu.org/licenses/gpl-3.0.html>.

//! A word split across a system break gets a hyphen on both sides:
//! after the last syllable of the system and before the first syllable of
//! the next system (`lyricsline.cpp` / `lyricslayout.cpp`: a `LyricsLine`
//! that crosses a system produces a segment to the system end and a segment
//! from the system start).

use scoretk_core::model::{
    Chord, ChordRest, Clef, ClefType, Duration, Fraction, Lyrics, LyricsSyllabic, Measure, Note,
    Part, Segment, SegmentItem, SegmentType, Staff, Track,
};
use scoretk_engrave::{Engraver, Geometry, ItemKind, PageSpec};

fn build_score(syllables: &[(&str, LyricsSyllabic, bool)]) -> scoretk_core::model::Score {
    // Each entry is (text, syllabic, line_break_after).
    let mut score = scoretk_core::model::Score::new();
    let part = score.add_part(Part::new("V", "V."));
    score.add_staff_with(part, Staff::new(part));
    for (m, (text, syl, brk)) in syllables.iter().enumerate() {
        let mut measure = Measure::new(m, Fraction::new(m as i64, 1), Fraction::new(1, 1));
        if m == 0 {
            let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
            clef.set_element(
                Track::from_raw(0),
                SegmentItem::Clef(Clef::new(ClefType::G)),
            );
            measure.add_segment(clef);
        }
        let note = score.add_note(Note::new(67, 14));
        let mut chord = Chord::default();
        chord.notes.push(note);
        let mut cr = ChordRest::chord(Duration::whole());
        cr.kind = scoretk_core::model::ChordRestKind::Chord(chord);
        cr.lyrics.push(Lyrics::new(0, *syl, *text));
        let mut seg = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
        seg.set_element(Track::from_raw(0), SegmentItem::ChordRest(cr));
        measure.add_segment(seg);
        measure.line_break = *brk;
        score.add_measure(measure);
    }
    score
}

type LRect = (i32, i32, i32); // (left, right, mid_y)

fn lyric_texts_and_dashes(page: &scoretk_engrave::DisplayList) -> (Vec<LRect>, Vec<LRect>) {
    let mut texts: Vec<LRect> = Vec::new();
    let mut seen: Vec<(String, usize)> = Vec::new();
    let mut dashes: Vec<LRect> = Vec::new();
    for item in &page.items {
        if item.kind != ItemKind::Lyrics {
            continue;
        }
        let Some((l, t, r, b)) = item.bbox(page) else {
            continue;
        };
        let my = (t + b) / 2;
        match item.geometry {
            Geometry::Text { .. } => {
                let id = item.source.xml_id(&page.sources).unwrap_or_default();
                if let Some((_, idx)) = seen.iter().find(|(k, _)| *k == id) {
                    let e = &mut texts[*idx];
                    e.0 = e.0.min(l);
                    e.1 = e.1.max(r);
                } else {
                    seen.push((id, texts.len()));
                    texts.push((l, r, my));
                }
            }
            Geometry::Rect { .. } => dashes.push((l, r, my)),
            _ => {}
        }
    }
    texts.sort_by_key(|t| t.2);
    (texts, dashes)
}

#[test]
fn hyphen_is_drawn_at_both_sides_of_a_system_break() {
    // "ve-" on system 1, "ni" on system 2 (Begin -> End).
    let score = build_score(&[
        ("ve", LyricsSyllabic::Begin, true),
        ("ni", LyricsSyllabic::End, false),
    ]);
    let spec = PageSpec::for_screen_with_score_at(800, 600, &score, 1.0, 1.0);
    let engraver = Engraver::new(&score, spec).expect("engraving");
    let page = engraver.page(0);
    let (texts, dashes) = lyric_texts_and_dashes(&page);
    assert_eq!(texts.len(), 2, "two syllables");
    let (ve_l, ve_r, ve_y) = texts[0];
    let (ni_l, _ni_r, ni_y) = texts[1];
    assert!(ni_y > ve_y + 10, "different systems");
    let sys1: Vec<_> = dashes
        .iter()
        .copied()
        .filter(|d| (d.2 - ve_y).abs() < 200)
        .collect();
    let sys2: Vec<_> = dashes
        .iter()
        .copied()
        .filter(|d| (d.2 - ni_y).abs() < 200)
        .collect();
    assert!(sys1.iter().any(|d| d.0 >= ve_r - 50 && d.1 > ve_r + 20),
        "expected a hyphen after 've' at end of system (ve=[{ve_l},{ve_r}] y={ve_y}), sys1 dashes={sys1:?}");
    assert!(sys2.iter().any(|d| d.1 <= ni_l + 50 && d.0 < ni_l - 20),
        "expected a hyphen before 'ni' at start of system (ni=[{ni_l},_] y={ni_y}), sys2 dashes={sys2:?}");
}

#[test]
fn middle_syllable_after_system_break_gets_leading_and_trailing_hyphens() {
    // "ve-" on system 1, "-ni-" and "te" on system 2 (Begin -> Middle -> End).
    let score = build_score(&[
        ("ve", LyricsSyllabic::Begin, true),
        ("ni", LyricsSyllabic::Middle, false),
        ("te", LyricsSyllabic::End, false),
    ]);
    let spec = PageSpec::for_screen_with_score_at(1200, 600, &score, 1.0, 1.0);
    let engraver = Engraver::new(&score, spec).expect("engraving");
    let page = engraver.page(0);
    let (texts, dashes) = lyric_texts_and_dashes(&page);
    assert_eq!(texts.len(), 3, "three syllables");
    let (ve_l, ve_r, ve_y) = texts[0];
    let (_, _, sys2_y) = texts[1];
    assert!(sys2_y > ve_y + 100, "sys2 below sys1");
    let sys1: Vec<_> = dashes
        .iter()
        .copied()
        .filter(|d| (d.2 - ve_y).abs() < 300)
        .collect();
    let sys2: Vec<_> = dashes
        .iter()
        .copied()
        .filter(|d| (d.2 - sys2_y).abs() < 300)
        .collect();
    let mut sys2texts: Vec<_> = texts
        .iter()
        .copied()
        .filter(|t| (t.2 - sys2_y).abs() < 300)
        .collect();
    sys2texts.sort_by_key(|t| t.0);
    assert_eq!(
        sys2texts.len(),
        2,
        "two syllables on system 2: {sys2texts:?}"
    );
    let (a_l, a_r, _) = sys2texts[0];
    let (b_l, _, _) = sys2texts[1];
    assert!(
        sys1.iter().any(|d| d.0 >= ve_r - 80 && d.1 > ve_r + 20),
        "hyphen after 've' at end of system 1: ve=[{ve_l},{ve_r}] sys1={sys1:?}"
    );
    assert!(
        sys2.iter().any(|d| d.1 <= a_l + 80 && d.0 < a_l - 20),
        "leading hyphen before first syllable of system 2: a=[{a_l},{a_r}] sys2={sys2:?}"
    );
    assert!(
        sys2.iter()
            .any(|d| d.0 >= a_r - 80 && d.1 > a_r + 10 && d.0 < b_l),
        "hyphen between syllables on system 2: a_r={a_r} b_l={b_l} sys2={sys2:?}"
    );
}

#[test]
fn lone_end_syllable_draws_no_orphan_dashes() {
    // The oboe part of "Douce nuit" carries a lone "." End syllable at
    // m. 68, with no preceding syllable of that verse on the staff: no
    // LyricsLine exists to continue, so MuseScore draws neither dashes
    // before it nor after it (`lyricslayout.cpp:283-285`).
    let score = build_score(&[("ni", LyricsSyllabic::End, false)]);
    let spec = PageSpec::for_screen_with_score_at(800, 600, &score, 1.0, 1.0);
    let page = Engraver::new(&score, spec).expect("engraving").page(0);
    let (texts, dashes) = lyric_texts_and_dashes(&page);
    assert_eq!(texts.len(), 1, "one syllable");
    assert!(
        dashes.is_empty(),
        "a lone End syllable has no LyricsLine: {dashes:?}"
    );
}

#[test]
fn end_syllable_after_closed_word_draws_no_leading_dash() {
    // A Single syllable closes its word; the End syllable of the next system
    // is not a continuation of an open LyricsLine.
    let score = build_score(&[
        ("sol", LyricsSyllabic::Single, true),
        ("ni", LyricsSyllabic::End, false),
    ]);
    let spec = PageSpec::for_screen_with_score_at(800, 600, &score, 1.0, 1.0);
    let page = Engraver::new(&score, spec).expect("engraving").page(0);
    let (texts, dashes) = lyric_texts_and_dashes(&page);
    assert_eq!(texts.len(), 2, "two syllables");
    let (_, _, ni_y) = texts[1];
    let sys2: Vec<_> = dashes
        .iter()
        .copied()
        .filter(|d| (d.2 - ni_y).abs() < 200)
        .collect();
    assert!(
        sys2.is_empty(),
        "no line was open after the Single syllable: sys2={sys2:?}"
    );
}

#[test]
fn end_or_single_without_next_never_draws_dash_to_system_end() {
    // "ve-" on system 1, "ni" (End, no next) on system 2: leading dash only,
    // no trailing dash to the system right edge.
    let score = build_score(&[
        ("ve", LyricsSyllabic::Begin, true),
        ("ni", LyricsSyllabic::End, false),
    ]);
    let spec = PageSpec::for_screen_with_score_at(800, 600, &score, 1.0, 1.0);
    let engraver = Engraver::new(&score, spec).expect("engraving");
    let page = engraver.page(0);
    let (texts, dashes) = lyric_texts_and_dashes(&page);
    let (_ni_l, ni_r, ni_y) = texts[1];
    let sys2: Vec<_> = dashes
        .iter()
        .copied()
        .filter(|d| (d.2 - ni_y).abs() < 200)
        .collect();
    assert!(
        !sys2.iter().any(|d| d.0 >= ni_r - 20),
        "an End syllable with no following syllable must not draw a trailing dash to system end: ni_r={ni_r} sys2={sys2:?}"
    );

    // A Single syllable alone on system 2: no dashes at all on that system.
    let score2 = build_score(&[
        ("sol", LyricsSyllabic::Single, true),
        ("la", LyricsSyllabic::Single, false),
    ]);
    let spec2 = PageSpec::for_screen_with_score_at(800, 600, &score2, 1.0, 1.0);
    let page2 = Engraver::new(&score2, spec2).expect("engraving").page(0);
    let (texts2, dashes2) = lyric_texts_and_dashes(&page2);
    let (_, _, la_y) = texts2[1];
    let sys2b: Vec<_> = dashes2
        .iter()
        .copied()
        .filter(|d| (d.2 - la_y).abs() < 200)
        .collect();
    assert!(
        sys2b.is_empty(),
        "a Single syllable has no hyphen before or after it: sys2={sys2b:?}"
    );
}
