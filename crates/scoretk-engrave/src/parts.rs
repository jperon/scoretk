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

//! Part list of a score, addressed like `EngraveOptions::part_mag_percent`.
//!
//! Both consumers of the runtime part size need to show the user which part
//! an index designates: cantus (`partSizes` in the wasm wrapper) and the
//! KOReader helper (`parts` in `scoretk-engrave-serve`). The listing lives
//! here, not in a consumer, so the wasm module can expose the same names
//! later without a second implementation.
//!
//! The index is the **0-based position in [`Score::parts`]**, exactly the key
//! `partSizes` uses (`crates/scoretk-wasm/src/engrave.rs`, `part_sizes`) and
//! the value `Staff::part` that `StaffInfo::from_score_with_options` looks up.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use scoretk_core::model::{Part, Score};

/// One part of the score, as addressed by
/// [`crate::EngraveOptions::part_mag_percent`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartInfo {
    /// 0-based index in [`Score::parts`]; the key of the runtime override.
    pub index: usize,
    /// Long name, else abbreviation, else `Part <index>`, on one line.
    pub name: String,
}

impl PartInfo {
    /// Name of one part with the fallbacks of [`part_infos`].
    ///
    /// `RichText` line breaks (`<br/>` in `.mscx`, `\n` in MusicXML) and any
    /// run of blanks are collapsed to a single space: the serve protocol has
    /// one part per line, and a name such as `S \nA` must not break it.
    pub fn name_of(index: usize, part: &Part) -> String {
        let clean = |text: &str| -> String {
            let mut name = String::new();
            let text = text.replace("<br/>", "\n").replace("<br>", "\n");
            for word in text.split_whitespace() {
                if !name.is_empty() {
                    name.push(' ');
                }
                name.push_str(word);
            }
            name
        };
        let long = clean(&part.long_name);
        if !long.is_empty() {
            return long;
        }
        let short = clean(&part.short_name);
        if !short.is_empty() {
            return short;
        }
        format!("Part {index}")
    }
}

/// Every part of the score, in [`Score::parts`] order: index `n` here is the
/// `n` of `partSizes`/`set part`.
pub fn part_infos(score: &Score) -> Vec<PartInfo> {
    score
        .parts
        .iter()
        .enumerate()
        .map(|(index, part)| PartInfo {
            index,
            name: PartInfo::name_of(index, part),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_name_abbreviation_and_fallback_are_used_in_that_order() {
        let mut score = Score::new();
        score.add_part(Part::new("Piano", "Pno."));
        score.add_part(Part::new("", "Vln."));
        score.add_part(Part::new("", ""));
        let parts = part_infos(&score);
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[0].index, 0);
        assert_eq!(parts[0].name, "Piano");
        assert_eq!(parts[1].name, "Vln.");
        assert_eq!(parts[2].name, "Part 2");
    }

    #[test]
    fn a_multi_line_name_stays_on_one_line() {
        let mut score = Score::new();
        score.add_part(Part::new("S \nA", "S\nA"));
        assert_eq!(part_infos(&score)[0].name, "S A");
        let mut rich = Score::new();
        rich.add_part(Part::new("Men<br/>Women", ""));
        assert_eq!(part_infos(&rich)[0].name, "Men Women");
    }
}
