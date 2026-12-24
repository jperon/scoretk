// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/tlayout.cpp` of MuseScore Studio
// 4.7.4 (tag v4.7.4), Copyright (C) MuseScore Limited and others, modified
// (rewritten in Rust) in 2026.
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

//! Ottava lines: one test per rule. Expected values come from the 4.7.4
//! sources (`styledef.cpp`, `tlayout.cpp`, `tdraw.cpp`, `ottava.cpp`,
//! `autoplace.cpp`), as each test says.

use scoretk_core::model::{
    Accidental, AccidentalType, Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration,
    Fraction, HookType, Measure, Note, OttavaType, Part, PedalInfo, Score, Segment, SegmentItem,
    SegmentType, Spanner, SpannerAnchor, SpannerNotation, SpannerType, Staff, Track, Trill,
    TrillType,
};
use scoretk_engrave::{DisplayItem, DisplayList, Engraver, Geometry, ItemKind, PageSpec};
use scoretk_smufl::{glyph, units_to_fixed};

const SP: i32 = 1024;
/// `ottavaLineWidth` 0.11 sp.
const WIDTH: i32 = SP * 11 / 100;
/// Height of the `ottava` symbol of Leland (1.596 sp).
const SYMBOL: i32 = 1596 * SP / 1000;
/// Half the width of a staff line (`staffLineWidth` 0.11 sp).
const STAFF_INK: i32 = SP * 11 / 200;
/// `ottavaMinDistance` 0.7 sp.
const DISTANCE: i32 = SP * 7 / 10;
/// The axis of an 8va on a free staff: at -2 sp the symbol would come closer
/// than 0.7 sp to the top line, so it is pushed to -2.3 sp (-2.31 sp in the
/// 4.7.4 SVG of `signe-octaves`).
const ABOVE: i32 = -STAFF_INK - DISTANCE - SYMBOL + WIDTH / 2;
/// A3 (stems up, under the staff) and A5 (stems down, over it).
const LOW: (u8, i8) = (57, 17);
const HIGH: (u8, i8) = (81, 17);

/// `measures` 4/4 measures of four quarters of one pitch.
fn score(measures: i64, (pitch, tpc): (u8, i8)) -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Piano", "Pno."));
    score.add_staff_with(part, Staff::new(part));
    let track = Track::from_raw(0);
    for index in 0..measures {
        let start = Fraction::new(index * 4, 4);
        let mut measure = Measure::new(index as usize, start, Fraction::new(4, 4));
        if index == 0 {
            let mut clef = Segment::new(SegmentType::HeaderClef, start, 1);
            clef.set_element(track, SegmentItem::Clef(Clef::new(ClefType::G)));
            measure.add_segment(clef);
        }
        for beat in 0..4 {
            let note = score.add_note(Note::new(pitch, tpc));
            let mut chord = Chord::default();
            chord.notes.push(note);
            let mut chord_rest = ChordRest::chord(Duration::quarter());
            chord_rest.kind = ChordRestKind::Chord(chord);
            let mut segment = Segment::new(
                SegmentType::ChordRest,
                Fraction::new(index * 4 + beat, 4),
                1,
            );
            segment.set_element(track, SegmentItem::ChordRest(chord_rest));
            measure.add_segment(segment);
        }
        score.add_measure(measure);
    }
    score
}

/// Adds an ottava from quarter `from` to quarter `to`.
fn ottava(score: &mut Score, kind: OttavaType, from: i64, to: i64) -> &mut Spanner {
    let track = Track::from_raw(0);
    let spanner = Spanner::new(
        SpannerType::Ottava(kind),
        SpannerAnchor::new(Fraction::new(from, 4), track),
        SpannerAnchor::new(Fraction::new(to, 4), track),
    );
    let id = score.add_spanner(spanner);
    score.spanner_mut(id)
}

fn engrave(score: &Score) -> DisplayList {
    Engraver::new(score, PageSpec::from_score(score))
        .expect("engrave")
        .page(0)
}

