// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/slurtielayout.cpp:3005-3125`
// (`SlurTieLayout::calculateDirection(Tie*)`) and `dom/utils.cpp:922-931`
// (`compareNotesPos`) of MuseScore Studio 4.7.4 (tag v4.7.4), Copyright (C)
// MuseScore Limited and others, modified (rewritten in Rust) in 2026.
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

//! Automatic side of a tie when the staff has no voices. The explicit `<up>`
//! and the multi-voice branch (`:3025-3029`) are applied by the caller.
//! Tablature staves (simple tab, `:3022-3023`, and `compareNotesPos` by
//! string) are not ported.

/// What the rule reads of one note of the start chord.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TieNote {
    /// Staff line, growing downwards.
    pub line: i32,
    pub pitch: u8,
    /// `Note::tieFor()`: an outgoing tie exists, visible or not.
    pub tie_for: bool,
}

/// `compareNotesPos` (`utils.cpp:922-931`): negative when `other` is above
/// `note`; notes on one line compare by pitch.
fn compare_notes_pos(note: TieNote, other: TieNote) -> i32 {
    if note.line != other.line {
        other.line - note.line
    } else {
        i32::from(note.pitch) - i32::from(other.pitch)
    }
}

/// True when the tie of `notes[primary]` curves upwards. `notes` holds every
/// note of the start chord, in ascending pitch order; `start_up` and `end_up`
/// are the stem directions of the two tied chords.
pub(crate) fn tie_up(notes: &[TieNote], primary: usize, start_up: bool, end_up: bool) -> bool {
    // Single note (`:3031-3039`): mixed stems always curve up.
    if notes.len() == 1 {
        return start_up != end_up || !start_up;
    }
    let note = notes[primary];
    // The only second or unison among the tied notes, designated by its
    // lower note (`:3045-3066`).
    let mut pivot = None;
    let mut multiple = false;
    for (i, &low) in notes.iter().enumerate() {
        if !low.tie_for {
            continue;
        }
        for (j, &high) in notes.iter().enumerate().skip(i + 1) {
            if !high.tie_for {
                continue;
            }
            let diff = compare_notes_pos(low, high);
            if !multiple && diff.abs() <= 1 {
                if pivot.is_some() {
                    multiple = true;
                    pivot = None;
                } else {
                    pivot = Some(if diff < 0 { i } else { j });
                }
            }
        }
    }
    match pivot {
        // Below the pivot ties curve down, above it up (`:3112-3119`).
        Some(pivot) => pivot != primary && compare_notes_pos(note, notes[pivot]) >= 0,
        // Count the notes and ties on each side (`:3068-3111`).
        None => {
            let (mut notes_above, mut notes_below) = (0, 0);
            let (mut ties_above, mut ties_below, mut unison_ties) = (0, 0, 0);
            for (i, &other) in notes.iter().enumerate() {
                if i == primary {
                    continue;
                }
                let diff = compare_notes_pos(note, other);
                let tied = i32::from(other.tie_for);
                if diff == 0 {
                    unison_ties += tied;
                } else if diff < 0 {
                    notes_above += 1;
                    ties_above += tied;
                } else {
                    notes_below += 1;
                    ties_below += tied;
                }
            }
            // The only tie of the chord follows the note counts.
            let (above, below) = if ties_above == 0 && ties_below == 0 && unison_ties == 0 {
                (notes_above, notes_below)
            } else {
                (ties_above, ties_below)
            };
            if above == below {
                !start_up
            } else {
                above < below
            }
        }
    }
}
