// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/tupletlayout.cpp` and
// `src/engraving/dom/tuplet.cpp` of MuseScore Studio 4.7.4 (tag v4.7.4),
// Copyright (C) MuseScore Limited and others, modified (rewritten in Rust)
// in 2026: the `Tuplet`/`Chord`/`Stem` object graph is replaced by the atom
// records of `atoms.rs`, and the bracket is a display-list item instead of a
// `Painter` polyline.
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

//! N-olet number and bracket, placed page-locally from the atoms.
//!
//! // Port of `TupletLayout::layout` (`tupletlayout.cpp:41-92`) and
//! `layoutBracket` (`:270-634`), with `Tuplet::calcHasBracket`
//! (`dom/tuplet.cpp:206-290`) and `TDraw::draw(const Tuplet*)`
//! (`tdraw.cpp:3263-3300`). One group is one n-olet of one staff; its elements
//! are the atoms sharing its id in their tuplet chain.
//!
//! Inner n-olets are laid out before their parent and manual `<p1>`/`<p2>`
//! offsets are applied before `l2l`/`l2r` (`tupletlayout.cpp:94-109`,
//! `:533-534`); automatic placement against the staff horizon
//! (`Autoplace::autoplaceMeasureElement`, `:88-90`, `autoplace.cpp:128-202`)
//! lives in `tuplet_autoplace.rs`.
//!
//! Not ported (no page-local equivalent yet, documented as P4 debt):
//! - a n-olet crossing a system or page break is skipped: the page pass is
//!   system-local (the marks of `TupletAtom::first`/`last` detect it);
//! - `tupletNumberRythmicCenter` and `tupletExtendToEndOfDuration`
//!   (`tupletlayout.cpp:545-547, 561-563, 636-648, 742-792`) are style
//!   options that default to false (`styledef.cpp:744-745`), so the default
//!   branches are the ones ported;
//! - `tupletUseSymbols` (`tupletlayout.cpp:189-197`, default false,
//!   `styledef.cpp:734`) is ignored: the number is plain Edwin text;
//! - cross-staff tuplets: only `isCross` (`tuplet.cpp:228`) is ported; the
//!   `outOfStaff` rules of `tupletlayout.cpp:259-268` are not;
//! - the legacy `tupletBracketHookHeight` of the 3.x styles is not read:
//!   the fixed 4.7.4 default 0.75 sp (`styledef.cpp:735`) is used.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use scoretk_core::model::{BeamMode, Placement, StemDirection, TupletNumberType};
use scoretk_smufl::{glyph, text_advance, text_glyph, units_to_fixed, UPEM};

use crate::atoms::{Atom, AtomKind, TupletAtom};
use crate::display::{DisplayItem, DisplayList, ItemKind};
use crate::layout::{self, notation_symbol_em, PageSpec};
use crate::style::*;

/// One direct element of a n-olet: a chord, a rest or a nested n-olet
/// (`Tuplet::elements()`, `dom/tuplet.h:97,180`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DirectElement {
    Chord(usize),
    Rest(usize),
    Tuplet(usize),
}

/// Places every n-olet of one staff of one system.
///
/// `events` are the staff's events with their absolute x, `stems` the beam
/// plan's final stem directions and lengths, and `staff_y` the top line of the
/// staff. Items are emitted with the same measure context as their first
/// event, before the staff's magnitude is applied by the caller.
#[allow(clippy::too_many_arguments)] // page-local pass: display list, events, stems, staff, spec
pub(crate) fn place_system(
    out: &mut DisplayList,
    events: &[(i32, &Atom)],
    stems: &[Option<(bool, i32)>],
    staff_y: i32,
    lines: u8,
    spec: &PageSpec,
    part: usize,
    mag: i32,
    horizon: &mut crate::skyline::Skyline,
) {
    if events.is_empty() {
        return;
    }
    // `TupletLayout::layout` skips a TAB staff without stems
    // (`tupletlayout.cpp:49-53`); a zero-line carrier has no staff either.
    if lines == 0 {
        return;
    }
    // Beam identity per event: `Chord::beam()` is one object per beam group
    // (`beamlayout.cpp:622-809`). The group index stands for the pointer.
    let mut voices: Vec<u32> = Vec::new();
    for (_, event) in events {
        if !voices.contains(&event.voice) {
            voices.push(event.voice);
        }
    }
    let mut beam_of: Vec<Option<usize>> = alloc::vec![None; events.len()];
    let mut beam_members: Vec<Vec<usize>> = Vec::new();
    for voice in voices {
        for group in layout::beam_groups(events, voice, spec.syllabic_beams) {
            // Grace chords carry no `Beam` of their own: `beamGraceNotes` is
            // a separate pass (`beamlayout.cpp:546-619`), so they never
            // change a main chord's beam identity.
            let group: Vec<usize> = group
                .into_iter()
                .filter(|&event| !events[event].1.grace)
                .collect();
            if group.len() < 2 {
                continue;
            }
            let index = beam_members.len();
            for &event in &group {
                beam_of[event] = Some(index);
            }
            beam_members.push(group);
        }
    }
    // One group per n-olet id, in engraving order.
    let mut groups: Vec<(usize, Vec<usize>)> = Vec::new();
    for (index, (_, event)) in events.iter().enumerate() {
        for tuplet in &event.tuplets {
            match groups.iter_mut().find(|(id, _)| *id == tuplet.id) {
                Some((_, members)) => members.push(index),
                None => groups.push((tuplet.id, alloc::vec![index])),
            }
        }
    }
    // Inner n-olets first (`layoutTupletAndNestedTuplets`,
    // `tupletlayout.cpp:94-109`): the outer bracket then sees them.
    for (id, members) in crate::tuplet_autoplace::order_groups(groups, events) {
        let first = members[0];
        let last = *members.last().unwrap();
        let entry = |index: usize| {
            events[index]
                .1
                .tuplets
                .iter()
                .find(|tuplet| tuplet.id == id)
                .unwrap()
        };
        // A group that does not hold the n-olet's own first and last element
        // continues on another system: the page pass is system-local, so it
        // is not drawn (P4 debt, see the module comment).
        if !entry(first).first || !entry(last).last {
            continue;
        }
        out.set_measure(events[first].1.id.measure as usize, part);
        out.set_note(None);
        layout_tuplet(
            out,
            entry(first),
            &members,
            events,
            stems,
            &beam_of,
            &beam_members,
            staff_y,
            i32::from(lines),
            spec,
            mag,
            horizon,
        );
    }
}