fn staff_top(list: &DisplayList) -> i32 {
    list.items
        .iter()
        .filter(|item| item.kind == ItemKind::StaffLine)
        .find_map(|item| match item.geometry {
            Geometry::Rect { y, h, .. } => Some(y + h / 2),
            _ => None,
        })
        .expect("staff lines")
}

fn of_kind(list: &DisplayList) -> impl Iterator<Item = &DisplayItem> {
    list.items.iter().filter(|item| {
        matches!(
            item.kind,
            ItemKind::Ottava | ItemKind::Pedal | ItemKind::Trill
        )
    })
}

/// Dashes as `(x1, x2, centre y from the top line)`.
fn dashes(list: &DisplayList) -> Vec<(i32, i32, i32)> {
    let top = staff_top(list);
    of_kind(list)
        .filter_map(|item| match item.geometry {
            Geometry::Beam {
                x1, y1, x2, width, ..
            } => Some((x1, x2, y1 + width / 2 - top)),
            _ => None,
        })
        .collect()
}

/// Hooks as `(centre x, top, bottom)`, y from the top line.
fn hooks(list: &DisplayList) -> Vec<(i32, i32, i32)> {
    let top = staff_top(list);
    of_kind(list)
        .filter_map(|item| match item.geometry {
            Geometry::Rect { x, y, w, h } => Some((x + w / 2, y - top, y + h - top)),
            _ => None,
        })
        .collect()
}

/// The symbols as `(name, x0, y0, x1, y1)`, y from the top line.
fn symbols(list: &DisplayList) -> Vec<(&'static str, i32, i32, i32, i32)> {
    let top = staff_top(list);
    of_kind(list)
        .filter_map(|item| {
            let name = list.glyph_name(item)?;
            let (x0, y0, x1, y1) = item.bbox(list)?;
            Some((name, x0, y0 - top, x1, y1 - top))
        })
        .collect()
}

/// Boxes of the noteheads, in order.
fn heads(list: &DisplayList) -> Vec<(i32, i32, i32, i32)> {
    list.items
        .iter()
        .filter(|item| item.kind == ItemKind::Notehead)
        .filter_map(|item| item.bbox(list))
        .collect()
}

#[track_caller]
fn near(a: i32, b: i32) {
    assert!((a - b).abs() <= 4, "{a} != {b}");
}

/// `autoplaceSpannerSegment`, `ottavaHookAbove` 1 sp, `ottavaTextAlignAbove` TOP
/// (`styledef.cpp:671-688`), `gapBetweenTextAndLine` 0.5 sp, and
/// `Ottava::linePos`: the end is one spatium after the last chord, less half
/// the line width.
#[test]
fn an_8va_goes_above_with_its_hook_down() {
    let mut score = score(1, LOW);
    ottava(&mut score, OttavaType::OctaveUp, 0, 4);
    let page = engrave(&score);
    let heads = heads(&page);
    let symbols = symbols(&page);
    let (name, x0, y0, x1, _) = symbols[0];
    assert_eq!(name, "ottava");
    near(x0, heads[0].0);
    near(y0, ABOVE - WIDTH / 2);
    let dashes = dashes(&page);
    near(dashes[0].0, x1 + SP / 2);
    assert!(dashes.iter().all(|d| d.2 == dashes[0].2), "{dashes:?}");
    near(dashes[0].2, ABOVE);
    let (x, top, bottom) = hooks(&page)[0];
    near(x, heads[3].2 + SP - WIDTH / 2);
    near(top, ABOVE - WIDTH / 2);
    near(bottom, ABOVE + SP);
    near(dashes.last().unwrap().1, x + WIDTH / 2);
}

