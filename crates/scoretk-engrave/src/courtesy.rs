// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/rendering/score/measurelayout.cpp:1591-1749,
// 1811-2040, 2774-2810` et `engraving/rendering/score/tlayout.cpp` (naturals
// of `layoutKeySig`) de MuseScore Studio, Copyright (C) MuseScore Limited and
// others, modifié (réécrit en Rust) en 2026.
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

//! Courtesy key and time signatures at the end of a system.
//!
//! When a signature changes on the measure that opens a system, the last
//! measure of the previous one announces it after its bar line. [`prepare`]
//! records on every measure what it would carry *if it ended a system*; the
//! breaking pass counts that width for the candidate last measure only, then
//! [`settle`] keeps it on the measures that did end one.

use alloc::vec::Vec;

use scoretk_core::model::{ClefType, StyleSettings, TimeSigType};

use crate::atoms::{BarCode, MeasureAtom};
use crate::style::{
    KEYSIG_ACCIDENTAL_DISTANCE, KEYSIG_LEFT_MARGIN, KEY_TIME_DISTANCE, SYSTEM_TRAILER_RIGHT_MARGIN,
    TIMESIG_LEFT_MARGIN,
};

/// Key change standing at a measure start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StartKey {
    /// Segment of the key signature, which a system header takes over.
    pub segment: u16,
    pub fifths: i8,
    pub prev_fifths: i8,
    pub clef: ClefType,
    /// `KeySig::showCourtesy` (`Pid::SHOW_COURTESY`).
    pub show_courtesy: bool,
}

/// Time signature change standing at a measure start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StartTime {
    pub numerator: u8,
    pub denominator: u8,
    pub time_type: TimeSigType,
    /// `TimeSig::showCourtesySig`.
    pub show_courtesy: bool,
}

/// Signs announced after the bar line of a measure ending a system, on one
/// staff. Width and time position are shared by all staves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Trailer {
    pub key: Option<StartKey>,
    pub time: Option<StartTime>,
    /// Room taken after the bar line.
    pub width: i32,
    /// Origin of the time signature, from the right edge of the bar line.
    pub time_x: i32,
    /// The plain bar line becomes a double one.
    pub double_bar: bool,
}

/// Width of `count` accidentals of one kind.
pub(crate) fn accidentals_width(name: &str, count: i32) -> i32 {
    if count == 0 {
        return 0;
    }
    count * (crate::atoms::glyph_width(name) + KEYSIG_ACCIDENTAL_DISTANCE)
        - KEYSIG_ACCIDENTAL_DISTANCE
}

fn key_width(key: &StartKey) -> i32 {
    match key.fifths {
        0 => accidentals_width(
            "accidentalNatural",
            i32::from(key.prev_fifths.unsigned_abs().min(7)),
        ),
        fifths => accidentals_width(
            if fifths > 0 {
                "accidentalSharp"
            } else {
                "accidentalFlat"
            },
            i32::from(fifths.unsigned_abs().min(7)),
        ),
    }
}

/// Records the trailer every measure would need, the double bar lines and the
/// naturals a system header keeps when nothing announced them.
pub(crate) fn prepare(all: &mut [Vec<MeasureAtom>], style: &StyleSettings) {
    let count = all.first().map_or(0, Vec::len);
    for measure in 0..count.saturating_sub(1) {
        // `sectionBreakHideCourtesy` (`measurelayout.cpp:1598-1601`):
        // `LayoutBreak::showCourtesy` is false by default for a section break
        // (`layoutbreak.cpp:55`).
        if all[0][measure].section_break {
            continue;
        }
        let next = measure + 1;
        let has_key = all.iter().any(|staff| staff[next].start_key.is_some());
        let has_time = all.iter().any(|staff| staff[next].start_time.is_some());
        if !has_key && !has_time {
            continue;
        }
        let trailers: Vec<Trailer> = all
            .iter()
            .map(|staff| Trailer {
                key: staff[next]
                    .start_key
                    .filter(|key| style.gen_courtesy_keysig && key.show_courtesy),
                time: staff[next]
                    .start_time
                    .filter(|time| style.gen_courtesy_timesig && time.show_courtesy),
                ..Trailer::default()
            })
            .collect();
        let courtesy_key = trailers.iter().any(|trailer| trailer.key.is_some());
        let courtesy_time = trailers.iter().any(|trailer| trailer.time.is_some());

        // `CourtesyBarlineMode` (`measurelayout.cpp:1676-1698`).
        let key_mode = style.keysig_courtesy_barline_mode;
        let time_mode = style.timesig_courtesy_barline_mode;
        let always_double = (key_mode == 1 && has_key) || (time_mode == 1 && has_time);
        let double_bar = (key_mode == 2 && courtesy_key) || (time_mode == 2 && courtesy_time);
        if always_double {
            for staff in all.iter_mut() {
                if staff[measure].end_bar.0 == 1 {
                    staff[measure].end_bar = BarCode(2);
                }
            }
        }

        // `prevTrailerCourtesy` (`tlayout.cpp`, `layoutKeySig`): a header
        // that nothing announced still cancels a key into C.
        if !courtesy_key {
            for staff in all.iter_mut() {
                staff[next].header_naturals = staff[next]
                    .start_key
                    .filter(|key| key.fifths == 0)
                    .map(|key| key.prev_fifths);
            }
        }

        if !courtesy_key && !courtesy_time {
            continue;
        }
        // KeySigAnnounce then TimeSigAnnounce, one x for all staves
        // (`paddingtable.cpp`: bar line to signature, `keyTimesigDistance`;
        // `horizontalspacing.cpp:1163-1176`: `systemTrailerRightMargin`).
        let keys = trailers
            .iter()
            .filter_map(|trailer| trailer.key.as_ref().map(key_width))
            .max();
        let times = trailers
            .iter()
            .filter_map(|trailer| trailer.time)
            .map(crate::layout::time_sig_ink_width)
            .max();
        let time_x = keys.map_or(TIMESIG_LEFT_MARGIN, |width| {
            KEYSIG_LEFT_MARGIN + width + KEY_TIME_DISTANCE
        });
        let end = match times {
            Some(width) => time_x + width,
            None => KEYSIG_LEFT_MARGIN + keys.unwrap_or(0),
        };
        for (staff, trailer) in all.iter_mut().zip(trailers) {
            staff[measure].trailer = Some(Trailer {
                width: end + SYSTEM_TRAILER_RIGHT_MARGIN,
                time_x,
                double_bar,
                ..trailer
            });
        }
    }
}