/// // Port of `TupletLayout::computeDirection` (`tupletlayout.cpp:213-242`).
fn compute_direction(
    tuplet: &TupletAtom,
    members: &[usize],
    events: &[(i32, &Atom)],
    stems: &[Option<(bool, i32)>],
) -> bool {
    if let Some(placement) = tuplet.placement {
        return placement == Placement::Above;
    }
    let final_up = |index: usize| -> Option<bool> {
        let chord = events[index].1.chord.as_ref()?;
        Some(
            stems
                .get(index)
                .copied()
                .flatten()
                .map_or(chord.stem_up, |(up, _)| up),
        )
    };
    let mut up = 0i32;
    for &index in members {
        if events[index].1.chord.is_none() {
            continue;
        }
        match events[index].1.stem_dir {
            Some(StemDirection::Up) => up += 1000,
            Some(StemDirection::Down) => up -= 1000,
            _ => {
                if final_up(index) == Some(true) {
                    up += 1;
                } else {
                    up -= 1;
                }
            }
        }
    }
    if up == 0 {
        // A tuplet full of rests defaults up, but the voices of the measure
        // are taken into account (`tupletlayout.cpp:231-241`).
        // `hasVoices(staffIdx)` has no interval (`measure.cpp:264-268`): it is
        // the `MStaff` flag of the whole measure, set when a visible element
        // enters voices 2 to 4 (`segment.cpp:804-824`, `chord.cpp:654-656`)
        // and recomputed by `checkMultiVoices` (`measure.cpp:2347-2354`).
        let voice = events[members[0]].1.voice;
        let measure = events[members[0]].1.measure;
        let has_voices = crate::voices::has_voices(
            events
                .iter()
                .filter(|(_, event)| event.measure == measure)
                .filter_map(|(_, event)| crate::voices::atom_span(event)),
            0,
            i32::MAX,
        );
        up = if has_voices {
            if voice.is_multiple_of(2) {
                1
            } else {
                -1
            }
        } else {
            1
        };
    }
    up > 0
}

/// // Port of `Beam::calcBeamBreaks` (`beam.cpp:226-280`) reduced to what
/// `calcHasBracket` asks: does a beam break fall on this element at `level`?
/// `Groups::baseBeamMode(cr, prevCr)` (`:248-249`) is not modelled: the atom
/// already carries the effective beam mode (an `Auto` source was replaced by
/// the beam-group result in `beam_mode_for`), so the default checks read it
/// directly.
fn calc_beam_breaks(cr: &Atom, prev: Option<&Atom>, level: i32) -> (bool, bool) {
    let mode = cr.beam_mode;
    if matches!(cr.kind, AtomKind::Rest { .. })
        && matches!(mode, BeamMode::Mid | BeamMode::Begin16 | BeamMode::Begin32)
    {
        return match mode {
            BeamMode::Begin16 => (level > 0, false),
            BeamMode::Begin32 => (false, level > 1),
            _ => (false, false),
        };
    }
    let mut broken16 = level >= 1 && mode == BeamMode::Begin16;
    let mut broken32 = level >= 2 && mode == BeamMode::Begin32;
    // Beam-embedded tuplets break as if they were their underlying duration
    // (`beam.cpp:268-279`).
    if level > 0 && !cr.beam_explicit {
        let current = cr.tuplets.first();
        let previous = prev.and_then(|prev| prev.tuplets.first());
        let current_id = current.map(|tuplet| tuplet.id);
        let previous_id = previous.map(|tuplet| tuplet.id);
        if current_id.is_some() && current_id != previous_id {
            let hooks = i32::from(current.unwrap().hooks.max(1));
            if hooks <= level {
                broken16 = level == 1;
                broken32 = level >= 2;
            }
        } else if previous_id.is_some() && previous_id != current_id {
            let hooks = i32::from(previous.unwrap().hooks.max(1));
            if hooks <= level {
                broken16 = level == 1;
                broken32 = level >= 2;
            }
        }
    }
    (broken16, broken32)
}

/// Previous/next event of the same voice, like `Chord::prev()`/`next()`
/// (`dom/chord.cpp:1011-1025`): both walk segments, so grace notes (attached
/// to a chord, not to a segment) are skipped.
fn neighbour(events: &[(i32, &Atom)], index: usize, forward: bool) -> Option<usize> {
    let voice = events[index].1.voice;
    let same = |other: usize| events[other].1.voice == voice && !events[other].1.grace;
    if forward {
        (index + 1..events.len()).find(|&other| same(other))
    } else {
        (0..index).rev().find(|&other| same(other))
    }
}

