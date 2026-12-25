// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/rendering/score/measurelayout.cpp:1591-1809,
// 1811-2040, 2774-2810`, `engraving/rendering/score/segmentlayout.cpp:42-48`,
// `engraving/dom/clef.cpp:110-117` et `engraving/rendering/score/tlayout.cpp` (naturals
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

//! Courtesy signs at the end of a system.
//!
//! When a signature changes on the measure that opens a system, the last
//! measure of the previous one announces it after its bar line. [`prepare`]
//! records on every measure what it would carry *if it ended a system*; the
//! breaking pass counts that width for the candidate last measure only, then
//! [`settle`] keeps it on the measures that did end one.

use alloc::vec::Vec;

use scoretk_core::model::{ClefType, StyleSettings, TimeSigType};

use crate::atoms::{AtomKind, BarCode, MeasureAtom};
use crate::header_layout::HeaderStyle;
use crate::key_naturals::{KeyNaturals, Rule};
use crate::style::SYSTEM_TRAILER_RIGHT_MARGIN;

/// Key change standing at a measure start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StartKey {
    /// Segment of the key signature, which a system header takes over.
    pub segment: u16,
    pub fifths: i8,
    pub prev_fifths: i8,
    /// Cancellation naturals of this key change, resolved from the style.
    pub naturals: KeyNaturals,
    pub clef: ClefType,
    /// `KeySig::showCourtesy` (`Pid::SHOW_COURTESY`).
    pub show_courtesy: bool,
    /// The source signature is `<visible>0</visible>`: a system header, which
    /// reuses that element (`MeasureLayout::addHeaderKeySig`,
    /// `measurelayout.cpp:2630-2700`), draws none.
    pub hidden: bool,
}

impl StartKey {
    /// Whether the key actually changes at this tick.
    ///
    /// // `MeasureLayout::createEndBarLines` skips a key whose value is the
    /// same before and at the tick (`measurelayout.cpp:1627-1629`:
    /// `if (key1 == key2) continue;`), because `KeySigEvent::operator==`
    /// (`dom/key.cpp:229-246`) compares keys and flags, not ticks. An
    /// explicit repeated key is therefore drawn in the measure but never
    /// announced as a courtesy at the end of a system.
    fn is_change(self) -> bool {
        self.fifths != self.prev_fifths
    }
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

/// `smallClefMag` (`styledef.cpp:478`), 0.8: every clef of a `Clef` segment
/// is small (`segmentlayout.cpp:42-48`, `clef.cpp:110-117`).
pub(crate) const SMALL_CLEF_MAG: i32 = 819;

pub(crate) fn clef_mag(small: bool) -> i32 {
    if small {
        SMALL_CLEF_MAG
    } else {
        1024
    }
}

/// Clef change standing at a measure end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EndClef {
    pub segment: u16,
    /// `Clef::showCourtesy` (`Pid::SHOW_COURTESY`).
    pub show_courtesy: bool,
}

/// Trailing clef a measure loses if it ends a system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HiddenClef {
    pub segment: u16,
    /// No staff keeps anything there: the segment gives its room back.
    pub close_room: bool,
}

fn drop_clef(atom: &mut MeasureAtom, hidden: HiddenClef) {
    atom.events.retain(|event| {
        event.segment != hidden.segment || !matches!(event.kind, AtomKind::Clef { .. })
    });
    if hidden.close_room {
        crate::system_header::close_room(atom, hidden.segment);
    }
}

/// `setClefSegVisibility` (`measurelayout.cpp:1751-1809`): after the last
/// measure and before a section break the trailing clef is never drawn; at the
/// end of a system only if `genCourtesyClef` and the clef ask for it.
fn prepare_clefs(all: &mut [Vec<MeasureAtom>], style: &StyleSettings) {
    let count = all.first().map_or(0, Vec::len);
    for measure in 0..count {
        let Some(segment) = all
            .iter()
            .find_map(|staff| staff[measure].end_clef.map(|clef| clef.segment))
        else {
            continue;
        };
        let always = measure + 1 == count || all[0][measure].section_break;
        let hidden: Vec<bool> = all
            .iter()
            .map(|staff| {
                staff[measure]
                    .end_clef
                    .is_some_and(|clef| always || !(style.gen_courtesy_clef && clef.show_courtesy))
            })
            .collect();
        if !hidden.contains(&true) {
            continue;
        }
        let close_room = all.iter().zip(&hidden).all(|(staff, &hidden)| {
            staff[measure].events.iter().all(|event| {
                event.segment != segment || (hidden && matches!(event.kind, AtomKind::Clef { .. }))
            })
        });
        for (staff, hidden) in all.iter_mut().zip(hidden) {
            if hidden || close_room {
                let clef = HiddenClef {
                    segment,
                    close_room,
                };
                if always {
                    drop_clef(&mut staff[measure], clef);
                } else {
                    staff[measure].hidden_clef = Some(clef);
                }
            }
        }
    }
}

/// Room the hidden trailing clef gives back.
fn hidden_clef_room(atom: &MeasureAtom) -> i32 {
    let Some(hidden) = atom.hidden_clef.filter(|hidden| hidden.close_room) else {
        return 0;
    };
    let index = usize::from(hidden.segment);
    let next = atom
        .segment_bases
        .get(index + 1)
        .copied()
        .unwrap_or(atom.width);
    atom.segment_bases.get(index).map_or(0, |base| next - base)
}

fn key_width(key: &StartKey, style: &HeaderStyle) -> i32 {
    style.key_width(key.fifths, key.prev_fifths, key.naturals, key.clef)
}

