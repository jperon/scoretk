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
//
// Port of `engraving/rendering/score/horizontalspacing.cpp`
// (`HorizontalSpacing::durationStretchForMMRests`) of MuseScore Studio 4.7.4,
// modified (rewritten in Rust) in 2026.

//! The time signature a multi-measure rest is spaced with.

use scoretk_core::model::{Fraction, Measure, SegmentItem};

/// `measure->timesig()` of the last measure of `measures`: the written
/// signature in force, unreduced. `Measure::nominal_len` cannot serve, as a
/// [`Fraction`] turns 4/4 into 1/1 and the rest would count whole notes.
pub(crate) fn in_force(measures: &[Measure], nominal: Fraction) -> (i64, i64) {
    measures
        .iter()
        .rev()
        .flat_map(|measure| measure.segments.iter().rev())
        .flat_map(|segment| segment.iter_elements())
        .find_map(|(_, item)| match item {
            SegmentItem::TimeSig(time) => {
                Some((i64::from(time.numerator), i64::from(time.denominator)))
            }
            _ => None,
        })
        .unwrap_or((nominal.numerator(), nominal.denominator()))
}

#[cfg(test)]
mod tests {
    use scoretk_core::model::{Segment, SegmentType, TimeSig, Track};

    use super::*;

    #[test]
    fn four_four_is_not_reduced_to_one_whole() {
        let len = Fraction::new(4, 4);
        let mut first = Measure::new(0, Fraction::ZERO, len);
        let mut segment = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
        segment.set_element(Track::from_raw(0), SegmentItem::TimeSig(TimeSig::new(4, 4)));
        first.add_segment(segment);
        let second = Measure::new(1, len, len);
        assert_eq!(in_force(&[first, second.clone()], len), (4, 4));
        assert_eq!(in_force(&[second], len), (1, 1));
    }
}
