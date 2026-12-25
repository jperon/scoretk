// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/rendering/score/chordlayout.cpp`
// (`getNoteListForDots`, `placeDots`, `layoutChords3`), `engraving/dom/note.cpp`
// (`setDotRelativeLine`), `engraving/dom/measure.cpp` (`hasVoices`) et
// `engraving/dom/chord.cpp` (`combineVoice`) de MuseScore Studio, Copyright (C)
// MuseScore Limited and others, modifié (réécrit en Rust) en 2026.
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

//! Augmentation-dot line offsets of the notes of one segment.
//!
//! MuseScore decides on which side of a note dot a dotted note is placed from
//! the note's voice and from its visible, dotted neighbours on the same staff
//! at the same tick, not from the stem alone: `ChordLayout::layoutChords3`
//! (`chordlayout.cpp:2634-2703`) picks a direction, then
//! `ChordLayout::placeDots` (`chordlayout.cpp:2468-2564`) resolves occupied
//! spaces using `getNoteListForDots` (`chordlayout.cpp:2794-2894`). The
//! resulting `dotRelativeLine` (`dom/note.cpp:2054-2105`) is stored on the
//! note as [`crate::atoms::NoteAtom::dot_offset`] in half-space units: a dot
//! on a line moves by ±1, a dot on a space stays on it (0), except a unison
//! within one chord (±2).
//!
//! The pass runs once per ChordRest segment, when every voice of the staff at
//! that tick is known, before the segment shape is prepared for spacing.
//! Cross-staff notes are not available in the source staff's segment and are
//! left out (see the limitations of § 128 of `docs/agents/engraving.md`).

use alloc::collections::BTreeMap;
use alloc::vec::Vec;
use core::cmp::Reverse;

use scoretk_core::model::{Measure, Score, SegmentItem, SegmentType};

use crate::atoms::Atom;
use crate::voices::model_ticks;

/// `DirectionV`, reduced to the dot direction values used by
/// `Note::userDotPosition`/`Note::dotPosition` (`dom/note.h:318-321,515-516`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Direction {
    /// `DirectionV::AUTO`.
    Auto,
    /// `DirectionV::DOWN`.
    Down,
    /// `DirectionV::UP`.
    Up,
}

/// One note in the layout lists of `layoutChords3`.
struct DotNote {
    event: usize,
    note: usize,
    line: i32,
    visible: bool,
    /// `Note::dotsHidden()`: a shared head hides the down-stem voice's dots
    /// (`chordlayout.cpp:2069-2097`, `crate::atoms::ChordAtom::shared_head`).
    dots_hidden: bool,
    voice: u32,
    chord_dots: u8,
    chord_up: bool,
    /// Index into the `chords` vector of this group.
    chord: usize,
    direction: Direction,
    offset: i32,
}

/// One dotted or plain chord of the group, in `posInfo.chords` order.
struct DotChord {
    event: usize,
    dots: u8,
    up: bool,
    voice: u32,
    /// Global note indices in `Chord::notes()` order (`noteIsBefore`,
    /// `dom/utils.cpp:1945-1972`: descending line, then ascending pitch).
    notes: Vec<usize>,
}

/// Computes the dot line offset of every note in one ChordRest segment.
///
/// `events` is the slice of the segment's atoms; `score`, `measure` and
/// `staff_index` let `Measure::hasVoices` (`dom/measure.cpp:2360-2419`) be
/// queried as `getNoteListForDots` does.
pub(crate) fn resolve(events: &mut [Atom], score: &Score, measure: &Measure, staff_index: usize) {
    for event in events.iter_mut() {
        if let Some(chord) = event.chord.as_mut() {
            for note in &mut chord.notes {
                note.dot_offset = 0;
            }
        }
    }
    // `ChordLayout::layoutChords1` puts the chords of the segment in track
    // order (`chordlayout.cpp:1650-1815`); same-source chords moved to another
    // staff (`staff_move != 0`) have another `vStaffIdx()` and are excluded.
    let mut main: Vec<usize> = events
        .iter()
        .enumerate()
        .filter(|(_, event)| !event.grace && event.staff_move == 0 && event.chord.is_some())
        .map(|(index, _)| index)
        .collect();
    main.sort_by_key(|&index| events[index].voice);
    if !main.is_empty() {
        resolve_group(events, &main, Some((score, measure, staff_index)));
    }
    // A grace chord calls `layoutChords3({c}, c->notes())` on its own
    // (`chordlayout.cpp:1697`); its duration is not a segment length, so the
    // measure-wide `hasVoices` query is not used.
    let graces: Vec<usize> = events
        .iter()
        .enumerate()
        .filter(|(_, event)| event.grace && event.staff_move == 0 && event.chord.is_some())
        .map(|(index, _)| index)
        .collect();
    for grace in graces {
        resolve_group(events, &[grace], None);
    }
}