/// `ottavaTextAlignBelow` BASELINE, the hook going up; the symbol clears the
/// bottom line by 0.7 sp.
#[test]
fn an_8vb_goes_below_with_its_hook_up() {
    let mut score = score(1, HIGH);
    ottava(&mut score, OttavaType::OctaveDown, 0, 4);
    let page = engrave(&score);
    let (name, .., y1) = symbols(&page)[0];
    assert_eq!(name, "ottava");
    // The glyph has no descender: its box stands on the baseline.
    let axis = 4 * SP + STAFF_INK + DISTANCE + SYMBOL - WIDTH / 2;
    near(y1, axis + WIDTH / 2);
    near(dashes(&page)[0].2, axis);
    let (_, top, bottom) = hooks(&page)[0];
    near(top, axis - SP);
    near(bottom, axis + WIDTH / 2);
}

/// `ottavaNumbersOnly`: 15ma and 15mb draw `quindicesima`.
#[test]
fn a_fifteenth_draws_its_number() {
    let mut score = score(1, LOW);
    ottava(&mut score, OttavaType::FifteenthUp, 0, 4);
    assert_eq!(symbols(&engrave(&score))[0].0, "quindicesima");
}

/// `Ottava::linePos`: the line does not overlap the following segment.
#[test]
fn an_ottava_stops_at_the_following_note() {
    let mut score = score(1, LOW);
    ottava(&mut score, OttavaType::OctaveUp, 0, 2);
    let page = engrave(&score);
    let heads = heads(&page);
    near(
        hooks(&page)[0].0,
        (heads[1].2 + SP).min(heads[2].0) - WIDTH / 2,
    );
}

/// `distributedDashPattern` (`tdraw.cpp`): dashes of six line widths, a dash
/// at each end.
#[test]
fn the_line_is_dashed() {
    let mut score = score(1, LOW);
    ottava(&mut score, OttavaType::OctaveUp, 0, 4);
    let dashes = dashes(&engrave(&score));
    assert!(dashes.len() > 3, "{dashes:?}");
    for dash in &dashes[..dashes.len() - 1] {
        near(dash.1 - dash.0, 6 * WIDTH);
    }
    let gap = dashes[1].0 - dashes[0].1;
    assert!((gap - 6 * WIDTH).abs() < 2 * WIDTH, "{gap}");
}

/// `layoutSystemSLine` and `layoutTextLineBaseSegment`: each system repeats
/// the symbol, only the last one has the hook.
#[test]
fn a_broken_ottava_repeats_its_symbol() {
    let mut score = score(2, LOW);
    score.measures[0].line_break = true;
    ottava(&mut score, OttavaType::OctaveUp, 0, 8);
    let page = engrave(&score);
    let symbols = symbols(&page);
    assert_eq!(symbols.len(), 2, "{symbols:?}");
    assert_eq!(symbols[1].0, "ottava");
    assert_eq!(hooks(&page).len(), 1);
    // The second system resumes at or before its first note.
    assert!(symbols[1].1 <= heads(&page)[4].0);
}

/// `autoplaceSpannerSegment`: the box of the segment clears the skyline by
/// `ottavaMinDistance` (0.7 sp).
#[test]
fn a_high_note_pushes_the_ottava_up() {
    let mut score = score(1, HIGH);
    ottava(&mut score, OttavaType::OctaveUp, 0, 4);
    let page = engrave(&score);
    let top = staff_top(&page);
    let highest = page
        .items
        .iter()
        .filter(|item| matches!(item.kind, ItemKind::Notehead | ItemKind::Stem))
        .filter_map(|item| item.bbox(&page))
        .map(|b| b.1 - top)
        .min()
        .unwrap();
    // The symbol reaches lowest.
    near(symbols(&page)[0].4, highest - DISTANCE);
}

/// `Staff::staffMag`: every length follows the staff's spatium.
#[test]
fn a_small_staff_scales_the_ottava() {
    let mut score = score(1, LOW);
    score.staves[0].small = true;
    ottava(&mut score, OttavaType::OctaveUp, 0, 4);
    let page = engrave(&score);
    let scaled = |v: i32| v * 716 / 1024;
    near(dashes(&page)[0].2, scaled(ABOVE));
    let (_, top, bottom) = hooks(&page)[0];
    near(bottom - top, scaled(SP + WIDTH / 2));
}

