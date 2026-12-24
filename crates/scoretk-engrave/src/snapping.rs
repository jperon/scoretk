// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/alignmentlayout.cpp`
// (`alignItemsWithTheirSnappingChain`, `yOpticalCenter`), of
// `TLayout::layoutExpression` and `manageHairpinSnapping` (`tlayout.cpp`) and
// of `Expression::computeDynamicExpressionDistance` (`dom/expression.cpp`) of
// MuseScore Studio 4.7.4 (tag v4.7.4), Copyright (C) MuseScore Limited and
// others, modified (rewritten in Rust) in 2026.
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

//! Snapping chains: dynamics, expressions and hairpins of one staff and one
//! system that are linked to each other take a common height.

use alloc::vec;
use alloc::vec::Vec;
use core::ops::Range;

use scoretk_smufl::text_glyph;

use crate::display::{DisplayItem, DisplayList, Geometry};
use crate::hairpins::{Attached, DrawnHairpin, SnapBefore};
use crate::layout::staff_len;
use crate::style::SP;

/// Half the x-height of a dynamic, at scale 1 (`yOpticalCenter`).
const DYNAMIC_HALF_X_HEIGHT: f64 = 0.46;

/// `AlignmentLayout::yOpticalCenter` of the items just drawn for a dynamic or
/// an expression, whose alignment is the baseline; `None` when nothing was
/// drawn. Vertical lengths are unscaled: the staff pass scales them.
pub(crate) fn optical_centre(
    items: &[DisplayItem],
    dynamic: bool,
    dynamics_size: f64,
    expression_em: i32,
) -> Option<i32> {
    // The first line of a wrapped expression carries its baseline.
    let baseline = items
        .iter()
        .filter_map(|item| match item.geometry {
            Geometry::Glyph { y, .. } | Geometry::Text { y, .. } => Some(y),
            _ => None,
        })
        .min()?;
    let half = if dynamic {
        (DYNAMIC_HALF_X_HEIGHT * dynamics_size * f64::from(SP)) as i32
    } else {
        // `expressionFontStyle` is italic (`styledef.cpp:1132`).
        text_glyph(u16::from(b'x'), false, true).map_or(0, |glyph| {
            i32::from(glyph.bbox[3]) * expression_em / 1000 / 2
        })
    };
    Some(baseline - half)
}

/// Left and right edges of a run of items.
fn edges(out: &DisplayList, items: Range<usize>) -> Option<(i32, i32)> {
    out.items[items]
        .iter()
        .filter_map(|item| item.bbox(out))
        .fold(None, |edges, (x0, _, x1, _)| {
            Some(edges.map_or((x0, x1), |(l, r): (i32, i32)| (l.min(x0), r.max(x1))))
        })
}

/// Puts the expression drawn from `start` on right of `dynamic`, whatever its
/// own horizontal offset `offset_x`, which the caller adds afterwards.
pub(crate) fn place_beside(
    out: &mut DisplayList,
    start: usize,
    dynamic: &Attached,
    symbol_scale: f64,
    expression_font_size: f64,
    offset_x: i32,
    staff_mag: i32,
) {
    let (Some((left, _)), Some((_, right))) = (
        edges(out, start..out.items.len()),
        edges(out, dynamic.items.clone()),
    ) else {
        return;
    };
    let distance = if dynamic.forte { 0.2 } else { 0.5 };
    let scale = 0.5 * (symbol_scale + expression_font_size / 10.0);
    let padding = staff_len((distance * scale * f64::from(SP)) as i32, staff_mag);
    let dx = right + padding - (left + offset_x);
    for item in &mut out.items[start..] {
        item.translate(dx, 0);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum NodeKind {
    Dynamic,
    Expression,
    Hairpin,
}

/// One annotation or hairpin segment of a staff and its snapping links.
pub(crate) struct Node {
    pub kind: NodeKind,
    /// Measure ordinal and source segment; `None` for a hairpin.
    pub at: Option<(usize, u16)>,
    pub items: Range<usize>,
    /// y of the optical centre, before the staff magnification.
    pub centre: i32,
    pub above: bool,
    /// Moved vertically by hand.
    pub manual: bool,
    pub before: Option<usize>,
    pub after: Option<usize>,
}

/// `LayoutData::connectItemSnappedBefore`: one link per side, the last wins.
fn connect(nodes: &mut [Node], first: usize, second: usize) {
    if first == second || nodes[second].before == Some(first) || nodes[first].after == Some(second)
    {
        return;
    }
    nodes[second].before = Some(first);
    nodes[first].after = Some(second);
}

/// The nodes reached from `from` by its links (`scanConnectedItems`). All of
/// them are on the system being drawn.
pub(crate) fn chain(nodes: &[Node], from: usize) -> Vec<usize> {
    let mut found = vec![from];
    let links: [fn(&Node) -> Option<usize>; 2] = [|n| n.before, |n| n.after];
    for link in links {
        let mut at = from;
        while let Some(next) = link(&nodes[at]).filter(|next| !found.contains(next)) {
            found.push(next);
            at = next;
        }
    }
    found
}

/// `alignItemsWithTheirSnappingChain`: every chain goes to the height of its
/// member furthest from the staff. Returns the aligned nodes, which the
/// centring between staves reuses.
pub(crate) fn align(
    out: &mut DisplayList,
    texts: &[Attached],
    hairpins: &[DrawnHairpin],
) -> Vec<Node> {
    let mut nodes: Vec<Node> = texts
        .iter()
        .map(|text| Node {
            kind: if text.dynamic {
                NodeKind::Dynamic
            } else {
                NodeKind::Expression
            },
            at: Some(text.at),
            manual: text.manual,
            items: text.items.clone(),
            centre: text.centre,
            above: !text.below,
            before: None,
            after: None,
        })
        .chain(hairpins.iter().map(|hairpin| Node {
            kind: NodeKind::Hairpin,
            at: None,
            // The model carries no hairpin offset.
            manual: false,
            items: hairpin.items.clone(),
            centre: hairpin.centre,
            above: hairpin.above,
            before: None,
            after: None,
        }))
        .collect();
    // In MuseScore's layout order: expressions, then hairpins.
    for (index, text) in texts.iter().enumerate() {
        if let Some(dynamic) = text.snapped_to {
            connect(&mut nodes, dynamic, index);
        }
    }
    for (index, hairpin) in hairpins.iter().enumerate() {
        let index = texts.len() + index;
        let before = match hairpin.before {
            Some(SnapBefore::Text(text)) => Some(text),
            Some(SnapBefore::Hairpin(id)) => hairpins
                .iter()
                .position(|h| h.id == id)
                .map(|at| texts.len() + at),
            None => None,
        };
        if let Some(before) = before {
            connect(&mut nodes, before, index);
        }
        if let Some(after) = hairpin.after {
            connect(&mut nodes, index, after);
        }
    }
    let mut aligned = vec![false; nodes.len()];
    for from in 0..nodes.len() {
        if aligned[from] {
            continue;
        }
        let members = chain(&nodes, from);
        let target = members.iter().fold(nodes[from].centre, |outermost, &at| {
            if nodes[at].above {
                outermost.min(nodes[at].centre)
            } else {
                outermost.max(nodes[at].centre)
            }
        });
        for at in members {
            aligned[at] = true;
            let dy = target - nodes[at].centre;
            for item in &mut out.items[nodes[at].items.clone()] {
                item.translate_y(dy);
            }
            nodes[at].centre = target;
        }
    }
    nodes
}
