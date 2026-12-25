// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// This program is free software: you can redistribute it and/or modify it
// under the terms of the GNU General Public License version 3 as published by
// the Free Software Foundation.
//
// You should have received a copy of the GNU General Public License along with
// this program. If not, see <https://www.gnu.org/licenses/gpl-3.0.html>.
//
// Portage de `src/engraving/dom/chord.cpp` (`Chord::intrinsicMag`), `stem.cpp`
// (`Stem::lineWidthMag`), `rendering/score/stemlayout.cpp` (`stemPosX`),
// `chordlayout.cpp` (`updateLedgerLines`), `tlayout.cpp`
// (`TLayout::layoutGraceNotesGroup`, `layoutStem`, `layoutLedgerLine`), `horizontalspacing.cpp`
// (`minHorizontalDistance`, `computePadding`, `computeNotePadding`,
// `computeKerning`) et `paddingtable.cpp` (MuseScore Studio 4.7.4), modifié
// (réécrit en Rust) en 2026.

//! Size of the grace notes and placement of those written before their main
//! note.
//!
//! The geometry is MuseScore's: a grace chord has the intrinsic magnitude
//! `graceNoteMag` 0.7, which applies to its heads, accidentals, ledger lines
//! (length and thickness), dots, stem thickness and hook. Stem slashes,
//! beams, dots and cross-beam corrections are not part of the shapes.

use alloc::vec::Vec;

use scoretk_smufl::{glyph, glyph_index, units_to_fixed};

use scoretk_core::model::StyleSettings;

use crate::atoms::{flag_name, has_stem, rest_name, Atom, AtomKind, ChordAtom};
use crate::display::{DisplayItem, DisplayList, ItemKind};
use crate::strokes::Strokes;
use crate::style::{ACCIDENTAL_DISTANCE, SP};

/// `graceNoteMag`, in 1/1024 (`styledef.cpp:474`).
pub(crate) const GRACE_MAG: i32 = 717;
/// `graceToMainNoteDist` 0.45 sp (`styledef.cpp:475`).
const GRACE_TO_MAIN: i32 = 461;
/// `graceToGraceNoteDist` 0.3 sp (`styledef.cpp:476`).
const GRACE_TO_GRACE: i32 = 307;
/// `barAccidentalDistance` 0.65 sp (`styledef.cpp:227`).
const BAR_ACCIDENTAL: i32 = 666;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    Head,
    Stem,
    Hook,
    Accidental,
    Ledger,
    Rest,
    StemSlash,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Shape {
    pub(crate) kind: Kind,
    voice: u32,
    grace: bool,
    /// Beam group of the chord, when beamed (`computeStemSlashKerningType`,
    /// `horizontalspacing.cpp:1767-1790`).
    beam_group: Option<usize>,
    pub(crate) left: i32,
    pub(crate) right: i32,
    pub(crate) top: i32,
    pub(crate) bottom: i32,
}

impl Shape {
    pub(crate) fn mag(&self) -> i32 {
        if self.grace {
            GRACE_MAG
        } else {
            1024
        }
    }
}

/// The before-grace group of one voice, seen from its segment.
pub(crate) struct GraceExtent {
    pub voice: u32,
    /// Distance from the segment x to the leftmost grace ink.
    pub extent: i32,
    /// The leftmost element is an accidental.
    accidental: bool,
    /// Note lines of the group, for the kerning between voices.
    pub lines: Vec<i32>,
}

impl GraceExtent {
    /// `BAR_LINE → NOTE|ACCIDENTAL` scaled by the mean magnitude
    /// (`computePadding`).
    pub fn bar_padding(&self, bar_note_distance: i32) -> i32 {
        let base = if self.accidental {
            BAR_ACCIDENTAL
        } else {
            bar_note_distance
        };
        scaled(base, (1024 + GRACE_MAG) / 2)
    }

    /// Padding between the previous chord or rest and the group.
    pub fn previous_padding(&self, previous_rest: bool) -> i32 {
        let mag = (1024 + GRACE_MAG) / 2;
        match (previous_rest, self.accidental) {
            // `NOTE → NOTE`, raised to `graceToMainNoteDist`.
            (false, false) => GRACE_TO_MAIN,
            (false, true) => scaled(358, mag),
            // `REST → NOTE` 0.5 sp, `REST → ACCIDENTAL` 0.45 sp.
            (true, false) => scaled(512, mag),
            (true, true) => scaled(461, mag),
        }
    }
}

pub(crate) fn scaled(value: i32, mag: i32) -> i32 {
    value * mag / 1024
}