/// // Port of `Tuplet::calcHasBracket` (`dom/tuplet.cpp:206-290`).
#[allow(clippy::too_many_arguments)] // ported signature: tuplet, elements, beams, stems
fn calc_has_bracket(
    tuplet: &TupletAtom,
    members: &[usize],
    events: &[(i32, &Atom)],
    stems: &[Option<(bool, i32)>],
    beam_of: &[Option<usize>],
    beam_members: &[Vec<usize>],
    is_up: bool,
) -> bool {
    // An explicit `bracketType` wins (`:206-209`).
    if let Some(bracket) = tuplet.bracket {
        return bracket;
    }
    let cr1 = members[0];
    let cr2 = *members.last().unwrap();
    if cr1 == cr2 {
        return false; // degenerate tuplet, `:210-213`
    }
    let chord1 = events[cr1].1.chord.as_ref();
    let chord2 = events[cr2].1.chord.as_ref();
    let (Some(_), Some(_)) = (chord1, chord2) else {
        return true; // an endpoint is a rest, `:214-217`
    };
    let (Some(beam_start), Some(beam_end)) = (beam_of[cr1], beam_of[cr2]) else {
        return true; // `:219-224`
    };
    if beam_start != beam_end {
        return true;
    }
    let members_of_beam = &beam_members[beam_start];
    let tuplet_starts_beam = members_of_beam.first() == Some(&cr1); // `:225-226`
    let tuplet_ends_beam = members_of_beam.last() == Some(&cr2);
    let final_up = |index: usize| -> bool {
        stems
            .get(index)
            .copied()
            .flatten()
            .map(|(up, _)| up)
            .unwrap_or_else(|| {
                events[index]
                    .1
                    .chord
                    .as_ref()
                    .is_some_and(|chord| chord.stem_up)
            })
    };
    let head_side = is_up != (final_up(cr1) || final_up(cr2)); // `:227`
                                                               // `isCross = c1->vStaffIdx() != c2->vStaffIdx()` (`:228`): a moved
                                                               // chord carries the offset of its destination staff.
    let is_cross = events[cr1].1.dy != events[cr2].1.dy;
    if tuplet_starts_beam && tuplet_ends_beam && (!head_side || is_cross) {
        return false; // `:229-231`
    }
    let mut beam_count: i32 = -1;
    for element in direct_elements(members, events, tuplet.id) {
        match element {
            // A nested tuplet or a rest forces the bracket (`:233-238`).
            DirectElement::Tuplet(_) | DirectElement::Rest(_) => return true,
            DirectElement::Chord(index) => {
                if beam_of[index].is_none() {
                    return true;
                }
                let beams = i32::from(events[index].1.beams);
                if beam_count == -1 {
                    beam_count = beams;
                } else if beam_count != beams {
                    return true;
                }
            }
        }
    }
    if beam_count < 1 {
        return true; // `:247-249`
    }
    let prev = neighbour(events, cr1, false);
    let (start16, start32) = prev.map_or((false, false), |prev| {
        calc_beam_breaks(events[cr1].1, Some(events[prev].1), beam_count - 1)
    });
    let mut start_defines = start16 || start32 || tuplet_starts_beam; // `:258-263`
    if let Some(prev) = prev {
        start_defines = start_defines || i32::from(events[prev].1.beams) < beam_count;
    }
    let next = neighbour(events, cr2, true);
    let (end16, end32) = next.map_or((false, false), |next| {
        calc_beam_breaks(events[next].1, Some(events[cr2].1), beam_count - 1)
    });
    let mut end_defines = end16 || end32 || tuplet_ends_beam; // `:271-276`
    if let Some(next) = next {
        end_defines = end_defines || i32::from(events[next].1.beams) < beam_count;
    }
    if start_defines && end_defines && (!head_side || is_cross) {
        return false; // `:277-279`
    }
    true
}

/// Direct elements of a n-olet in engraving order, each once
/// (`Tuplet::m_currentElements`, `dom/tuplet.h:97,180`).
fn direct_elements(members: &[usize], events: &[(i32, &Atom)], id: usize) -> Vec<DirectElement> {
    let mut elements: Vec<DirectElement> = Vec::new();
    for &index in members {
        let chain = &events[index].1.tuplets;
        let Some(position) = chain.iter().position(|tuplet| tuplet.id == id) else {
            continue;
        };
        let element = if position == 0 {
            if events[index].1.chord.is_some() {
                DirectElement::Chord(index)
            } else {
                DirectElement::Rest(index)
            }
        } else {
            DirectElement::Tuplet(chain[position - 1].id)
        };
        if elements.last() != Some(&element) {
            elements.push(element);
        }
    }
    elements
}

/// Staff ink of one chord endpoint: `(left, top, right, bottom)`.
fn chord_ink(
    events: &[(i32, &Atom)],
    index: usize,
    up_note: bool,
    staff_y: i32,
    mag: i32,
) -> (i32, i32, i32, i32) {
    let chord = events[index].1.chord.as_ref().unwrap();
    let note = if up_note {
        chord.notes.iter().min_by_key(|note| note.line)
    } else {
        chord.notes.iter().max_by_key(|note| note.line)
    };
    let Some(note) = note else {
        return (events[index].0, 0, events[index].0, 0);
    };
    let ny = staff_y + events[index].1.dy + note.line * HALF_SP;
    let bbox = glyph(note.head).map_or([0, -250, 500, 250], |glyph| glyph.bbox);
    let events_x = events[index].0;
    (
        events_x,
        ny - units_to_fixed(bbox[3]),
        events_x + layout::staff_len(units_to_fixed(bbox[2] - bbox[0]), mag),
        ny - units_to_fixed(bbox[1]),
    )
}