#[test]
fn an_invisible_ottava_is_not_drawn() {
    let plain = score(1, LOW);
    let mut hidden = plain.clone();
    ottava(&mut hidden, OttavaType::OctaveUp, 0, 4).visible = false;
    assert_eq!(engrave(&hidden).items, engrave(&plain).items);
}

const PED: &str = "<sym>keyboardPedalPed</sym>";
const UP: &str = "<sym>keyboardPedalUp</sym>";
/// `pedalPosBelow` 2.5 sp from the bottom line.
const BELOW: i32 = 13 * SP / 2;
const HOOK: i32 = SP * 12 / 10;

/// Adds a pedal from quarter `from` to quarter `to`.
fn pedal(score: &mut Score, info: PedalInfo, from: i64, to: i64) {
    let track = Track::from_raw(0);
    let mut spanner = Spanner::new(
        SpannerType::Pedal,
        SpannerAnchor::new(Fraction::new(from, 4), track),
        SpannerAnchor::new(Fraction::new(to, 4), track),
    );
    spanner.pedal = Some(info);
    score.add_spanner(spanner);
}

fn signs() -> PedalInfo {
    PedalInfo {
        line_visible: false,
        begin_text: PED.into(),
        end_text: UP.into(),
        ..PedalInfo::new()
    }
}

fn bracket(hook: HookType) -> PedalInfo {
    PedalInfo {
        begin_hook: hook,
        end_hook: hook,
        ..PedalInfo::new()
    }
}

/// Baseline of the `Ped` sign on a free staff: its top clears the bottom line
/// by `pedalMinDistance` 0.7 sp.
fn sign_axis() -> i32 {
    let top = units_to_fixed(glyph("keyboardPedalPed").unwrap().bbox[3]);
    4 * SP + STAFF_INK + DISTANCE + top
}

/// Left edge of the final bar line, the x of its segment.
fn bar_line(list: &DisplayList) -> i32 {
    list.items
        .iter()
        .filter(|item| item.kind == ItemKind::BarLine)
        .filter_map(|item| item.bbox(list))
        .map(|b| b.0)
        .min()
        .unwrap()
}

/// Ends of the slanted strokes as `(x1, x2)`.
fn slants(list: &DisplayList) -> Vec<(i32, i32)> {
    of_kind(list)
        .filter_map(|item| match item.geometry {
            Geometry::Beam { x1, y1, x2, y2, .. } if y1 != y2 => Some((x1, x2)),
            _ => None,
        })
        .collect()
}

/// `Pedal::linePos`: the sign starts 0.5 sp before the note, the end text
/// ends 0.75 sp before the bar line; `lineVisible` false draws no stroke.
#[test]
fn a_pedal_draws_its_sign_and_star() {
    let mut score = score(1, HIGH);
    pedal(&mut score, signs(), 0, 4);
    let page = engrave(&score);
    let symbols = symbols(&page);
    assert_eq!(symbols[0].0, "keyboardPedalPed");
    assert_eq!(symbols[1].0, "keyboardPedalUp");
    near(symbols[0].1, heads(&page)[0].0 - SP / 2);
    near(symbols[1].3, bar_line(&page) - 3 * SP / 4);
    let bottom = units_to_fixed(glyph("keyboardPedalPed").unwrap().bbox[1]);
    near(symbols[0].4, sign_axis() - bottom);
    assert!(dashes(&page).is_empty() && hooks(&page).is_empty());
}

/// `pedalHookHeight` 1.2 sp up to the staff, solid line at `pedalPosBelow`,
/// from the note plus half the line width.
#[test]
fn a_pedal_line_has_its_hooks() {
    let mut score = score(1, HIGH);
    pedal(&mut score, bracket(HookType::Hook90), 0, 4);
    let page = engrave(&score);
    let hooks = hooks(&page);
    assert_eq!(hooks.len(), 2);
    near(hooks[0].0, heads(&page)[0].0 + WIDTH / 2);
    near(hooks[1].0, bar_line(&page) - 3 * SP / 4);
    near(hooks[0].1, BELOW - HOOK);
    near(hooks[0].2, BELOW + WIDTH / 2);
    let line = dashes(&page);
    assert_eq!(line.len(), 1);
    near(line[0].2, BELOW);
    near(line[0].0, hooks[0].0 - WIDTH / 2);
    near(line[0].1, hooks[1].0 + WIDTH / 2);
}