/// Keeps the trailer of a measure that ends a system and drops it elsewhere
/// (`addSystemTrailer` / `removeSystemTrailer`, `systemlayout.cpp:176-190,
/// 225-240, 400-408`).
pub(crate) fn settle(atom: &mut MeasureAtom, ends_system: bool) {
    if !ends_system {
        atom.trailer = None;
    } else if atom.trailer.is_some_and(|trailer| trailer.double_bar) && atom.end_bar.0 == 1 {
        atom.end_bar = BarCode(2);
    }
}

/// Width a measure gains if it ends a system: its trailer and the heavier bar.
pub(crate) fn system_end_extra(atom: &MeasureAtom) -> i32 {
    atom.trailer.map_or(0, |trailer| {
        let double = if trailer.double_bar && atom.end_bar.0 == 1 {
            crate::barline_width::width(BarCode(2)) - crate::barline_width::width(BarCode(1))
        } else {
            0
        };
        trailer.width + double
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system_header::tests::{broken, keyed_score};
    use scoretk_core::model::{
        Fraction, Key, Score, Segment, SegmentItem, SegmentType, TimeSig, Track,
    };

    /// Adds a time signature at the start of `measure`.
    fn time_at(score: &mut Score, measure: usize, numerator: i32, show: bool) {
        let tick = Fraction::new(measure as i64, 1);
        let mut time = TimeSig::new(numerator, 4);
        time.show_courtesy = show;
        let mut segment = Segment::new(SegmentType::TimeSig, tick, 1);
        segment.set_element(Track::from_raw(0), SegmentItem::TimeSig(time));
        score.measures[measure].add_segment(segment);
    }

    #[test]
    fn a_key_change_is_announced_after_a_double_bar() {
        let atoms = broken(&keyed_score(&[Key::C, Key::G], &[0]));
        let trailer = atoms[0].trailer.expect("courtesy key");
        assert!(trailer.key.is_some() && trailer.time.is_none());
        assert_eq!(atoms[0].end_bar, BarCode(2));
        assert_eq!(atoms[1].trailer, None);
    }

    #[test]
    fn a_time_change_is_announced_after_a_single_bar() {
        let mut score = keyed_score(&[Key::C, Key::C], &[0]);
        time_at(&mut score, 1, 3, true);
        let atoms = broken(&score);
        let trailer = atoms[0].trailer.expect("courtesy time");
        assert!(trailer.key.is_none() && trailer.time.is_some());
        assert_eq!(trailer.time_x, TIMESIG_LEFT_MARGIN);
        assert_eq!(atoms[0].end_bar, BarCode(1));
    }

    #[test]
    fn the_time_signature_follows_the_key() {
        let mut score = keyed_score(&[Key::C, Key::G], &[0]);
        time_at(&mut score, 1, 3, true);
        let trailer = broken(&score)[0].trailer.expect("both");
        let key = trailer.key.expect("key");
        assert_eq!(
            trailer.time_x,
            KEYSIG_LEFT_MARGIN + key_width(&key) + KEY_TIME_DISTANCE
        );
    }

    #[test]
    fn nothing_is_announced_inside_a_system_or_after_the_last_measure() {
        let atoms = broken(&keyed_score(&[Key::C, Key::G], &[1]));
        assert!(atoms.iter().all(|atom| atom.trailer.is_none()));
        assert_eq!(atoms[0].end_bar, BarCode(1));
    }

    #[test]
    fn a_section_break_hides_the_courtesy() {
        let mut score = keyed_score(&[Key::C, Key::G], &[0]);
        score.measures[1].section_break_before = true;
        assert_eq!(broken(&score)[0].trailer, None);
    }

    #[test]
    fn the_styles_disable_the_courtesy_signs() {
        let mut score = keyed_score(&[Key::C, Key::G], &[0]);
        time_at(&mut score, 1, 3, true);
        score.engraving.style.gen_courtesy_keysig = false;
        score.engraving.style.gen_courtesy_timesig = false;
        let atoms = broken(&score);
        assert_eq!(atoms[0].trailer, None);
        assert_eq!(atoms[0].end_bar, BarCode(1));
    }

    #[test]
    fn a_sign_refusing_its_courtesy_is_not_announced() {
        let mut score = keyed_score(&[Key::C, Key::C], &[0]);
        time_at(&mut score, 1, 3, false);
        assert_eq!(broken(&score)[0].trailer, None);
    }

    #[test]
    fn an_unannounced_key_into_c_is_cancelled_in_the_header() {
        let mut score = keyed_score(&[Key::G, Key::C], &[0]);
        score.engraving.style.gen_courtesy_keysig = false;
        assert_eq!(broken(&score)[1].header_naturals, Some(1));
        score.engraving.style.gen_courtesy_keysig = true;
        assert_eq!(broken(&score)[1].header_naturals, None);
    }
}