/// Lays out one n-olet: p1/p2 of the bracket, then the number, then the
/// bracket hole and its polyline.
#[allow(clippy::too_many_arguments)] // ported signature: tuplet, elements, beams, stems, staff
fn layout_tuplet(
    out: &mut DisplayList,
    tuplet: &TupletAtom,
    members: &[usize],
    events: &[(i32, &Atom)],
    stems: &[Option<(bool, i32)>],
    beam_of: &[Option<usize>],
    beam_members: &[Vec<usize>],
    staff_y: i32,
    lines: i32,
    spec: &PageSpec,
    mag: i32,
    horizon: &mut crate::skyline::Skyline,
) {
    let cr1 = members[0];
    let cr2 = *members.last().unwrap();
    let is_up = compute_direction(tuplet, members, events, stems);
    let has_bracket =
        calc_has_bracket(tuplet, members, events, stems, beam_of, beam_members, is_up);
    let scale = |value: i32| layout::staff_len(value, mag);
    let final_up = |index: usize| -> bool {
        stems
            .get(index)
            .copied()
            .flatten()
            .map(|(up, _)| up)
            .unwrap_or_else(|| {
                events[index]
                    .1
                    .chord
                    .as_ref()
                    .is_some_and(|chord| chord.stem_up)
            })
    };
    let stem = |index: usize| -> Option<(bool, i32)> {
        let chord = events[index].1.chord.as_ref()?;
        if !crate::atoms::has_stem(chord.duration) {
            return None;
        }
        let (up, len) = stems
            .get(index)
            .copied()
            .flatten()
            .unwrap_or((chord.stem_up, chord.stem_len));
        Some((up, len))
    };
    let stem_x = |index: usize, up: bool| -> i32 {
        let chord = events[index].1.chord.as_ref().unwrap();
        let anchor = if up {
            chord.notes.first()
        } else {
            chord.notes.last()
        };
        let head = anchor.map_or("noteheadBlack", |note| note.head);
        let left = glyph(head).map_or(0, |glyph| units_to_fixed(glyph.bbox[0]));
        events[index].0 - scale(left)
            + scale(
                spec.strokes
                    .stem_left(crate::layout::stem_anchor_x(head, up), up),
            )
    };
    let stem_y = |index: usize, up: bool| -> (i32, i32) {
        let chord = events[index].1.chord.as_ref().unwrap();
        let len = stem(index).unwrap().1;
        let anchor = chord.notes.iter().map(|note| note.line).fold(
            if up { i32::MIN } else { i32::MAX },
            |acc, line| {
                if up {
                    acc.max(line)
                } else {
                    acc.min(line)
                }
            },
        );
        let anchor = if anchor == i32::MIN || anchor == i32::MAX {
            4
        } else {
            anchor
        };
        let ny = staff_y + events[index].1.dy + anchor * HALF_SP;
        if up {
            (ny - len, ny)
        } else {
            (ny, ny + len)
        }
    };

    // // Port of `TupletLayout::layoutBracket` (`tupletlayout.cpp:270-303`).
    let head_width = glyph("noteheadBlack").map_or(SP, |glyph| units_to_fixed(glyph.bbox[2]));
    let mut v_head = TUPLET_V_HEAD_DISTANCE;
    let stem_left = scale(TUPLET_STEM_DISTANCE - TUPLET_BRACKET_WIDTH / 2);
    let stem_right = scale(TUPLET_STEM_DISTANCE - TUPLET_BRACKET_WIDTH / 2);
    let note_left = scale(TUPLET_NOTE_DISTANCE - TUPLET_BRACKET_WIDTH / 2);
    let note_right = scale(TUPLET_NOTE_DISTANCE - TUPLET_BRACKET_WIDTH / 2);
    let l1 = TUPLET_BRACKET_HOOK_HEIGHT;
    let mut l2l = TUPLET_V_HEAD_DISTANCE;
    let mut l2r = TUPLET_V_HEAD_DISTANCE;
    if is_up {
        v_head = -v_head;
    }
    // `p1 = cr1->pagePos()`, `p2 = cr2->pagePos() + noteHeadWidth` (`:303-309`).
    // Our x is the shared segment grid; a rest's origin is taken as its left
    // edge, and a chord is overridden below.
    // A tuplet moved as a whole is laid out against the staff it is drawn
    // on; `chord_ink` and `stem_y` offset each chord themselves.
    let dy = events[cr1].1.dy;
    let base_y = if members.iter().all(|&index| events[index].1.dy == dy) {
        staff_y + dy
    } else {
        staff_y
    };
    let mut p1 = (events[cr1].0 - note_left, base_y + v_head);
    let mut p2 = (
        events[cr2].0 + scale(head_width) + note_right,
        base_y + v_head,
    );
    let mut xx1 = p1.0;
    if is_up {
        // // Port of `tupletlayout.cpp:324-417`.
        if events[cr1].1.chord.is_some() {
            if stem(cr1).is_some() {
                xx1 = stem_x(cr1, final_up(cr1));
            }
            if final_up(cr1) && stem(cr1).is_some() {
                let (top, _) = stem_y(cr1, true);
                p1 = (stem_x(cr1, true) - stem_left, top);
                l2l = TUPLET_V_STEM_DISTANCE;
            } else {
                let ink = chord_ink(events, cr1, true, staff_y, mag);
                p1 = (ink.0 - note_left, ink.1);
            }
        }
        if events[cr2].1.chord.is_some() {
            if final_up(cr2) && stem(cr2).is_some() {
                let (top, _) = stem_y(cr2, true);
                p2 = (
                    stem_x(cr2, true) + spec.strokes.stem_width + stem_right,
                    top,
                );
                l2r = TUPLET_V_STEM_DISTANCE;
            } else {
                let ink = chord_ink(events, cr2, true, staff_y, mag);
                p2 = (ink.2 + note_right, ink.1);
            }
        }
        // A rest endpoint shares the y of the chord endpoint (`:353-369`).
        if events[cr1].1.chord.is_none() && events[cr2].1.chord.is_some() {
            if p2.1 < p1.1 {
                p1.1 = p2.1;
            } else {
                p2.1 = p1.1;
            }
        } else if events[cr1].1.chord.is_some() && events[cr2].1.chord.is_none() {
            if p1.1 < p2.1 {
                p2.1 = p1.1;
            } else {
                p1.1 = p2.1;
            }
        }
        // `tupletOutOfStaff` (default true, `styledef.cpp:715`): keep the
        // bracket outside the staff (`:371-383`).
        if p1.1 > base_y {
            p1.1 = base_y;
            l2l = TUPLET_V_STEM_DISTANCE;
        }
        if p2.1 > base_y {
            p2.1 = base_y;
            l2r = TUPLET_V_STEM_DISTANCE;
        }
        // Slope limit, `:385-393`.
        let dx = p2.0 - p1.0;
        if dx != 0 {
            let slope = (p2.1 - p1.1) as f64 / dx as f64;
            if slope < -TUPLET_MAX_SLOPE {
                p1.1 = p2.1 + (TUPLET_MAX_SLOPE * dx as f64) as i32;
            } else if slope > TUPLET_MAX_SLOPE {
                p2.1 = p1.1 + (TUPLET_MAX_SLOPE * dx as f64) as i32;
            }
        }
        // Middle-element collisions, `:395-417`: `item->elements()` holds
        // direct elements only, so a nested tuplet in the middle is skipped.
        let direct = direct_elements(members, events, tuplet.id);
        if direct.len() >= 3 && dx != 0 {
            let slope = (p2.1 - p1.1) as f64 / dx as f64;
            for element in &direct[1..direct.len() - 1] {
                let DirectElement::Chord(index) = *element else {
                    continue;
                };
                if events[index].1.chord.is_none() || stem(index).is_none() {
                    continue;
                }
                let (top, x3, width) = if final_up(index) {
                    let (top, _) = stem_y(index, true);
                    (top, stem_x(index, true), spec.strokes.stem_width)
                } else {
                    let ink = chord_ink(events, index, true, staff_y, mag);
                    (ink.1, ink.0, ink.2 - ink.0)
                };
                let x3 = x3 + width / 2;
                let y0 = p1.1 as f64 + (x3 - p1.0) as f64 * slope;
                let c = y0 - top as f64;
                if c > 0.0 {
                    let c = c as i32;
                    p1.1 -= c;
                    p2.1 -= c;
                }
            }
        }
    } else {
        // // Port of `tupletlayout.cpp:418-510` (mirror of the up branch).
        if events[cr1].1.chord.is_some() {
            if stem(cr1).is_some() {
                xx1 = stem_x(cr1, final_up(cr1));
            }
            if !final_up(cr1) && stem(cr1).is_some() {
                let (_, bottom) = stem_y(cr1, false);
                p1 = (stem_x(cr1, false) - stem_left, bottom);
                l2l = TUPLET_V_STEM_DISTANCE;
            } else {
                let ink = chord_ink(events, cr1, false, staff_y, mag);
                p1 = (ink.0 - note_left, ink.3);
            }
        }
        if events[cr2].1.chord.is_some() {
            if !final_up(cr2) && stem(cr2).is_some() {
                let (_, bottom) = stem_y(cr2, false);
                p2 = (
                    stem_x(cr2, false) + spec.strokes.stem_width + stem_right,
                    bottom,
                );
                l2r = TUPLET_V_STEM_DISTANCE;
            } else {
                let ink = chord_ink(events, cr2, false, staff_y, mag);
                p2 = (ink.2 + note_right, ink.3);
            }
        }
        if events[cr1].1.chord.is_none() && events[cr2].1.chord.is_some() {
            if p2.1 > p1.1 {
                p1.1 = p2.1;
            } else {
                p2.1 = p1.1;
            }
        } else if events[cr1].1.chord.is_some() && events[cr2].1.chord.is_none() {
            if p1.1 > p2.1 {
                p2.1 = p1.1;
            } else {
                p1.1 = p2.1;
            }
        }
        let staff_bottom = base_y + (lines - 1).max(0) * SP;
        if staff_bottom > p1.1 {
            p1.1 = staff_bottom;
            l2l = TUPLET_V_STEM_DISTANCE;
        }
        if staff_bottom > p2.1 {
            p2.1 = staff_bottom;
            l2r = TUPLET_V_STEM_DISTANCE;
        }
        let dx = p2.0 - p1.0;
        if dx != 0 {
            let slope = (p2.1 - p1.1) as f64 / dx as f64;
            if slope < -TUPLET_MAX_SLOPE {
                p2.1 = p1.1 - (TUPLET_MAX_SLOPE * dx as f64) as i32;
            } else if slope > TUPLET_MAX_SLOPE {
                p1.1 = p2.1 - (TUPLET_MAX_SLOPE * dx as f64) as i32;
            }
        }
        // Same direct-element walk as the up branch (`:461-490`).
        let direct = direct_elements(members, events, tuplet.id);
        if direct.len() >= 3 && dx != 0 {
            let slope = (p2.1 - p1.1) as f64 / dx as f64;
            for element in &direct[1..direct.len() - 1] {
                let DirectElement::Chord(index) = *element else {
                    continue;
                };
                if events[index].1.chord.is_none() || stem(index).is_none() {
                    continue;
                }
                let (bottom, x3, width) = if final_up(index) {
                    let ink = chord_ink(events, index, false, staff_y, mag);
                    (ink.3, ink.0, ink.2 - ink.0)
                } else {
                    let (_, bottom) = stem_y(index, false);
                    (bottom, stem_x(index, false), spec.strokes.stem_width)
                };
                let x3 = x3 + width / 2;
                let y0 = p1.1 as f64 + (x3 - p1.0) as f64 * slope;
                let c = y0 - bottom as f64;
                if c < 0.0 {
                    let c = c as i32;
                    p1.1 -= c;
                    p2.1 -= c;
                }
            }
        }
    }
    // Non-chord endpoints use the element's own bounding rect
    // (`tupletlayout.cpp:512-520`).
    if events[cr1].1.chord.is_none() {
        p1.0 = events[cr1].0 - note_left;
    }
    if events[cr2].1.chord.is_none() {
        let width = match events[cr2].1.kind {
            AtomKind::Rest { duration, .. } => glyph(crate::atoms::rest_name(duration))
                .map_or(SP, |glyph| units_to_fixed(glyph.bbox[2] - glyph.bbox[0])),
            _ => head_width,
        };
        p2.0 = events[cr2].0 + scale(width) + note_right;
    }
    // `tupletlayout.cpp:533-534`: user offsets added before `l2l`/`l2r` and
    // before the number and slope follow from p1/p2.
    crate::tuplet_autoplace::apply_user_points(&mut p1, &mut p2, tuplet.user_p1, tuplet.user_p2);
    // `:537-543`: away from the staff by the head/stem distance. The parent
    // offset (`mp`) and `staffOffsetY` are already folded into our page
    // coordinates and staff magnitude.
    p1.1 -= l2l * if is_up { 1 } else { -1 };
    p2.1 -= l2r * if is_up { 1 } else { -1 };

    // // Port of `createNumber` (`:151-211`) and the number placement
    // (`:551-580`).
    let text: String = match tuplet.number_type {
        TupletNumberType::Number => format!("{}", tuplet.ratio_num),
        TupletNumberType::Ratio => format!("{}:{}", tuplet.ratio_num, tuplet.ratio_den),
        TupletNumberType::None => String::new(),
    };
    let small = members.iter().all(|&index| {
        events[index]
            .1
            .chord
            .as_ref()
            .is_some_and(|chord| chord.grace)
    });
    // The n-olet number is part of the notation: `tupletFontSize` at the
    // staff's own magnitude, not the "Taille du texte" setting
    // (`TupletLayout::createNumber`, `tupletlayout.cpp:151-211`; see
    // [`notation_symbol_em`]).
    let em = notation_symbol_em(spec, TUPLET_FONT_SIZE) * if small { SMALL_NOTE_MAG } else { 1024 }
        / 1024;
    let number_width = text_ink_width(&text, em, mag);
    let y_number = (p1.1 + p2.1) / 2 - l1 * if is_up { 1 } else { -1 };
    let x_number = if beam_of[cr1].is_some() && beam_of[cr1] == beam_of[cr2] && !has_bracket {
        // Beamed tuplets centre the number on the beam (`:563-572`).
        if is_up == final_up(cr1) {
            xx1 + (events[cr2].0 - events[cr1].0) / 2
        } else {
            p1.0 + (p2.0 - p1.0) / 2
        }
    } else {
        p1.0 + (p2.0 - p1.0) / 2
    };

    // // Port of the bracket-hole width (`:582-633`).
    let mut bracket_l: Vec<(i32, i32)> = Vec::new();
    let mut bracket_r: Vec<(i32, i32)> = Vec::new();
    if has_bracket {
        let slope = if p2.0 != p1.0 {
            (p2.1 - p1.1) as f64 / (p2.0 - p1.0) as f64
        } else {
            0.0
        };
        let number_gap = scale(SP * 35 / 100); // 0.35 sp, `:584`
        if is_up {
            if !text.is_empty() {
                let mut x = x_number - number_width / 2 - number_gap;
                p1.0 = p1.0.min(x - l1 / 2);
                let y = p1.1 + ((x - p1.0) as f64 * slope) as i32;
                bracket_l = alloc::vec![(p1.0, p1.1), (p1.0, p1.1 - l1), (x, y - l1)];
                x = x_number + number_width / 2 + number_gap;
                p2.0 = p2.0.max(x + l1 / 2);
                let y = p1.1 + ((x - p1.0) as f64 * slope) as i32;
                bracket_r = alloc::vec![(x, y - l1), (p2.0, p2.1 - l1), (p2.0, p2.1)];
            } else {
                bracket_l = alloc::vec![
                    (p1.0, p1.1),
                    (p1.0, p1.1 - l1),
                    (p2.0, p2.1 - l1),
                    (p2.0, p2.1)
                ];
            }
        } else if !text.is_empty() {
            let mut x = x_number - number_width / 2 - number_gap;
            p1.0 = p1.0.min(x - l1 / 2);
            let y = p1.1 + ((x - p1.0) as f64 * slope) as i32;
            bracket_l = alloc::vec![(p1.0, p1.1), (p1.0, p1.1 + l1), (x, y + l1)];
            x = x_number + number_width / 2 + number_gap;
            p2.0 = p2.0.max(x + l1 / 2);
            let y = p1.1 + ((x - p1.0) as f64 * slope) as i32;
            bracket_r = alloc::vec![(x, y + l1), (p2.0, p2.1 + l1), (p2.0, p2.1)];
        } else {
            bracket_l = alloc::vec![
                (p1.0, p1.1),
                (p1.0, p1.1 + l1),
                (p2.0, p2.1 + l1),
                (p2.0, p2.1)
            ];
        }
    }

    // `TDraw::draw(const Tuplet*)` draws the number first, then the bracket
    // (`tdraw.cpp:3274-3298`).
    let item_start = out.items.len();
    place_number(out, &text, x_number, y_number, em, mag);
    if has_bracket {
        draw_bracket(out, &bracket_l, scale(TUPLET_BRACKET_WIDTH));
        draw_bracket(out, &bracket_r, scale(TUPLET_BRACKET_WIDTH));
    }
    if tuplet.autoplace {
        // `TupletLayout::layout` tail (`tupletlayout.cpp:88-90`):
        // `Autoplace::autoplaceMeasureElement(item, ldata, isUp, add=true)`.
        crate::tuplet_autoplace::autoplace(
            out, item_start, is_up, &bracket_l, &bracket_r, l1, staff_y, mag, horizon,
        );
    } else {
        // `Autoplace::autoplaceMeasureElement` (`autoplace.cpp:136-198`)
        // wraps the skyline add in `if (item->autoplace())`: the drawn ink
        // of a n-olet with `<autoplace>0` stays out of every later skyline.
        for item in &mut out.items[item_start..] {
            item.skyline_ignored = true;
        }
    }
}