/// Records the trailer every measure would need, the double bar lines and the
/// naturals a system header keeps when nothing announced them.
pub(crate) fn prepare(all: &mut [Vec<MeasureAtom>], style: &StyleSettings) {
    let header_style = HeaderStyle::from_style(style);
    prepare_clefs(all, style);
    let count = all.first().map_or(0, Vec::len);
    for measure in 0..count.saturating_sub(1) {
        // `sectionBreakHideCourtesy` (`measurelayout.cpp:1598-1601`):
        // `LayoutBreak::showCourtesy` is false by default for a section break
        // (`layoutbreak.cpp:55`).
        if all[0][measure].section_break {
            continue;
        }
        let next = measure + 1;
        let has_key = all
            .iter()
            .any(|staff| staff[next].start_key.is_some_and(StartKey::is_change));
        let has_time = all.iter().any(|staff| staff[next].start_time.is_some());
        if !has_key && !has_time {
            continue;
        }
        let trailers: Vec<Trailer> = all
            .iter()
            .map(|staff| Trailer {
                key: staff[next].start_key.filter(|key| {
                    key.is_change() && style.gen_courtesy_keysig && key.show_courtesy
                }),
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

        // `prevTrailerCourtesy` (`tlayout.cpp:3531`): a header that nothing
        // announced still draws the cancellation naturals its key change
        // calls for, according to the style (`tlayout.cpp:3503-3606`).
        if !courtesy_key {
            let rule = Rule::from_style(style);
            for staff in all.iter_mut() {
                let key = staff[next].start_key.filter(|key| key.is_change());
                staff[next].header_naturals = key.map(|key| key.prev_fifths);
                staff[next].header_naturals_plan = key.map_or(KeyNaturals::NONE, |key| {
                    rule.plan(key.prev_fifths, key.fifths)
                });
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
            .filter_map(|trailer| {
                trailer
                    .key
                    .as_ref()
                    .map(|key| key_width(key, &header_style))
            })
            .max();
        let times = trailers
            .iter()
            .filter_map(|trailer| trailer.time)
            .map(crate::layout::time_sig_ink_width)
            .max();
        let time_x = keys.map_or(header_style.timesig_left_margin, |width| {
            header_style.keysig_left_margin + width + header_style.key_timesig_distance
        });
        let end = match times {
            Some(width) => time_x + width,
            None => header_style.keysig_left_margin + keys.unwrap_or(0),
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
        return;
    }
    if let Some(hidden) = atom.hidden_clef.take() {
        drop_clef(atom, hidden);
    }
    if atom.trailer.is_some_and(|trailer| trailer.double_bar) && atom.end_bar.0 == 1 {
        atom.end_bar = BarCode(2);
    }
}

/// Width a measure gains if it ends a system: its trailer and the heavier bar.
pub(crate) fn system_end_extra(atom: &MeasureAtom) -> i32 {
    let extra = atom.trailer.map_or(0, |trailer| {
        let double = if trailer.double_bar && atom.end_bar.0 == 1 {
            crate::barline_width::width(BarCode(2), &atom.bar_style)
                - crate::barline_width::width(BarCode(1), &atom.bar_style)
        } else {
            0
        };
        trailer.width + double
    });
    extra - hidden_clef_room(atom)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system_header::tests::{broken, keyed_score};
    use scoretk_core::model::{
        Clef, ClefType, Fraction, Key, Score, Segment, SegmentItem, SegmentType, TimeSig, Track,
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

    /// Two measures with a bass clef at the end of the first.
    fn clef_score(breaks: &[usize], show: bool) -> Score {
        let mut score = keyed_score(&[Key::C, Key::C], breaks);
        let mut clef = Clef::new(ClefType::F);
        clef.show_courtesy = show;
        let mut segment = Segment::new(SegmentType::Clef, Fraction::new(1, 1), 1);
        segment.set_element(Track::from_raw(0), SegmentItem::Clef(clef));
        score.measures[0].add_segment(segment);
        score
    }

    fn clefs(atom: &MeasureAtom) -> Vec<bool> {
        atom.events
            .iter()
            .filter_map(|event| match event.kind {
                AtomKind::Clef { small, .. } => Some(small),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_courtesy_clef_is_small_and_the_header_clef_is_not() {
        let atoms = broken(&clef_score(&[0], true));
        assert_eq!(clefs(&atoms[0]), [false, true]);
        assert_eq!(clefs(&atoms[1]), [false]);
    }

    #[test]
    fn a_clef_refusing_its_courtesy_is_hidden_at_the_end_of_a_system_only() {
        assert_eq!(clefs(&broken(&clef_score(&[0], false))[0]), [false]);
        assert_eq!(clefs(&broken(&clef_score(&[], false))[0]), [false, true]);
        let mut score = clef_score(&[0], true);
        score.engraving.style.gen_courtesy_clef = false;
        let hidden = broken(&score);
        assert_eq!(clefs(&hidden[0]), [false]);
        let shown = broken(&clef_score(&[0], true));
        // A right-aligned end clef reserves no room of its own
        // (`moveRightAlignedSegments`, `horizontalspacing.cpp:634-678`), so
        // hiding it no longer narrows the measure.
        assert_eq!(hidden[0].width, shown[0].width);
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
        assert_eq!(
            trailer.time_x,
            HeaderStyle::from_style(&StyleSettings::for_version(4)).timesig_left_margin
        );
        assert_eq!(atoms[0].end_bar, BarCode(1));
    }

    #[test]
    fn the_time_signature_follows_the_key() {
        let mut score = keyed_score(&[Key::C, Key::G], &[0]);
        time_at(&mut score, 1, 3, true);
        let trailer = broken(&score)[0].trailer.expect("both");
        let key = trailer.key.expect("key");
        let style = HeaderStyle::from_style(&StyleSettings::for_version(4));
        assert_eq!(
            trailer.time_x,
            style.keysig_left_margin + key_width(&key, &style) + style.key_timesig_distance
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
