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
// this program. If not, see the LICENSE file at the root of this repository or
// <https://www.gnu.org/licenses/gpl-3.0.html>.

//! Style of the time signatures: the C and cut C signs.
//!
//! LilyPond's `TimeSignature` grob defaults to `(style . C)`
//! (`scm/define-grobs.scm`), which prints 4/4 as C and 2/2 as cut C, any other
//! fraction with numbers (`make-c-time-signature-markup`,
//! `scm/lily/time-signature-settings.scm`). `\numericTimeSignature` overrides
//! `Timing.TimeSignature.style` and `\defaultTimeSignature` reverts it
//! (`ly/property-init.ly`). `Timing` is an alias of `Score`
//! (`ly/engraver-init.ly`), so both act on every staff; a `Staff` override
//! shadows the inherited value for its staff only.

use scoretk_core::model::Fraction;
use scoretk_core::model::{Score, SegmentItem, SegmentType, TimeSigType};

/// The style changes of a score, in the order they were met.
#[derive(Default)]
pub(crate) struct TimeStyles {
    /// Moment, staff (`None` for the whole score) and `numbered` value
    /// (`None` when reverted).
    changes: Vec<(Fraction, Option<usize>, Option<bool>)>,
}

impl TimeStyles {
    pub(crate) fn record(&mut self, tick: Fraction, staff: Option<usize>, numbered: Option<bool>) {
        self.changes.push((tick, staff, numbered));
    }

    /// Value set in `scope` at `tick`, `None` if unset there.
    fn value(&self, tick: Fraction, scope: Option<usize>) -> Option<bool> {
        self.changes
            .iter()
            .filter(|(at, staff, _)| *at <= tick && *staff == scope)
            .fold(
                None,
                |current: Option<(Fraction, Option<bool>)>, change| match current {
                    Some((at, _)) if at > change.0 => current,
                    _ => Some((change.0, change.2)),
                },
            )
            .and_then(|(_, value)| value)
    }

    /// Sets the symbol of the time signatures already placed. An override
    /// written at the moment of a `\time`, even after it, applies to it.
    pub(crate) fn apply(&self, score: &mut Score) {
        for measure in &mut score.measures {
            for segment in &mut measure.segments {
                if segment.kind != SegmentType::TimeSig {
                    continue;
                }
                let tick = segment.tick;
                let symbols: Vec<_> = segment
                    .iter_elements()
                    .filter_map(|(track, item)| {
                        let SegmentItem::TimeSig(time) = item else {
                            return None;
                        };
                        let numbered = self
                            .value(tick, Some(track.staff().index()))
                            .or_else(|| self.value(tick, None))
                            .unwrap_or(false);
                        let kind = match (time.numerator, time.denominator) {
                            (4, 4) if !numbered => TimeSigType::FourFour,
                            (2, 2) if !numbered => TimeSigType::AllaBreve,
                            _ => return None,
                        };
                        let mut time = time.clone();
                        time.kind = kind;
                        Some((track, time))
                    })
                    .collect();
                for (track, time) in symbols {
                    segment.set_element(track, SegmentItem::TimeSig(time));
                }
            }
        }
    }
}
