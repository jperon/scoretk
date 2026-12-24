// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage partiel de `src/engraving/rendering/score/tupletlayout.cpp`,
// `src/engraving/rendering/score/autoplace.cpp` et
// `src/engraving/rendering/score/tlayout.cpp` (`fillTupletShape`) de MuseScore
// Studio 4.7.4 (tag v4.7.4), Copyright (C) MuseScore Limited and others,
// modifié (réécrit en Rust) en 2026 : la forme d'un n-olet est une liste de
// rectangles et l'horizon une `Skyline` sans pointeurs d'objets.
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

//! Ordering, manual offsets and automatic placement of n-olets
//! (`TupletLayout::layoutTupletAndNestedTuplets`, `tupletlayout.cpp:94-109`;
//! `Autoplace::autoplaceMeasureElement`, `autoplace.cpp:128-202`).

use alloc::vec::Vec;

use scoretk_core::model::UserOffset;

use crate::atoms::Atom;
use crate::style::SP;

/// Orders the n-olet groups of a staff as
/// `TupletLayout::layoutTupletAndNestedTuplets` does (`tupletlayout.cpp:94-109`)
/// from `SystemLayout::layoutTuplets` (`systemlayout.cpp:1745-1759`): inner
/// n-olets first, recursively, and a parent after its nested tuplets.
pub(crate) fn order_groups(
    groups: Vec<(usize, Vec<usize>)>,
    events: &[(i32, &Atom)],
) -> Vec<(usize, Vec<usize>)> {
    // `Tuplet::elements()` walk in reverse order: siblings are visited last
    // first, the parent is laid out last (`tupletlayout.cpp:95-108`).
    let first_event = |id: usize| {
        groups
            .iter()
            .find(|(group, _)| *group == id)
            .and_then(|(_, members)| members.first().copied())
            .unwrap_or(usize::MAX)
    };
    let parent_of = |id: usize| -> Option<usize> {
        events.iter().find_map(|(_, event)| {
            let position = event.tuplets.iter().position(|tuplet| tuplet.id == id)?;
            let parent = event.tuplets.get(position + 1)?;
            // Every element of the chain carries the same parent link; the
            // first event is enough to read it.
            Some(parent.id)
        })
    };
    let mut children: Vec<Vec<usize>> = alloc::vec![Vec::new(); groups.len()];
    let mut tops: Vec<usize> = Vec::new();
    for (index, (id, _)) in groups.iter().enumerate() {
        let parent =
            parent_of(*id).and_then(|parent| groups.iter().position(|(group, _)| *group == parent));
        match parent {
            Some(parent) => children[parent].push(index),
            None => tops.push(index),
        }
    }
    let by_reverse_position = |indices: &mut Vec<usize>| {
        indices.sort_by(|&left, &right| {
            first_event(groups[right].0).cmp(&first_event(groups[left].0))
        });
    };
    by_reverse_position(&mut tops);
    for list in &mut children {
        by_reverse_position(list);
    }
    fn visit(index: usize, children: &[Vec<usize>], order: &mut Vec<usize>) {
        for &child in &children[index] {
            visit(child, children, order);
        }
        order.push(index);
    }
    let mut order = Vec::with_capacity(groups.len());
    for &top in &tops {
        visit(top, &children, &mut order);
    }
    let mut slots: Vec<Option<(usize, Vec<usize>)>> = groups.into_iter().map(Some).collect();
    order
        .into_iter()
        .filter_map(|index| slots[index].take())
        .collect()
}

/// Adds the user bracket offsets (`item->p1() += item->userP1();
/// item->p2() += item->userP2()`, `tupletlayout.cpp:533-534`), stored in
/// staff spaces (`TRead::read(Tuplet*)`, `read410/tread.cpp:1609-1612`).
pub(crate) fn apply_user_points(
    p1: &mut (i32, i32),
    p2: &mut (i32, i32),
    user_p1: UserOffset,
    user_p2: UserOffset,
) {
    let fixed = |value: f64| (value * f64::from(SP)).round() as i32;
    p1.0 += fixed(user_p1.x);
    p1.1 += fixed(user_p1.y);
    p2.0 += fixed(user_p2.x);
    p2.1 += fixed(user_p2.y);
}