/// `Chord::intrinsicMag` (`chord.cpp:2053-2067`), grace part: the factor a
/// chord applies on top of its staff's magnitude.
pub(crate) fn intrinsic_mag(chord: &ChordAtom) -> i32 {
    if chord.grace {
        GRACE_MAG
    } else {
        1024
    }
}

/// Left edge of the stem of a chord at `x`, whose head is `head_w` wide at
/// full size: the stem lies inside the head's width
/// (`StemLayout::stemPosX`, `TLayout::layoutStem`).
pub(crate) fn stem_left(x: i32, head_w: i32, up: bool, mag: i32, strokes: Strokes) -> i32 {
    if up {
        x + scaled(head_w, mag) - scaled(strokes.stem_width, mag)
    } else {
        x
    }
}

/// Even lines, from the note towards the staff, of the ledger lines of a note.
pub(crate) fn ledger_lines(line: i32) -> impl Iterator<Item = i32> {
    let (mut next, step) = if line < 0 {
        ((line + 1) & !1, 2)
    } else {
        (line & !1, -2)
    };
    core::iter::from_fn(move || {
        let ledger = next;
        next += step;
        (!(0..=8).contains(&ledger)).then_some(ledger)
    })
}

/// A notehead outline of intrinsic magnitude `mag`.
pub(crate) fn push_path(
    out: &mut DisplayList,
    kind: ItemKind,
    name: &str,
    x: i32,
    y: i32,
    mag: i32,
) {
    if let Some(index) = glyph_index(name) {
        out.push(DisplayItem::path_mag(kind, index, x, y, mag));
    }
}

/// A glyph of intrinsic magnitude `mag`.
pub(crate) fn push_glyph(
    out: &mut DisplayList,
    kind: ItemKind,
    name: &str,
    x: i32,
    y: i32,
    mag: i32,
) {
    if let Some(index) = glyph_index(name) {
        out.push(DisplayItem::glyph_mag(kind, index, x, y, mag));
    }
}

/// SMuFL bounding box of a glyph at `mag`: `(left, right, top, bottom)`
/// around its origin, y downwards.
fn bbox(name: &str, mag: i32) -> (i32, i32, i32, i32) {
    glyph(name).map_or((0, scaled(SP, mag), 0, 0), |g| {
        let at = |v| scaled(units_to_fixed(v), mag);
        (at(g.bbox[0]), at(g.bbox[2]), -at(g.bbox[3]), -at(g.bbox[1]))
    })
}

/// Bounding box of an accidental, brackets and parentheses included, at
/// `mag`: `(left, right, top, bottom)` around its origin, y downwards.
fn accidental_bbox(
    name: &'static str,
    bracket: crate::accidental_glyph::AccidentalBracket,
    bracket_padding: i32,
    mag: i32,
) -> (i32, i32, i32, i32) {
    let layout = crate::accidental_glyph::layout(name, bracket, bracket_padding);
    let rect = layout.bbox.scaled(mag);
    (rect.left, rect.right, rect.top, rect.bottom)
}

