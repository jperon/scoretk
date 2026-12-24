// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `engraving/dom/note.cpp:1604-1610` (`Note::transposition`),
// `engraving/dom/part.cpp:395-406` (`Part::instrument(Fraction)`),
// `engraving/rendering/score/tlayout.cpp:3295-3310`
// (`TLayout::layoutInstrumentChange`), `engraving/rendering/score/textlayout.cpp:34-46,54-125`
// (`TextLayout::layoutBaseTextBase`, `layoutBaseTextBase1`),
// `engraving/dom/textbase.cpp:2820-2854,2970-2988` (`TextBase::offsetSid`,
// `getPropertyStyle`), `engraving/style/textstyle.cpp:1204-1223` (instrument
// change text style), `engraving/style/styledef.cpp:1613-1631` and
// `engraving/rendering/score/systemlayout.cpp:2820-2895`
// (`SystemLayout::setInstrumentNames`) of MuseScore Studio 4.7.4 (tag
// v4.7.4), Copyright (C) MuseScore Limited and others, modified (rewritten
// in Rust) in 2026.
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

//! Instrument changes: written pitch at a tick, instrument names per system,
//! and the text carried by a change marking.

use alloc::string::String;
use alloc::vec::Vec;

use scoretk_core::model::{Fraction, Part, RichText, Score, Transpose};

use crate::atoms::FreeTextStyle;
use crate::display::{DisplayList, ItemKind};
use crate::layout::{
    display_text, place_text_baseline, staff_len, text_font_em, text_run_width, PageSpec,
};

/// Inverse of the transposition of the instrument in force at `tick`.
///
/// // Port of `Note::transposition` (`note.cpp:1604-1610`): a note reads
/// `part()->instrument(chord()->tick())->transpose()`. The old helper used the
/// part's main instrument for every note, so the first note after a change
/// kept the previous interval.
pub(crate) fn staff_inverse(
    score: &Score,
    staff_index: usize,
    tick: Fraction,
) -> Option<Transpose> {
    let staff = score.staves.get(staff_index)?;
    let part = score.parts.get(staff.part.index())?;
    part.instrument_at(tick)
        .transpose
        .map(|value| Transpose::new(-value.diatonic, -value.chromatic))
}

/// Instrument names in force at the start of each measure, reduced to the
/// measures where the pair changes.
///
/// // Port of `Part::instrument(tick)` (`part.cpp:395-406`) and
/// `SystemLayout::setInstrumentNames` (`systemlayout.cpp:2820-2895`): the
/// names of a system are read from the instrument in force at the first
/// measure's tick (`lcmTick = curMeasure()->tick()`, `systemlayout.cpp:132`).
/// `StaffInfo` keeps the main names for scores without changes.
pub(crate) fn name_changes(score: &Score, part: &Part) -> Vec<(usize, String, String)> {
    if part.instrument_changes.is_empty() {
        return Vec::new();
    }
    let clean = |name: &str| name.replace("<br/>", "\n").replace("<br>", "\n");
    let mut changes: Vec<(usize, String, String)> = Vec::new();
    for (index, measure) in score.measures.iter().enumerate() {
        let instrument = part.instrument_at(measure.start_tick);
        let long = if instrument.long_name.is_empty() {
            clean(&part.long_name)
        } else {
            clean(&instrument.long_name)
        };
        let short = if instrument.short_name.is_empty() {
            clean(&part.short_name)
        } else {
            clean(&instrument.short_name)
        };
        if changes
            .last()
            .is_none_or(|(_, previous_long, previous_short)| {
                previous_long != &long || previous_short != &short
            })
        {
            changes.push((index, long, short));
        }
    }
    changes
}

/// Explicit font size (hundredths of a point) and bold flag carried by a
/// MuseScore `RichText`; `None` leaves the size to the style.
///
/// // The 3.x reader stores `<size>12</size>` and `<bold>1</bold>` in the
/// base `TextFormat` of every fragment (`annotations.rs`, mirroring
/// `TRead::readProperties(TextBase*)`, `rw/read400/tread.cpp:4482-4512`); the
/// 3.x `StaffText` of `testMultiInstrumentPart3` is the witness. The
/// engraver used to draw only the style's normal 10 pt face.
pub(crate) fn text_format(text: &RichText, default_bold: bool) -> (Option<i32>, bool) {
    let first = text.fragments().first().map(|fragment| &fragment.format);
    let size = first
        .and_then(|format| format.font_size)
        .map(|size| (size * 100.0).round() as i32);
    let bold = default_bold || first.is_some_and(|format| format.bold);
    (size, bold)
}