/// Ink width of a tuplet number in fixed staff spaces at the drawn staff
/// scale, in the italic face (`tupletFontStyle`, `styledef.cpp:731`).
fn text_ink_width(text: &str, em: i32, mag: i32) -> i32 {
    let advance_em = layout::staff_len(em, mag);
    let mut pen = 0;
    let mut left = i32::MAX;
    let mut right = i32::MIN;
    for character in text.chars() {
        let Ok(codepoint) = u16::try_from(character) else {
            continue;
        };
        let Some(glyph) = text_glyph(codepoint, false, true) else {
            continue;
        };
        left = left.min(pen + i32::from(glyph.bbox[0]) * advance_em / i32::from(UPEM));
        right = right.max(pen + i32::from(glyph.bbox[2]) * advance_em / i32::from(UPEM));
        pen += text_advance(codepoint, advance_em, false, true);
    }
    if left > right {
        0
    } else {
        right - left
    }
}

/// Draws one text run with its ink box centred on `(cx, cy)`, the
/// `HCENTER, VCENTER` alignment of the tuplet text style
/// (`styledef.cpp:733`, applied in `TextLayout::layoutBaseTextBase1`,
/// `textlayout.cpp:107-120`).
fn place_number(out: &mut DisplayList, text: &str, cx: i32, cy: i32, em: i32, mag: i32) {
    if text.is_empty() {
        return;
    }
    let advance_em = layout::staff_len(em, mag);
    let mut pen = 0;
    let mut left = i32::MAX;
    let mut right = i32::MIN;
    let mut top = i32::MAX;
    let mut bottom = i32::MIN;
    for character in text.chars() {
        let Ok(codepoint) = u16::try_from(character) else {
            continue;
        };
        let Some(glyph) = text_glyph(codepoint, false, true) else {
            continue;
        };
        left = left.min(pen + i32::from(glyph.bbox[0]) * advance_em / i32::from(UPEM));
        right = right.max(pen + i32::from(glyph.bbox[2]) * advance_em / i32::from(UPEM));
        top = top.min(-i32::from(glyph.bbox[3]) * em / i32::from(UPEM));
        bottom = bottom.max(-i32::from(glyph.bbox[1]) * em / i32::from(UPEM));
        pen += text_advance(codepoint, advance_em, false, true);
    }
    if left > right {
        return;
    }
    let baseline = cy - (top + bottom) / 2;
    let mut pen = cx - (left + right) / 2;
    let mut first = true;
    for character in text.chars() {
        let Ok(codepoint) = u16::try_from(character) else {
            continue;
        };
        if text_glyph(codepoint, false, true).is_some() {
            // `tupletFontStyle` is italic (`styledef.cpp:731`).
            let mut item = DisplayItem::text_styled(
                ItemKind::Tuplet,
                codepoint,
                pen,
                baseline,
                em,
                false,
                true,
            );
            if first {
                item.text_fragment_start = true;
                first = false;
            }
            out.push(item);
        }
        pen += text_advance(codepoint, advance_em, false, true);
    }
}

