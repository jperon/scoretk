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
// this program. See <https://www.gnu.org/licenses/gpl-3.0.html>.

//! A lone measure wider than the printable width is squeezed to fit.
//!
//! `SystemLayout` calls `HorizontalSpacing::squeezeSystemToFit` whenever a
//! system is wider than its target (`systemlayout.cpp:414-417`). The first
//! loop reduces the duration stretch alone (`horizontalspacing.cpp:150-158`);
//! when that is exhausted, the second loop shrinks the chord/rest segments
//! themselves (`:160-182`). Without it, a one-measure system on a narrow page
//! kept its natural width and overflowed the page.

use scoretk_engrave::atoms::{Atom, AtomKind};
use scoretk_engrave::breaking::{compute, SystemPlan};
use scoretk_engrave::layout::{shared_measures, PageSpec};
use scoretk_engrave::MeasureAtom;

/// One measure whose grid is 2 sp wide: two chord spans of 1 sp each, the
/// second carrying a 1 sp incompressible demand, so `(minimum, stretch)` is
/// `(1024, 1024)`.
fn wide_measure() -> MeasureAtom {
    let chord = |segment| Atom {
        segment,
        kind: AtomKind::Chord,
        ..Default::default()
    };
    MeasureAtom {
        width: 2 * 1024,
        segment_bases: vec![0, 1024, 2 * 1024],
        segment_minima: vec![0, 1024],
        events: vec![chord(0), chord(1)],
        ..Default::default()
    }
}

/// Squeezed plan of a single-measure score: `(scale, grid end)`.
fn squeezed(atoms: &[MeasureAtom], printable: i32) -> (i32, i32) {
    let spec = PageSpec {
        printable_width: printable,
        ..PageSpec::default()
    };
    let systems = compute(atoms, &spec);
    assert_eq!(systems.len(), 1, "a lone measure is never split");
    let grid = &shared_measures(&[atoms.to_vec()], &systems[0])[0];
    (systems[0].scale, grid.xs.last().copied().unwrap_or(0))
}

/// One measure with a fixed 1 sp trailing span and two 1 sp chord spans whose
/// minima (and text floors) are 1 sp each.
fn text_measure(text: i32) -> MeasureAtom {
    let chord = |segment| Atom {
        segment,
        kind: AtomKind::Chord,
        ..Default::default()
    };
    MeasureAtom {
        width: 3 * 1024,
        segment_bases: vec![0, 1024, 2 * 1024, 3 * 1024],
        segment_minima: vec![1024, 1024, 0],
        segment_text_minima: vec![text, text, 0],
        events: vec![chord(0), chord(1)],
        ..Default::default()
    }
}

/// Squeezed plan of a single-measure score: `(system, grid end)`.
fn squeezed_system(atoms: &[MeasureAtom], printable: i32) -> (SystemPlan, i32) {
    let spec = PageSpec {
        printable_width: printable,
        ..PageSpec::default()
    };
    let systems = compute(atoms, &spec);
    assert_eq!(systems.len(), 1, "a lone measure is never split");
    let grid = &shared_measures(&[atoms.to_vec()], &systems[0])[0];
    (systems[0].clone(), grid.xs.last().copied().unwrap_or(0))
}

#[test]
fn text_floors_never_give_even_when_the_notes_have_no_room_left() {
    let atoms = [text_measure(1024)];
    // 1 sp available after the fixed span: the two 1 sp note minima shrink to
    // 0.5 sp each, but the text floors still ask for 2 sp. They are the
    // incompressible distance between two syllables or chord names
    // (`MeasureAtom::segment_text_minima`): crushing them would put the two
    // texts on top of each other and remove the hyphen. The system overflows
    // instead (`lyrics_spacing` guards the drawn result).
    let (system, end) = squeezed_system(&atoms, 2048);
    assert_eq!(system.scale, 0);
    assert_eq!(system.min_scale, 512);
    assert_eq!(system.text_scale, 1024);
    assert!(end > 2048, "the text floor cannot fit: grid {end}");
}

#[test]
fn text_floors_are_kept_while_they_fit() {
    let atoms = [text_measure(512)];
    // Same 1.5 sp available: the notes shrink to 0.75 sp each, enough for the
    // 0.5 sp text floors, which must stay intact.
    let (system, end) = squeezed_system(&atoms, 2560);
    assert!(end <= 2560, "grid {end} must fit the printable width");
    assert_eq!(system.min_scale, 768);
    assert_eq!(system.text_scale, 1024);
}

#[test]
fn text_wider_than_the_page_is_not_crushed() {
    let atoms = [text_measure(1024)];
    // 0.5 sp printable after the fixed span: the 2 sp text floor is wider
    // than the whole page, so no scale keeps it apart. Keep it intact rather
    // than crushing it for a fit it can never reach.
    let (system, end) = squeezed_system(&atoms, 1536);
    assert_eq!(system.text_scale, 1024);
    assert_eq!(system.min_scale, 256);
    assert!(end > 1536, "the text alone cannot fit: grid {end}");
}

#[test]
fn a_lone_measure_wider_than_the_page_is_squeezed_to_fit() {
    let atoms = [wide_measure()];
    // 1.5 sp printable: the spring absorbs the 0.5 sp overflow
    // ((1536 - 1024) * 1024 / 1024 = 512), the minima are intact.
    let (scale, end) = squeezed(&atoms, 1536);
    assert_eq!(scale, 512);
    assert!(end <= 1536, "grid {end} must fit the printable width");
    // 0.5 sp printable: no spring left, the minima shrink by the same factor
    // (512 * 1024 / 1024 = 512).
    let (scale, end) = squeezed(&atoms, 512);
    assert_eq!(scale, 0);
    assert!(end <= 512, "grid {end} must fit the printable width");
}