/// Shapes of a chord whose origin is at `x`, staff top line at y = 0.
#[allow(clippy::too_many_arguments)] // chord shape: geometry, hook, slash and style
pub(crate) fn chord_shapes(
    chord: &ChordAtom,
    voice: u32,
    x: i32,
    mag: i32,
    hook: bool,
    bracket_padding: i32,
    beam_group: Option<usize>,
    slash: Option<&crate::stem_slash::Style>,
    strokes: Strokes,
    out: &mut Vec<Shape>,
) {
    let grace = chord.grace;
    let mut push = |kind, left, right, top, bottom| {
        out.push(Shape {
            kind,
            voice,
            grace,
            beam_group,
            left,
            right,
            top,
            bottom,
        });
    };
    let head_units = chord
        .notes
        .first()
        .and_then(|note| glyph(note.head))
        .map_or(SP, |g| units_to_fixed(g.bbox[2]));
    // `layoutChords2`, on the side `place_chord` draws it.
    let shifts = crate::seconds::head_shifts(&chord.notes, chord.stem_up, mag, strokes);
    for (note, shift) in chord.notes.iter().zip(shifts) {
        let (left, right, top, bottom) = bbox(note.head, mag);
        let head_x = x + shift;
        let y = note.line * SP / 2;
        push(
            Kind::Head,
            head_x + left,
            head_x + right,
            y + top,
            y + bottom,
        );
        if let Some(name) = note.accidental {
            let (left, right, top, bottom) =
                accidental_bbox(name, note.accidental_bracket, bracket_padding, mag);
            let origin = note.accidental_x.map_or_else(
                || head_x - scaled(ACCIDENTAL_DISTANCE, mag) - (right - left),
                |offset| x + offset,
            );
            push(
                Kind::Accidental,
                origin + left,
                origin + right,
                y + top,
                y + bottom,
            );
        }
        let extension = scaled(strokes.ledger_extension, mag);
        let thickness = scaled(strokes.ledger_width, mag);
        for ledger in ledger_lines(note.line) {
            let y = ledger * SP / 2 - thickness / 2;
            push(
                Kind::Ledger,
                head_x - extension,
                head_x + right - left + extension,
                y,
                y + thickness,
            );
        }
    }
    if !has_stem(chord.duration) || chord.notes.is_empty() {
        return;
    }
    let low = chord.notes.iter().map(|n| n.line).max().unwrap_or(4) * SP / 2;
    let high = chord.notes.iter().map(|n| n.line).min().unwrap_or(4) * SP / 2;
    let stem_w = scaled(strokes.stem_width, mag);
    let stem_x = stem_left(x, head_units, chord.stem_up, mag, strokes);
    // A grace stem atom already carries its reduced length.
    let tip = if chord.stem_up {
        low - chord.stem_len
    } else {
        high + chord.stem_len
    };
    let (top, bottom) = if chord.stem_up {
        (tip, low)
    } else {
        (high, tip)
    };
    push(Kind::Stem, stem_x, stem_x + stem_w, top, bottom);
    if let Some(name) = flag_name(chord.duration, chord.stem_up).filter(|_| hook) {
        let (left, right, top, bottom) = bbox(name, mag);
        push(
            Kind::Hook,
            stem_x + left,
            stem_x + right,
            tip + top,
            tip + bottom,
        );
    }
    if let Some(slash_style) = slash {
        let flag = hook
            .then(|| flag_name(chord.duration, chord.stem_up))
            .flatten()
            .map(|name| (name, stem_x, tip));
        let line = crate::stem_slash::line(
            &crate::stem_slash::Input {
                up: chord.stem_up,
                own_mag: mag,
                staff_mag: 1024,
                stem_x,
                stem_width: strokes.stem_width,
                stem_top: top,
                stem_bottom: bottom,
                flag,
                beamed: beam_group.is_some(),
                // Horizontal beam: the page pass knows the slant after the
                // atoms; grace spacing keeps the zero-angle shape.
                beam_axis: None,
            },
            slash_style,
        );
        let w = line.width;
        let left = line.start.0.min(line.end.0);
        let right = line.start.0.max(line.end.0);
        let top = line.start.1.min(line.end.1);
        let bottom = line.start.1.max(line.end.1);
        // `tlayout.cpp:5281-5283`: `adjusted(-w/2, -w/2, w, w)`.
        push(
            Kind::StemSlash,
            left - w / 2,
            right + w,
            top - w / 2,
            bottom + w,
        );
    }
}

/// `computePadding` for `a` on the left of `b`.
fn padding(a: &Shape, b: &Shape) -> i32 {
    use Kind::{Accidental, Head, Hook, Ledger, Rest, Stem, StemSlash};
    // `graceToGraceNoteDist` / `graceToMainNoteDist` are applied after the
    // magnitude (`computeNotePadding`).
    if a.kind == Head && matches!(b.kind, Head | Rest) {
        return if b.grace {
            GRACE_TO_GRACE
        } else {
            GRACE_TO_MAIN
        };
    }
    // In 1/1024 sp: 102 = 0.1 (the table default), 358 = 0.35.
    let base = match (a.kind, b.kind) {
        (Stem, Stem) => 870,
        (Stem, Rest) => 512,
        (Accidental, Head | Stem) => 256,
        (Accidental, Ledger) => 184,
        (_, Hook) | (Accidental, _) => 102,
        (Hook, Ledger) => 256,
        (Ledger, Accidental | Ledger) => 256,
        // `paddingtable.cpp` leaves STEM_SLASH at the default 0.1 sp.
        (_, StemSlash) | (StemSlash, _) => 102,
        _ => 358,
    };
    scaled(base, (a.mag() + b.mag()) / 2)
}

/// `minHorizontalDistance(left, right)`: how far right of `left`'s origin the
/// origin of `right` must be. `None` when nothing faces anything.
fn distance(left: &[Shape], right: &[Shape]) -> Option<i32> {
    let mut result = None;
    for b in right {
        for a in left {
            // `HorizontalSpacing::computeStemSlashKerningType`
            // (`horizontalspacing.cpp:1767-1790`): the slash may collide
            // with items of the same grace beam group.
            if a.kind == Kind::StemSlash && a.beam_group.is_some() && a.beam_group == b.beam_group {
                continue;
            }
            let clearance = if b.kind == Kind::Accidental {
                SP / 10
            } else {
                SP / 5
            };
            let limited = |k| matches!(k, Kind::Head | Kind::Stem | Kind::Rest);
            let non_kerning = a.voice == b.voice && limited(a.kind) && limited(b.kind);
            let intersects = a.bottom + clearance > b.top && b.bottom + clearance > a.top;
            if non_kerning || intersects {
                let d = a.right - b.left + padding(a, b);
                result = Some(result.map_or(d, |r: i32| r.max(d)));
            }
        }
    }
    result
}