/// Draws one polyline of the bracket with the pen width of
/// `tupletBracketWidth`: vertical hooks as rectangles, slanted runs as
/// stroke-centred slabs (`TDraw::draw(const Tuplet*)`, `tdraw.cpp:3289-3298`,
/// `painter->drawPolyline`).
fn draw_bracket(out: &mut DisplayList, points: &[(i32, i32)], width: i32) {
    for pair in points.windows(2) {
        let (x1, y1) = pair[0];
        let (x2, y2) = pair[1];
        if x1 == x2 {
            let (top, height) = if y1 <= y2 {
                (y1, y2 - y1)
            } else {
                (y2, y1 - y2)
            };
            if height > 0 {
                out.push(DisplayItem::rect(
                    ItemKind::Tuplet,
                    x1 - width / 2,
                    top,
                    width,
                    height,
                ));
            }
        } else {
            out.push(DisplayItem::beam(
                ItemKind::Tuplet,
                x1,
                y1 - width / 2,
                x2,
                y2 - width / 2,
                width,
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::atoms::{ChordAtom, NoteAtom};
    use crate::identity::NoteIdentity;
    use alloc::vec;

    /// One 16th-note chord at `x`; `tuplet` is `(first, last, number type)`.
    fn chord(
        x: i32,
        segment: u16,
        beams: u8,
        mode: BeamMode,
        tuplet: Option<(bool, bool, TupletNumberType)>,
    ) -> Atom {
        let mut atom = Atom::at_segment(x, AtomKind::Chord, segment);
        atom.chord = Some(ChordAtom {
            duration: 5,
            dots: 0,
            grace: false,
            slash: false,
            stem_up: true,
            stem_len: 3584,
            notes: vec![NoteAtom {
                hidden: false,
                spelling: (14, 60),
                line: 4,
                head: "noteheadBlack",
                accidental: None,
                accidental_bracket: Default::default(),
                accidental_x: None,
                id: NoteIdentity::default(),
                parentheses: false,
                dot_offset: 0,
            }],
            shared_head: false,
            note_parens: Vec::new(),
        });
        atom.voice = 0;
        atom.beams = beams;
        atom.beam_mode = mode;
        atom.tick = i32::from(segment) * 160;
        atom.ticks = 160;
        atom.tuplets = tuplet
            .map(|(first, last, number_type)| {
                vec![TupletAtom {
                    id: 0,
                    ratio_num: 3,
                    ratio_den: 2,
                    number_type,
                    bracket: None,
                    placement: None,
                    user_p1: Default::default(),
                    user_p2: Default::default(),
                    autoplace: true,
                    hooks: 1,
                    first,
                    last,
                }]
            })
            .unwrap_or_default();
        atom
    }

    #[test]
    fn a_rest_tuplet_follows_the_voices_of_the_measure() {
        // `tupletlayout.cpp:231-241`, `hasVoices(staffIdx)` without interval.
        let rest = |voice, tick| {
            let kind = AtomKind::Rest {
                duration: 5,
                dots: 0,
                measure: false,
            };
            let mut atom = Atom::at_segment(0, kind, 0);
            atom.voice = voice;
            atom.tick = tick;
            atom.ticks = 160;
            atom
        };
        let tuplet = TupletAtom {
            id: 0,
            ratio_num: 3,
            ratio_den: 2,
            number_type: TupletNumberType::Number,
            bracket: None,
            placement: None,
            user_p1: Default::default(),
            user_p2: Default::default(),
            autoplace: true,
            hooks: 1,
            first: true,
            last: true,
        };
        let up = |atoms: &[Atom]| {
            let events: Vec<(i32, &Atom)> = atoms.iter().map(|atom| (0, atom)).collect();
            compute_direction(&tuplet, &[0], &events, &[])
        };
        assert!(up(&[rest(0, 0)]));
        assert!(!up(&[rest(1, 0)]), "second voice alone");
        // The first voice's own tuplet stays above when voices exist.
        assert!(up(&[rest(0, 0), rest(1, 960)]));
    }

    /// The witness shape: a beamed 16th triplet. Its number is centred on the
    /// beam and no bracket is needed (`tupletlayout.cpp:229-231`).
    fn beamed_triplet(number_type: TupletNumberType) -> Vec<Atom> {
        vec![
            chord(0, 0, 2, BeamMode::Begin, Some((true, false, number_type))),
            chord(1000, 1, 2, BeamMode::Mid, Some((false, false, number_type))),
            chord(2000, 2, 2, BeamMode::End, Some((false, true, number_type))),
        ]
    }

    fn page(atoms: &[Atom]) -> DisplayList {
        page_with(atoms, &PageSpec::default(), 1024)
    }

    fn page_with(atoms: &[Atom], spec: &PageSpec, mag: i32) -> DisplayList {
        let events: Vec<(i32, &Atom)> = atoms.iter().map(|atom| (atom.x, atom)).collect();
        let stems = vec![Some((true, 3584)); atoms.len()];
        let mut out = DisplayList::new(0);
        let mut horizon = crate::skyline::Skyline::new();
        place_system(&mut out, &events, &stems, 0, 5, spec, 0, mag, &mut horizon);
        out
    }

    /// Font em of the n-olet number, in fixed staff spaces (1/1024).
    fn number_size(list: &DisplayList) -> i32 {
        list.items
            .iter()
            .find_map(|item| match item.geometry {
                crate::display::Geometry::Text { size, .. } if item.kind == ItemKind::Tuplet => {
                    Some(size)
                }
                _ => None,
            })
            .expect("a tuplet number")
    }

    #[test]
    fn beamed_triplet_draws_one_number_and_no_bracket() {
        let list = page(&beamed_triplet(TupletNumberType::Number));
        let numbers: Vec<_> = list
            .items
            .iter()
            .filter(|item| item.kind == ItemKind::Tuplet)
            .collect();
        assert_eq!(numbers.len(), 1, "one tuplet number: {numbers:?}");
        assert!(matches!(
            numbers[0].geometry,
            crate::display::Geometry::Text { .. }
        ));
        // Centred on the beam: stem x of the first chord plus half the chord
        // span (`tupletlayout.cpp:563-572`), one hook height above the stems
        // (`:559`).
        let head = glyph("noteheadBlack").unwrap();
        let stem_x = units_to_fixed(head.bbox[2]) - crate::strokes::Strokes::default().stem_width;
        let expected_x = stem_x + 1000;
        let expected_y = 4 * HALF_SP - 3584 - TUPLET_V_STEM_DISTANCE - TUPLET_BRACKET_HOOK_HEIGHT;
        let bbox = numbers[0].bbox(&list).unwrap();
        assert!(
            ((bbox.0 + bbox.2) / 2 - expected_x).abs() <= 2,
            "number centre x {} vs beam centre {expected_x}",
            (bbox.0 + bbox.2) / 2
        );
        assert!(
            ((bbox.1 + bbox.3) / 2 - expected_y).abs() <= 2,
            "number centre y {} vs {expected_y}",
            (bbox.1 + bbox.3) / 2
        );
        // No bracket: no non-text Tuplet item (hooks are rects, lines beams).
        assert!(!list.items.iter().any(|item| item.kind == ItemKind::Tuplet
            && !matches!(item.geometry, crate::display::Geometry::Text { .. })));
    }

    #[test]
    fn ratio_number_writes_numerator_colon_denominator() {
        let list = page(&beamed_triplet(TupletNumberType::Ratio));
        let codepoints: Vec<u16> = list
            .items
            .iter()
            .filter_map(|item| match item.geometry {
                crate::display::Geometry::Text { codepoint, .. }
                    if item.kind == ItemKind::Tuplet =>
                {
                    Some(codepoint)
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            codepoints,
            vec![u16::from(b'3'), u16::from(b':'), u16::from(b'2')]
        );
    }

    #[test]
    fn a_4_4_tuplet_shows_the_raw_numbers() {
        // `tupletlayout.cpp:186-188`: the number is `ratio().numerator()`
        // and the ratio mode `numerator:denominator()`, with the raw
        // `<actualNotes>`/`<normalNotes>` (`dom/tuplet.cpp:590-592`).
        let numbers = |kind, num, den| {
            let mut atoms = beamed_triplet(kind);
            for atom in &mut atoms {
                for tuplet in &mut atom.tuplets {
                    tuplet.ratio_num = num;
                    tuplet.ratio_den = den;
                }
            }
            page(&atoms)
                .items
                .into_iter()
                .filter_map(|item| match item.geometry {
                    crate::display::Geometry::Text { codepoint, .. }
                        if item.kind == ItemKind::Tuplet =>
                    {
                        Some(codepoint)
                    }
                    _ => None,
                })
                .collect::<Vec<u16>>()
        };
        assert_eq!(
            numbers(TupletNumberType::Number, 4, 4),
            vec![u16::from(b'4')]
        );
        assert_eq!(
            numbers(TupletNumberType::Ratio, 4, 4),
            vec![u16::from(b'4'), u16::from(b':'), u16::from(b'4')]
        );
        assert_eq!(
            numbers(TupletNumberType::Number, 3, 2),
            vec![u16::from(b'3')]
        );
    }

    #[test]
    fn no_text_number_type_still_keeps_the_group_silent() {
        let list = page(&beamed_triplet(TupletNumberType::None));
        assert_eq!(list.count(ItemKind::Tuplet), 0);
    }

    /// The n-olet number is notation, not a written indication: its size is
    /// `tupletFontSize` at the staff's magnitude, untouched by "Taille du
    /// texte" (`user_text_scale`, `lyricSize`) or by the viewer's zoom
    /// compensation (`notation_text_scale`).
    #[test]
    fn tuplet_number_follows_the_staff_and_ignores_text_settings() {
        let atoms = beamed_triplet(TupletNumberType::Number);
        let print = PageSpec::default();
        let base = number_size(&page_with(&atoms, &print, 1024));
        // 9 pt measured against MuseScore's default 1.75 mm spatium.
        assert_eq!(base, 1857);
        let mut viewer = print.clone();
        viewer.user_text_scale = 0.5;
        viewer.notation_text_scale = 2.0;
        viewer.lyric_em_override = Some(4096);
        viewer.lyric_size_mei = Some(9.0);
        assert_eq!(
            number_size(&page_with(&atoms, &viewer, 1024)),
            base,
            "text settings must not resize the n-olet number"
        );
        // A half-size part (staff magnitude) draws it half as large, once.
        let mut half = page_with(&atoms, &print, 512);
        for item in &mut half.items {
            item.scale_staff(0, 512);
        }
        assert_eq!(number_size(&half), base / 2);
    }

    #[test]
    fn unbeamable_group_draws_a_bracket() {
        // Single chords (no beam group): `calcHasBracket` returns true at
        // `dom/tuplet.cpp:219-224`, so hooks and a line are drawn around the
        // number.
        let atoms = vec![
            chord(
                0,
                0,
                0,
                BeamMode::Auto,
                Some((true, false, TupletNumberType::Number)),
            ),
            chord(
                2000,
                1,
                0,
                BeamMode::Auto,
                Some((false, true, TupletNumberType::Number)),
            ),
        ];
        let list = page(&atoms);
        let text = list
            .items
            .iter()
            .filter(|item| {
                item.kind == ItemKind::Tuplet
                    && matches!(item.geometry, crate::display::Geometry::Text { .. })
            })
            .count();
        let ink = list
            .items
            .iter()
            .filter(|item| {
                item.kind == ItemKind::Tuplet
                    && !matches!(item.geometry, crate::display::Geometry::Text { .. })
            })
            .count();
        assert_eq!(text, 1);
        // Number present: two three-point polylines -> 2 hooks (rects) and
        // 2 slanted lines (beams).
        assert_eq!(ink, 4, "two hooks and two bracket lines");
    }
}