/// Vertical style position of a free text direction.
///
/// // Port of `TextBase::offsetSid` (`textbase.cpp:2820-2854`): `STAFF` reads
/// `staffTextPosAbove/Below`; the 3.x compatibility tables
/// (`legacy-style-defaults-v1/v2/v3.mss:721-722`, old names
/// `staffPosAbove/Below`) give -2/-4/3.5 sp where 4.7.4 uses -1/2.5 sp
/// (`styledef.cpp:1319-1320`). The values are carried by `PageSpec` from the
/// score's `StyleSettings`, so a 3.01 score keeps its legacy baseline.
pub(crate) fn staff_text_style_y(spec: &PageSpec, style: FreeTextStyle, below: bool) -> i32 {
    match style {
        FreeTextStyle::Staff => {
            if below {
                spec.staff_text_pos_below
            } else {
                spec.staff_text_pos_above
            }
        }
        other => crate::direction_offset::free_text_style_y(other, below),
    }
}

/// Draws one text direction run, wrapping and clamping it to the printable
/// width as the staff-text branch always did.
///
/// // A `StaffText`/`Expression`/`SystemText` is a `TextBase` segment child
/// (`tlayout.cpp:5108-5126`); an `InstrumentChange` is laid out through
/// `TLayout::layoutInstrumentChange` (`tlayout.cpp:3295-3310`) with the same
/// `TextLayout::layoutBaseTextBase`. Its style is Edwin, bold, left/baseline
/// (`styledef.cpp:1613-1631`).
#[allow(clippy::too_many_arguments)] // display list, item, geometry, format and page
pub(crate) fn place_text(
    out: &mut DisplayList,
    kind: ItemKind,
    text: &str,
    x: i32,
    baseline: i32,
    size_c: i32,
    bold: bool,
    italic: bool,
    spec: &PageSpec,
    staff_mag: i32,
) {
    let em = text_font_em(spec, f64::from(size_c) / 100.0, true);
    let text = display_text(text);
    if text.is_empty() {
        return;
    }
    let advance = staff_len(em, staff_mag);
    let mut lines = Vec::new();
    for logical in text.split('\n') {
        lines.extend(crate::credits::wrap_line(
            logical,
            advance,
            spec.printable_width,
            italic,
        ));
    }
    let widest = lines
        .iter()
        .map(|line| text_run_width(line, advance, bold, italic))
        .max()
        .unwrap_or(0);
    let left = spec.margin_left;
    let right = spec.margin_left + spec.printable_width;
    let text_x = x.clamp(left, right.saturating_sub(widest));
    let step = em.max(1);
    for (index, line) in lines.iter().enumerate() {
        let line_baseline = baseline - ((lines.len() - 1 - index) as i32) * step;
        place_text_baseline(
            out,
            kind,
            line,
            text_x,
            line_baseline,
            em,
            bold,
            italic,
            0,
            staff_mag,
        );
    }
}

/// Vertical shift of an instrument-change text before autoplace.
///
/// // Port of `TextBase::layoutBaseTextBase` (`textlayout.cpp:34-46`) and
/// `Autoplace::autoplaceSegmentElement` (`autoplace.cpp:39-124`):
/// `TextBase::offsetSid` (`textbase.cpp:2820-2854`) has no
/// `INSTRUMENT_CHANGE` arm, so `Pid::OFFSET` resolves to
/// `instrumentChangeOffset` (`textstyle.cpp:1212`, `styledef.cpp:1620`,
/// default `0`), not to `instrumentChangePosAbove/Below`; the text starts at
/// the staff top (or bottom when below) and autoplace clears the staff by
/// `instrumentChangeMinDistance` 0.5 sp (`styledef.cpp:1624`).
pub(crate) fn instrument_change_style_y() -> i32 {
    0
}