fn is_before_grace(event: &Atom) -> bool {
    event.grace && event.id.grace.is_some_and(|grace| grace.before)
}

/// Moves the before-grace events of one segment to the left of its main
/// chords and rests, whose segment x is `x`. `beamed` tells whether the main
/// chord of a voice is beamed, hence has no hook.
pub(crate) fn place(
    events: &mut [Atom],
    x: i32,
    bracket_padding: i32,
    style: &StyleSettings,
    strokes: Strokes,
    beamed: impl Fn(u32) -> bool,
) -> Vec<GraceExtent> {
    let mut extents = Vec::new();
    let slash_style = crate::stem_slash::Style::from_settings(style);
    if !events.iter().any(is_before_grace) {
        return extents;
    }
    // The staff shape of the segment: every voice's main chord or rest.
    let mut staff = Vec::new();
    for event in events.iter().filter(|event| !event.grace) {
        match (&event.kind, &event.chord) {
            (AtomKind::Chord, Some(chord)) => chord_shapes(
                chord,
                event.voice,
                event.x - x,
                1024,
                !beamed(event.voice),
                bracket_padding,
                None,
                None,
                strokes,
                &mut staff,
            ),
            (
                &AtomKind::Rest {
                    duration,
                    measure: false,
                    ..
                },
                _,
            ) => {
                let (left, right, top, bottom) = bbox(rest_name(duration), 1024);
                staff.push(Shape {
                    kind: Kind::Rest,
                    voice: event.voice,
                    grace: false,
                    beam_group: None,
                    left,
                    right,
                    top: 2 * SP + top,
                    bottom: 2 * SP + bottom,
                });
            }
            _ => {}
        }
    }
    let mut voices: Vec<u32> = events
        .iter()
        .filter(|event| is_before_grace(event))
        .map(|event| event.voice)
        .collect();
    voices.dedup();
    for voice in voices {
        let indices: Vec<usize> = (0..events.len())
            .filter(|&i| events[i].voice == voice && is_before_grace(&events[i]))
            .collect();
        let mut group: Vec<Shape> = Vec::new();
        let mut offsets = alloc::vec![0; indices.len()];
        let mut lines = Vec::new();
        // A beamed grace note has no hook, hence needs no room for one.
        let runs = crate::grace_beams::runs(&indices, |index| events[index].beams);
        let beamed: Vec<usize> = runs.iter().flatten().copied().collect();
        for (slot, &index) in indices.iter().enumerate().rev() {
            let Some(chord) = &events[index].chord else {
                continue;
            };
            lines.extend(chord.notes.iter().map(|note| note.line));
            let mut shapes = Vec::new();
            let hook = !beamed.contains(&index);
            let beam_group = runs.iter().position(|run| run.contains(&index));
            let first_of_beam = runs.iter().any(|run| run.first() == Some(&index));
            let draw_slash = chord.slash && (beam_group.is_none() || first_of_beam);
            chord_shapes(
                chord,
                voice,
                0,
                GRACE_MAG,
                hook,
                bracket_padding,
                beam_group,
                draw_slash.then_some(&slash_style),
                strokes,
                &mut shapes,
            );
            let offset = -distance(&shapes, &group).unwrap_or(0).max(0);
            offsets[slot] = offset;
            group.extend(shapes.into_iter().map(|mut shape| {
                shape.left += offset;
                shape.right += offset;
                shape
            }));
        }
        // `item->back()`, the grace note next to the main one.
        let last_head = indices
            .last()
            .and_then(|&i| events[i].chord.as_ref())
            .and_then(|chord| chord.notes.first())
            .map_or(0, |note| {
                let (left, right, ..) = bbox(note.head, GRACE_MAG);
                right - left
            });
        // Safety net of `layoutGraceNotesGroup`.
        let origin = -distance(&group, &staff)
            .unwrap_or(0)
            .max(GRACE_TO_MAIN + last_head / 2);
        for (slot, &index) in indices.iter().enumerate() {
            events[index].x = x + origin + offsets[slot];
        }
        if let Some(leftmost) = group.iter().min_by_key(|shape| shape.left) {
            extents.push(GraceExtent {
                voice,
                extent: -(origin + leftmost.left),
                accidental: leftmost.kind == Kind::Accidental,
                lines,
            });
        }
    }
    extents
}
