// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/systemlayout.cpp:2477-2598`
// (`SystemLayout::layoutSystem`) and `:2748-2805` (`layoutInstrumentNames`)
// of MuseScore Studio 4.7.4 (tag v4.7.4), Copyright (C) MuseScore Limited and
// others, modified (rewritten in Rust) in 2026: the `Staff`/`System` graph is
// replaced by plain per-staff numbers, copied once when the engraver is built.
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

//! Visible staves of the main score, with the geometry shared by a system.

use alloc::string::String;
use alloc::vec::Vec;

use scoretk_core::model::{Score, StaffBracket, StaffId};

use crate::layout::PageSpec;
use crate::options::EngraveOptions;
use crate::style::STAFF_HEIGHT;

/// A staff that MuseScore engraves: hidden staves, hidden parts and excerpts
/// are not part of a `System` (`systemlayout.cpp:2477-2485`,
/// `pagelayout.cpp:661`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaffInfo {
    /// Index in `score.staves`: the track of every segment element is
    /// `index * VOICES + voice` (`ids.rs`, `Track::new`).
    pub index: usize,
    /// Number of staff lines from the model (`Staff::lines`, MusicXML
    /// `<staff-lines>`, MEI `@lines`). Zero means a text-only carrier such as
    /// a LilyPond `ChordNames` grid: it keeps the horizontal grid but draws
    /// no lines, clef, key, time signature or bar lines.
    pub lines: u8,
    /// Index in `score.parts`, used for `akkoladeDistance` and instrument
    /// names (`systemlayout.cpp:2523-2530`, `:2748`).
    pub part: usize,
    /// Name on the first system.
    pub long_name: String,
    /// Name on the following systems.
    pub short_name: String,
    /// Names in force at the start of each measure where they change
    /// (`measure index`, long name, short name). Empty for a part without
    /// instrument changes, which keeps `long_name`/`short_name`.
    pub instrument_names: Vec<(usize, String, String)>,
    /// Brackets starting on this staff, with their span in staves.
    pub brackets: Vec<StaffBracket>,
    /// `Staff::barLineSpan()`: the bar line is shared with the next staff of
    /// the part (`part.rs`, `staff.h`).
    pub bar_line_span: bool,
    /// `Staff::shouldMergeMatchingRests()` (`<mergeMatchingRests>`), used by
    /// `RestLayout::computeVoiceOffset` (`restlayout.cpp:724-753`).
    pub merge_matching_rests: bool,
    /// `Staff::staffMag(stt)` in 1/1024 (`staff.cpp:991-1004`): the small-staff
    /// style magnitude times the user magnitude, or a runtime part override.
    pub mag: i32,
}

impl StaffInfo {
    pub fn from_score(score: &Score) -> Vec<Self> {
        Self::from_score_with_options(score, &EngraveOptions::default())
    }

    /// Same traversal, with runtime part-size and visibility overrides.
    /// // Port of `Staff::staffMag` (`staff.cpp:991-1004`): `(isSmall ?
    /// smallStaffMag : 1) * userMag`, read from `Staff::user_mag_percent` by
    /// the 3.x/4.x and MEI readers; a `part_mag_percent` entry replaces
    /// `userMag`. `Part::setShow(false)` is the model's `Part::visible`; an
    /// `exclude_parts` entry applies the same filter to a runtime layout
    /// (`Score::staff_shown`, port of `staff.cpp:1420-1423`). Excluded staves
    /// never enter a `System`, hence they reserve no height, bracket or
    /// instrument-name width (`systemlayout.cpp:2477-2485`).
    pub fn from_score_with_options(score: &Score, options: &EngraveOptions) -> Vec<Self> {
        let small_mag = score.engraving.style.small_staff_mag;
        (0..score.staves.len())
            .filter(|&index| {
                let staff = &score.staves[index];
                score.staff_shown(StaffId::from_raw(index as u32))
                    && options.part_shown(staff.part.index())
            })
            .map(|index| {
                let staff = &score.staves[index];
                let part = &score.parts[staff.part.index()];
                // `RichText` line breaks: `.mscx` stores them as `<br/>`,
                // MusicXML as a plain `\n` in the text. `TextBase::createBlocks`
                // turns both into one text block per line.
                let clean = |name: &str| name.replace("<br/>", "\n").replace("<br>", "\n");
                let percent = options
                    .part_mag(staff.part.index())
                    .unwrap_or(staff.user_mag_percent);
                let mag = EngraveOptions::mag_fixed(percent);
                let mag = if staff.small {
                    (mag as f64 * small_mag) as i32
                } else {
                    mag
                };
                Self {
                    index,
                    lines: staff.lines,
                    part: staff.part.index(),
                    long_name: clean(&part.long_name),
                    short_name: clean(&part.short_name),
                    instrument_names: crate::instrument_change::name_changes(score, part),
                    brackets: staff.brackets.clone(),
                    bar_line_span: staff.bar_line_span,
                    merge_matching_rests: staff.merge_matching_rests,
                    mag: mag.max(1),
                }
            })
            .collect()
    }

    /// Height of this staff in fixed score-staff spaces (`staffMag` scales
    /// its spatium, `staff.cpp:977-985`).
    pub fn height(&self) -> i32 {
        STAFF_HEIGHT * self.mag / 1024
    }

    /// Long or short name in force at the start of `measure` (`measure`
    /// ordinal in `Score::measures`).
    pub fn name_at(&self, measure: usize, long: bool) -> &str {
        if self.instrument_names.is_empty() {
            return if long {
                &self.long_name
            } else {
                &self.short_name
            };
        }
        self.instrument_names
            .iter()
            .rev()
            .find(|(index, _, _)| *index <= measure)
            .map_or(
                if long {
                    self.long_name.as_str()
                } else {
                    self.short_name.as_str()
                },
                |(_, long_name, short_name)| {
                    if long {
                        long_name.as_str()
                    } else {
                        short_name.as_str()
                    }
                },
            )
    }