/// Resolves the dot offsets of the chords of one `layoutChords3` call and
/// writes them back into the notes of `events`.
fn resolve_group(
    events: &mut [Atom],
    event_indices: &[usize],
    measure_query: Option<(&Score, &Measure, usize)>,
) {
    let mut notes: Vec<DotNote> = Vec::new();
    let mut chords: Vec<DotChord> = Vec::new();
    for &event_index in event_indices {
        let event = &events[event_index];
        let Some(chord) = event.chord.as_ref() else {
            continue;
        };
        // `Chord::sortNotes` orders `notes()` by `noteIsBefore`
        // (`dom/chord.cpp:2223-2226`, `dom/utils.cpp:1945-1972`): larger line
        // first. Our `NoteAtom` list is ascending line; sort a copy through a
        // stable descending line sort.
        let mut note_atom_indices: Vec<usize> = (0..chord.notes.len()).collect();
        note_atom_indices.sort_by(|&a, &b| chord.notes[b].line.cmp(&chord.notes[a].line));
        let chord_index = chords.len();
        let mut chord_notes = Vec::with_capacity(note_atom_indices.len());
        for atom_note_index in note_atom_indices {
            let atom_note = &chord.notes[atom_note_index];
            let global = notes.len();
            notes.push(DotNote {
                event: event_index,
                note: atom_note_index,
                line: atom_note.line,
                // `Note::visible()` (`dom/note.h`: not hidden).
                visible: !atom_note.hidden,
                dots_hidden: chord.shared_head,
                voice: event.voice,
                chord_dots: chord.dots,
                chord_up: chord.stem_up,
                chord: chord_index,
                direction: Direction::Auto,
                offset: 0,
            });
            chord_notes.push(global);
        }
        chords.push(DotChord {
            event: event_index,
            dots: chord.dots,
            up: chord.stem_up,
            voice: event.voice,
            notes: chord_notes,
        });
    }

    // `layoutChords3` builds its `notes` list as `posInfo.upStemNotes`
    // followed by `posInfo.downStemNotes`, then sorts it descending by line
    // when more than one voice is present (`chordlayout.cpp:1765-1814`).
    let mut order: Vec<usize> = Vec::with_capacity(notes.len());
    for chord in chords.iter().filter(|chord| chord.up) {
        order.extend(chord.notes.iter().copied());
    }
    for chord in chords.iter().filter(|chord| !chord.up) {
        order.extend(chord.notes.iter().copied());
    }
    if chords.len() > 1 {
        order.sort_by(|&a, &b| notes[b].line.cmp(&notes[a].line));
    }

    // `ChordLayout::layoutChords3` (`chordlayout.cpp:2650-2703`): resolve the
    // dot direction from the visible dotted neighbours above and below.
    for position in (0..order.len()).rev() {
        let note_index = order[position];
        let mut direction = Direction::Auto; // `userDotPosition()` (AUTO: absent from model)
                                             // `layoutChords3` (`chordlayout.cpp:2655`): neighbours are resolved
                                             // only for a visible note with visible dots when the segment holds
                                             // more than one note.
        if notes[note_index].chord_dots > 0
            && order.len() > 1
            && notes[note_index].visible
            && !notes[note_index].dots_hidden
            && direction == Direction::Auto
        {
            // `Above`/`below` are relative to the note's line: in the
            // descending-line list, `notes[i + 1]` is above (smaller line) and
            // `notes[i - 1]` is below (larger line).
            let above = if position + 1 < order.len() {
                let candidate = order[position + 1];
                let valid = notes[candidate].visible
                    && !notes[candidate].dots_hidden
                    && notes[candidate].chord_dots != 0;
                // `Chord::combineVoice` (`dom/chord.cpp:982-985`) is true by
                // default (`styledef.cpp:222` `combineVoice` true, AUTO chord
                // attribute not in the model).
                valid.then_some(candidate)
            } else {
                None
            };
            let below = if position > 0 {
                let candidate = order[position - 1];
                let valid = notes[candidate].visible
                    && !notes[candidate].dots_hidden
                    && notes[candidate].chord_dots != 0;
                valid.then_some(candidate)
            } else {
                None
            };
            let line = notes[note_index].line;
            let interval_above = above.map_or(1000, |index| line - notes[index].line);
            let interval_below = below.map_or(1000, |index| notes[index].line - line);
            if line & 1 == 0 {
                // Line.
                if interval_above == 1 && interval_below != 1 {
                    direction = Direction::Down;
                } else if interval_below == 1 && interval_above != 1 {
                    direction = Direction::Up;
                } else if interval_above == 0 || interval_below == 0 {
                    // Unison conflicts are resolved by `placeDots` later.
                    direction = Direction::Auto;
                }
            } else if interval_above == 0 {
                // Space unison: `above` is known to have dots here.
                if notes[note_index].voice & 1 == 0 {
                    direction = Direction::Up; // space, does not matter
                } else if let Some(above_index) = above {
                    if notes[above_index].voice & 1 == 0 {
                        notes[above_index].direction = Direction::Up;
                    } else {
                        direction = Direction::Down;
                    }
                }
            }
        }
        if direction == Direction::Auto {
            direction = if notes[note_index].voice & 1 != 0 {
                Direction::Down
            } else {
                Direction::Up
            };
        }
        notes[note_index].direction = direction;
    }

    // `ChordLayout::placeDots` (`chordlayout.cpp:2468-2564`).
    let Some(first_dotted) = chords.iter().position(|chord| chord.dots > 0) else {
        return;
    };
    let has_voices = measure_query.is_some_and(|(score, measure, staff_index)| {
        // `getNoteListForDots` queries the first dotted chord of `chords`
        // (`chordlayout.cpp:2803`). Its `event.ticks` is `ChordRest::ticks()`
        // (nominal duration, `dom/durationelement.h:62`).
        let event = &events[chords[first_dotted].event];
        measure_has_voices(
            score,
            measure,
            staff_index,
            event.tick,
            event.tick + event.ticks,
        )
    });
    let mut top_down: Vec<usize> = Vec::new();
    let mut bottom_up: Vec<usize> = Vec::new();
    let mut anchored_dots: Vec<i32> = Vec::new();
    if !has_voices {
        // `getNoteListForDots`: `!hasVoices && !(upper || lower cross notes)`
        // (`chordlayout.cpp:2838-2855`). Cross-staff notes are a documented
        // limitation here; only the staff's own notes are present.
        let chord = &chords[first_dotted];
        let adjust_down = (chord.voice & 1 != 0) && !chord.up;
        for &note_index in &chord.notes {
            let note = &notes[note_index];
            if note.line & 1 != 0 {
                let mut new_offset = 0;
                if let Some(&last) = anchored_dots.last() {
                    if last == note.line {
                        let wanted = if adjust_down { 2 } else { -2 };
                        if anchored_dots.len() >= 2
                            && anchored_dots[anchored_dots.len() - 2] == note.line + wanted
                        {
                            new_offset = if adjust_down { -2 } else { 2 };
                        } else {
                            new_offset = wanted;
                        }
                    }
                }
                anchored_dots.push(note.line + new_offset);
            } else {
                top_down.push(note_index);
            }
        }
    } else {
        // `getNoteListForDots` with voices (`chordlayout.cpp:2856-2888`):
        // scan the four voices of the staff in track order.
        for voice in 0..4u32 {
            let Some(chord) = chords.iter().find(|chord| chord.voice == voice) else {
                continue;
            };
            // `startFromTop = !((voice & 1) && !up) && staffMove != -1`; only
            // chords drawn on this staff are in `chords`, so `staffMove == 0`.
            let start_from_top = !((chord.voice & 1 != 0) && !chord.up);
            for &note_index in &chord.notes {
                let note = &notes[note_index];
                if note.line & 1 != 0 {
                    anchored_dots.push(note.line);
                } else if start_from_top {
                    top_down.push(note_index);
                } else {
                    bottom_up.push(note_index);
                }
            }
        }
    }
    top_down.sort_by_key(|&index| notes[index].line);
    bottom_up.sort_by_key(|&index| Reverse(notes[index].line));

    // `placeDots` walks the complete `notes` list (`chordlayout.cpp:2490`).
    for &note_index in &order {
        let on_line = notes[note_index].line & 1 == 0;
        if on_line {
            let mut already_added: BTreeMap<i32, usize> = BTreeMap::new();
            let mut finished = false;
            for &other_index in &bottom_up {
                // Invisible dots must not affect visible dots, but still get
                // laid out (`chordlayout.cpp:2495-2516`).
                if notes[other_index].visible != notes[note_index].visible {
                    continue;
                }
                let mut dot_move = if notes[other_index].direction == Direction::Up {
                    -1
                } else {
                    1
                };
                let other_dot_loc = notes[other_index].line + dot_move;
                let added = already_added.get(&other_dot_loc).copied();
                if added.is_none() && anchored_dots.contains(&other_dot_loc) {
                    dot_move = -dot_move;
                } else if let Some(existing) = added {
                    if existing != other_index {
                        dot_move = -dot_move;
                    }
                }
                if note_index == other_index {
                    notes[note_index].offset = dot_move;
                    finished = true;
                    anchored_dots.push(notes[note_index].line + dot_move);
                    // `alreadyAdded[loc] = note` replaces any existing entry
                    // (`chordlayout.cpp:2513`).
                    already_added.insert(notes[other_index].line + dot_move, other_index);
                    break;
                }
            }
            if !finished {
                already_added.clear();
                for &other_index in &top_down {
                    if notes[other_index].visible != notes[note_index].visible {
                        continue;
                    }
                    let mut dot_move = if notes[other_index].direction == Direction::Down {
                        1
                    } else {
                        -1
                    };
                    let other_dot_loc = notes[other_index].line + dot_move;
                    let added = already_added.get(&other_dot_loc).copied();
                    if added.is_none() && anchored_dots.contains(&other_dot_loc) {
                        dot_move = -dot_move;
                    } else if let Some(existing) = added {
                        if existing != other_index {
                            dot_move = -dot_move;
                        }
                    }
                    if note_index == other_index {
                        notes[note_index].offset = dot_move;
                        finished = true;
                        anchored_dots.push(notes[note_index].line + dot_move);
                        break;
                    }
                    if added.is_none() {
                        // `alreadyAdded[loc] = note` replaces the entry
                        // (`chordlayout.cpp:2539`).
                        already_added.insert(notes[other_index].line + dot_move, other_index);
                    }
                }
            }
            if !finished {
                // `IF_ASSERT_FAILED(finished)` (`chordlayout.cpp:2543-2547`).
                notes[note_index].offset = 0;
            }
        } else {
            // Space: the dot stays on the same space except for a unison
            // within one chord (`chordlayout.cpp:2548-2561`).
            let chord = &chords[notes[note_index].chord];
            let adjust_down = (notes[note_index].voice & 1 != 0) && !notes[note_index].chord_up;
            for &other_index in &chord.notes {
                if note_index == other_index {
                    notes[note_index].offset = 0;
                    break;
                }
                if notes[note_index].line == notes[other_index].line {
                    notes[note_index].offset = if adjust_down { 2 } else { -2 };
                    break;
                }
            }
        }
    }

    // Store the resulting `dotRelativeLine` on each note (`dom/note.cpp:2054-
    // 2105`: one half-space per unit, because `y = dotMove / 2 * spatium`).
    for note in &notes {
        if let Some(chord) = events[note.event].chord.as_mut() {
            if let Some(atom) = chord.notes.get_mut(note.note) {
                atom.dot_offset = note.offset;
            }
        }
    }
}