/// `Pedal::linePos` with a following pedal: 45 degree hooks meet at the
/// middle of the note, else the first line stops 1.25 sp before it.
#[test]
fn a_pedal_chains_with_the_next_one() {
    let mut slanted = score(1, HIGH);
    // `from_mcsx(2)`, `HOOK_45` in the file.
    pedal(&mut slanted, bracket(HookType::Hook90T), 0, 2);
    pedal(&mut slanted, bracket(HookType::Hook90T), 2, 4);
    let page = engrave(&slanted);
    let slants = slants(&page);
    assert_eq!(slants.len(), 4, "{slants:?}");
    let head = heads(&page)[2];
    near(slants[1].1, (head.0 + head.2) / 2);
    near(slants[2].1, slants[1].1);

    let mut straight = score(1, HIGH);
    pedal(&mut straight, bracket(HookType::Hook90), 0, 2);
    pedal(&mut straight, bracket(HookType::Hook90), 2, 4);
    let page = engrave(&straight);
    near(hooks(&page)[1].0, heads(&page)[2].0 - 5 * SP / 4);
}

/// `pedalContinueText`: the following system repeats "(Ped)".
#[test]
fn a_broken_pedal_repeats_its_sign_in_parentheses() {
    let mut score = score(2, HIGH);
    score.measures[0].line_break = true;
    pedal(&mut score, signs(), 0, 8);
    let names: Vec<_> = symbols(&engrave(&score)).iter().map(|s| s.0).collect();
    assert_eq!(
        names,
        [
            "keyboardPedalPed",
            "keyboardPedalParensLeft",
            "keyboardPedalPed",
            "keyboardPedalParensRight",
            "keyboardPedalUp",
        ]
    );
}

/// `SystemLayout::processLines` with `align`: all take the lowest place.
#[test]
fn the_pedals_of_a_system_are_aligned() {
    let mut score = score(1, HIGH);
    pedal(&mut score, signs(), 0, 2);
    pedal(&mut score, bracket(HookType::Hook90), 2, 4);
    near(dashes(&engrave(&score))[0].2, sign_axis());
}

#[test]
fn an_invisible_pedal_is_not_drawn() {
    let plain = score(1, HIGH);
    let mut hidden = plain.clone();
    pedal(&mut hidden, signs(), 0, 4);
    hidden.spanners[0].visible = false;
    assert_eq!(engrave(&hidden).items, engrave(&plain).items);
}

/// Adds a trill line from quarter `from` to quarter `to`.
fn trill(score: &mut Score, trill: Trill, from: i64, to: i64, voice: u32) -> &mut Spanner {
    let track = Track::from_raw(voice);
    let mut spanner = Spanner::new(
        SpannerType::Trill,
        SpannerAnchor::new(Fraction::new(from, 4), track),
        SpannerAnchor::new(Fraction::new(to, 4), track),
    );
    spanner.notation = Some(SpannerNotation::Trill(trill));
    let id = score.add_spanner(spanner);
    score.spanner_mut(id)
}

fn plain_trill() -> Trill {
    Trill::new(TrillType::TrillLine)
}

fn top_of(name: &str) -> i32 {
    units_to_fixed(glyph(name).unwrap().bbox[3])
}