    /// `true` if a bracket or brace starting on this staff covers `span`
    /// staves of the system.
    pub fn bracket_span(&self) -> Option<(i8, usize)> {
        self.brackets
            .iter()
            .find(|bracket| bracket.visible)
            .map(|bracket| (bracket.kind, bracket.span))
    }
}

/// Vertical geometry of one system: the top-line y of each staff relative to
/// the first staff's top line, and the total height to the last bottom line.
///
/// // Port of `SystemLayout::layoutSystem` (`systemlayout.cpp:2488-2582`):
/// `dist = staffHeight + akkoladeDistance * mag` when the next visible staff
/// belongs to the same part, `staffHeight + staffDistance` otherwise. The
/// skyline and spacer corrections are not yet ported (P4); `userDist` is.
pub fn system_geometry(staffs: &[StaffInfo], spec: &PageSpec) -> (Vec<i32>, i32) {
    let indices: Vec<usize> = (0..staffs.len()).collect();
    system_offsets_and_height(staffs, &indices, spec)
}

/// Top-line offsets and total height of a subset of the system's staves.
///
/// // Port of `SystemLayout::layoutSystem` (`systemlayout.cpp:2495-2508,
/// :2583`): the system height is the bottom line of the **last shown staff**,
/// never of a hidden one. The offsets are indexed by shown-staff position, as
/// in MuseScore's `visibleStaves` vector.
pub fn system_offsets_and_height(
    staffs: &[StaffInfo],
    indices: &[usize],
    spec: &PageSpec,
) -> (Vec<i32>, i32) {
    let ys = system_offsets(staffs, indices, spec);
    let height = ys.last().copied().unwrap_or(0)
        + indices
            .last()
            .and_then(|&index| staffs.get(index))
            .map_or(STAFF_HEIGHT, StaffInfo::height);
    (ys, height)
}

/// Gap from the bottom line of `upper` to the top line of `lower`, without the
/// staff heights themselves.
///
/// // Port of `SystemLayout::layoutSystem` (`systemlayout.cpp:2495-2513`):
/// `dist = staff->staffHeight() + akkoladeDistance * staffMag(tick)` when the
/// next visible staff belongs to the same part, `+ staffDistance` (unscaled)
/// otherwise; with vertical spreading both become `minStaffSpread`. The
/// magnitude is the *upper* staff's, not the lower one's.
pub fn staff_gap(upper: &StaffInfo, lower: &StaffInfo, spec: &PageSpec) -> i32 {
    // `SystemLayout::layoutSystem` (`systemlayout.cpp:2495-2508`): when
    // vertical spreading is enabled, both the staff and the akkolade
    // distances are replaced by `minStaffSpread` before any skyline pass.
    if spec.enable_vertical_spread {
        return if upper.part == lower.part {
            spec.min_staff_spread * upper.mag / 1024
        } else {
            spec.min_staff_spread
        };
    }
    if upper.part == lower.part {
        spec.akkolade_distance * upper.mag / 1024
    } else {
        spec.staff_distance
    }
}

/// Top-line y of a subset of the system's staves (used when empty staves are
/// condensed). Distances stay the style's staff/akkolade distance times the
/// *upper* visible staff's mag (`systemlayout.cpp:2488-2582`).
pub fn system_offsets(staffs: &[StaffInfo], indices: &[usize], spec: &PageSpec) -> Vec<i32> {
    let mut ys = Vec::with_capacity(indices.len());
    let mut cursor = 0;
    for (position, &index) in indices.iter().enumerate() {
        ys.push(cursor);
        if let (Some(staff), Some(&next)) = (staffs.get(index), indices.get(position + 1)) {
            cursor += staff.height() + staff_gap(staff, &staffs[next], spec);
        }
    }
    ys
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::SP;

    fn staff(part: usize, mag: i32) -> StaffInfo {
        StaffInfo {
            index: part,
            lines: 5,
            part,
            long_name: String::new(),
            short_name: String::new(),
            instrument_names: Vec::new(),
            brackets: Vec::new(),
            bar_line_span: false,
            merge_matching_rests: false,
            mag,
        }
    }

    #[test]
    fn vertical_spread_uses_min_staff_spread() {
        // `SystemLayout::layoutSystem` (`systemlayout.cpp:2495-2508`): with
        // vertical spreading on, both `staffDistance` and
        // `akkoladeDistance` become `minStaffSpread`, the akkolade one still
        // scaled by the upper staff's magnitude.
        let spec = PageSpec {
            staff_distance: 6 * SP,
            akkolade_distance: 7 * SP,
            min_staff_spread: 3 * SP,
            enable_vertical_spread: true,
            ..PageSpec::default()
        };
        assert_eq!(staff_gap(&staff(0, 1024), &staff(1, 1024), &spec), 3 * SP);
        assert_eq!(staff_gap(&staff(0, 1024), &staff(0, 1024), &spec), 3 * SP);
        assert_eq!(staff_gap(&staff(0, 512), &staff(0, 512), &spec), 3 * SP / 2);
        // Without spreading the style distances apply unchanged.
        let spec = PageSpec {
            enable_vertical_spread: false,
            ..spec
        };
        assert_eq!(staff_gap(&staff(0, 1024), &staff(1, 1024), &spec), 6 * SP);
        assert_eq!(staff_gap(&staff(0, 512), &staff(0, 512), &spec), 7 * SP / 2);
    }
}