/// `Measure::hasVoices(staffIdx, stick, len, considerInvisible = true)`
/// (`dom/measure.cpp:2360-2419`): true when voices 2 to 4 (tracks
/// `staff * VOICES + 1 .. staff * VOICES + VOICES`) have a ChordRest
/// overlapping `[start, end)` in the measure. With `considerInvisible` true
/// every ChordRest counts (no stem/note visibility test).
fn measure_has_voices(
    score: &Score,
    measure: &Measure,
    staff_index: usize,
    start: i32,
    end: i32,
) -> bool {
    let measure_ticks = measure.len.ticks(1920) as i32;
    for segment in &measure.segments {
        if segment.kind != SegmentType::ChordRest {
            continue;
        }
        let segment_start = (segment.tick - measure.start_tick).ticks(1920) as i32;
        // `if (s->tick() >= etick) break;` (`measure.cpp:2379-2381`).
        if segment_start >= end {
            break;
        }
        for (track, item) in segment.iter_elements() {
            if track.staff().index() != staff_index || track.voice() == 0 {
                continue;
            }
            if let SegmentItem::ChordRest(cr) = item {
                let len = model_ticks(score, cr, measure_ticks);
                // `cr->endTick() <= stick` continues (`measure.cpp:2385`).
                if segment_start + len <= start {
                    continue;
                }
                return true;
            }
        }
    }
    false
}