/// `Trill::linePos`, `TrillSegment::symbolLine` and `trillMinDistance` 0.5 sp:
/// the sign at the note, wiggles up to one spatium before the bar line.
#[test]
fn a_trill_line_runs_above_the_staff() {
    let mut score = score(1, LOW);
    trill(&mut score, plain_trill(), 0, 4, 0);
    let page = engrave(&score);
    let symbols = symbols(&page);
    assert_eq!(symbols[0].0, "ornamentTrill");
    assert!(symbols[1..].iter().all(|s| s.0 == "wiggleTrill"));
    let sign = glyph("ornamentTrill").unwrap();
    let x = heads(&page)[0].0;
    near(symbols[0].1, x + units_to_fixed(sign.bbox[0]));
    let wiggle = units_to_fixed(glyph("wiggleTrill").unwrap().advance);
    let length = bar_line(&page) - SP - x - units_to_fixed(sign.advance);
    assert_eq!(symbols.len() as i32 - 1, (length + wiggle / 2) / wiggle);
    // The foot of the sign, its baseline, clears the top line.
    near(symbols[0].4, -STAFF_INK - SP / 2);
}

#[test]
fn a_high_note_pushes_the_trill_up() {
    let mut score = score(1, HIGH);
    trill(&mut score, plain_trill(), 0, 4, 0);
    let page = engrave(&score);
    let highest = heads(&page)[0].1 - staff_top(&page);
    near(symbols(&page)[0].4, highest - SP / 2);
}

/// `layoutTrillSegment`: an odd voice puts the trill at `trillPosBelow`.
#[test]
fn the_trill_of_the_second_voice_goes_below() {
    let mut score = score(1, HIGH);
    trill(&mut score, plain_trill(), 0, 4, 1);
    near(
        symbols(&engrave(&score))[0].4,
        4 * SP + STAFF_INK + SP / 2 + top_of("ornamentTrill"),
    );
}

/// `layoutTrillSegment`: the accidental at 0.6, centred 0.35 sp above the sign.
#[test]
fn a_trill_shows_its_accidental() {
    let mut score = score(1, LOW);
    let mut sharp = plain_trill();
    sharp.accidental = Some(Accidental::new(AccidentalType::Sharp));
    trill(&mut score, sharp, 0, 4, 0);
    let page = engrave(&score);
    let symbols = symbols(&page);
    let sign = symbols[0];
    let accidental = *symbols.iter().find(|s| s.0 == "accidentalSharp").unwrap();
    near(accidental.4, sign.2 - SP * 35 / 100);
    // The position ignores the small left overhang of the sign, as the C++.
    let overhang = units_to_fixed(glyph("ornamentTrill").unwrap().bbox[0]);
    near(accidental.1 + accidental.3, sign.1 + sign.3 - 2 * overhang);
    let full = glyph("accidentalSharp").unwrap().bbox;
    near(
        accidental.3 - accidental.1,
        units_to_fixed(full[2] - full[0]) * 6 / 10,
    );
}

/// `layoutTrillSegment`: a following system has wiggles only.
#[test]
fn a_broken_trill_goes_on_without_its_sign() {
    let mut score = score(2, LOW);
    score.measures[0].line_break = true;
    trill(&mut score, plain_trill(), 0, 8, 0);
    let names: Vec<_> = symbols(&engrave(&score)).iter().map(|s| s.0).collect();
    let signs = names.iter().filter(|n| **n == "ornamentTrill").count();
    assert_eq!(signs, 1);
    assert_eq!(names.last(), Some(&"wiggleTrill"));
}

/// `layoutTrillSegment` has no symbol for a pure line.
#[test]
fn invisible_and_pure_trill_lines_draw_nothing() {
    let plain = score(1, LOW);
    let mut hidden = plain.clone();
    trill(&mut hidden, plain_trill(), 0, 4, 0).visible = false;
    assert_eq!(engrave(&hidden).items, engrave(&plain).items);
    let mut pure = plain.clone();
    trill(&mut pure, Trill::new(TrillType::PureLine), 0, 4, 0);
    assert_eq!(engrave(&pure).items, engrave(&plain).items);
}

/// The line passes add nothing to a score without lines.
#[test]
fn a_score_without_lines_draws_none() {
    assert_eq!(of_kind(&engrave(&score(2, LOW))).count(), 0);
}
