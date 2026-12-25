// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `src/engraving/rendering/score/slurtielayout.cpp`
// (`SlurTieLayout::fillShape`, :3206-3231) et `src/engraving/dom/slurtie.h`
// (`CubicBezier::pointAtPercent`, :63-82) de MuseScore Studio 4.7.4 (tag
// v4.7.4), Copyright (C) MuseScore Limited and others, modifié (réécrit en
// Rust) en 2026.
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

//! The shape a slur or a tie occupies in a skyline: a chain of small boxes
//! along its curve.

use crate::curves::isqrt;
use crate::display::CurvePath;
use crate::style::SP;

/// Fraction bits of the curve parameter.
const Q: u32 = 30;
const ONE: i64 = 1 << Q;
/// π/2 in Q30.
const HALF_PI: i64 = 1_686_629_713;
/// Extra fraction bits of the coordinates while they are interpolated.
const SUB: u32 = 8;

/// `sin²(π/2 · step / steps)` in Q30, the parameter of the `step`th point
/// (`slurtielayout.cpp:3218`). The sine is its Taylor series up to `x⁹`, off
/// by less than 4·10⁻⁶ on `[0, π/2]`, as the crate has no `libm`.
fn percent(step: i64, steps: i64) -> i64 {
    let x = HALF_PI * step / steps;
    let square = (x * x) >> Q;
    let mut term = x;
    let mut sine = x;
    for divisor in [6, 20, 42, 72] {
        term = -((term * square) >> Q) / divisor;
        sine += term;
    }
    ((sine * sine) >> Q).min(ONE)
}

/// The boxes `(left, top, right, bottom)` of one curve, in its coordinates.
///
/// MuseScore follows the curve through the two Bézier grips, which carry no
/// thickness: the thickness is subtracted from them for one edge of the path
/// and added for the other (`slurtielayout.cpp:2699-2701, 2853-2855`). The
/// curve used here is therefore the mean of our two edges, and the distance
/// between their controls is `2 · midThickness` (`:3211`), the minimal height
/// of a box in the middle of the curve.
pub(crate) fn boxes(path: CurvePath) -> impl Iterator<Item = (i32, i32, i32, i32)> {
    let wide = |value: i32| i64::from(value) << SUB;
    let point = move |p: (i32, i32)| (wide(p.0), wide(p.1));
    let mean = move |a: (i32, i32), b: (i32, i32)| {
        ((wide(a.0) + wide(b.0)) / 2, (wide(a.1) + wide(b.1)) / 2)
    };
    let start = point(path.start);
    let c1 = mean(path.c1, path.back1);
    let c2 = mean(path.c2, path.back2);
    let end = point(path.end);

    let length = |a: (i32, i32), b: (i32, i32)| {
        let (dx, dy) = (i64::from(b.0 - a.0), i64::from(b.1 - a.1));
        isqrt((dx * dx + dy * dy) as u64) as i64
    };
    let thickness = length(path.c1, path.back1);
    // `round(5 · length in sp)`, bounded to [20, 50] (`:3212-3214`); the
    // length is that of the chord (`:2658, :2861`).
    let chord = length(path.start, path.end);
    let sp = i64::from(SP);
    let steps = ((5 * chord + sp / 2) / sp).clamp(20, 50);

    let mut previous = path.start;
    (1..=steps).map(move |step| {
        let t = percent(step, steps);
        // `CubicBezier::pointAtPercent`: repeated interpolation.
        let lerp = |a: (i64, i64), b: (i64, i64)| {
            (
                a.0 + (((b.0 - a.0) * t) >> Q),
                a.1 + (((b.1 - a.1) * t) >> Q),
            )
        };
        let (a, b, c) = (lerp(start, c1), lerp(c1, c2), lerp(c2, end));
        let on_curve = lerp(lerp(a, b), lerp(b, c));
        let round = |value: i64| ((value + (1 << (SUB - 1))) >> SUB) as i32;
        let next = (round(on_curve.0), round(on_curve.1));

        let (left, right) = (previous.0.min(next.0), previous.0.max(next.0));
        let (mut top, mut bottom) = (previous.1.min(next.1), previous.1.max(next.1));
        previous = next;
        // `(1 - 2·|0.5 - percent|) · 2·midThickness` (`:3221-3225`).
        let needed = ((thickness * (ONE - (ONE - 2 * t).abs())) >> Q) as i32;
        if bottom - top < needed {
            let adjust = needed - (bottom - top);
            top -= adjust / 2;
            bottom += adjust - adjust / 2;
        }
        (left, top, right, bottom)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::display::{DisplayItem, DisplayList, ItemKind};
    use crate::layout::{skyline_from_items, PageSpec};
    use crate::skyline::Skyline;

    /// A slur below the staff from x = 0 to 10 sp, its controls `depth` under
    /// the ends, with a thickness vector of 164 units between the edges.
    fn slur(depth: i32) -> CurvePath {
        let y = 6 * SP;
        CurvePath {
            start: (0, y),
            end: (10 * SP, y),
            c1: (10 * SP / 4, y + depth - 82),
            c2: (30 * SP / 4, y + depth - 82),
            back1: (10 * SP / 4, y + depth + 82),
            back2: (30 * SP / 4, y + depth + 82),
            stroke: 0,
        }
    }

    fn skyline(path: CurvePath) -> Skyline {
        let spec = PageSpec::default();
        let mut list = DisplayList::new(0);
        list.push(DisplayItem::curve(ItemKind::Slur, path));
        skyline_from_items(&list.items, &list, 0, &spec, true)
    }

    #[test]
    fn a_deep_slur_pushes_with_its_curve_not_its_controls() {
        let path = slur(4 * SP);
        let below = skyline(path);
        let lowest = below.south().max_at(4 * SP, 6 * SP, 0).unwrap();
        // The middle of the curve is at 3/4 of the control depth.
        let apex = 6 * SP + 3 * SP;
        assert!((lowest - apex).abs() <= 90, "{lowest}");
        assert!(path.bbox().3 - lowest > SP / 2);
        // Near an end the curve is much higher still.
        let near_end = below.south().max_at(0, SP / 4, 0).unwrap();
        assert!(near_end < 8 * SP, "{near_end}");
    }

    #[test]
    fn a_flat_slur_keeps_its_thickness() {
        let boxes: alloc::vec::Vec<_> = boxes(slur(0)).collect();
        assert_eq!(boxes.len(), 50);
        let tallest = boxes.iter().map(|b| b.3 - b.1).max().unwrap();
        assert!((160..=164).contains(&tallest), "{tallest}");
        assert_eq!(boxes[0].0, 0);
        assert_eq!(boxes[49].2, 10 * SP);
        assert!(boxes.windows(2).all(|pair| pair[0].2 == pair[1].0));
    }

    #[test]
    fn a_sign_beside_the_slur_is_not_pushed() {
        let below = skyline(slur(4 * SP));
        assert_eq!(below.south().max_at(11 * SP, 12 * SP, 0), None);
    }

    #[test]
    fn the_parameter_is_the_squared_sine() {
        assert_eq!(percent(0, 20), 0);
        assert!((percent(10, 20) - ONE / 2).abs() < 8000);
        assert!((percent(20, 20) - ONE).abs() < 8000);
    }
}
