// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/systemlayout.cpp:2284-2366`
// (`SystemLayout::layoutBrackets`, `addBrackets`, `setBracketsXPosition`),
// `:2714-2805` (`layoutBracketsVertical`, `layoutInstrumentNames`) and
// `tdraw.cpp:1088-1145` (`TDraw::draw(const Bracket*)`) of MuseScore Studio
// 4.7.4 (tag v4.7.4), Copyright (C) MuseScore Limited and others, modified
// (rewritten in Rust) in 2026: brackets and names are emitted directly into
// the page-local display list, with no `System*`/`Bracket*` graph.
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

//! Brackets, braces and instrument names at the left of a system.

use alloc::vec::Vec;

use crate::display::{DisplayItem, DisplayList, ItemKind};
use crate::layout::{place_text_kind, text_cap_height, text_run_width};
use crate::staffs::StaffInfo;
use crate::style::{
    AKKOLADE_BAR_DISTANCE, AKKOLADE_WIDTH, BRACKET_DISTANCE, BRACKET_WIDTH, SP, STAFF_HEIGHT,
    THIN_BARLINE_WIDTH,
};
use crate::{breaking::SystemPlan, layout::PageSpec};
use scoretk_smufl::{glyph_index, units_to_fixed, GLYPHS};

/// Groups of staves whose bar lines span the whole group
/// (`Staff::barLineSpan()`, `systemlayout.cpp:2523-2530`).
pub fn barline_groups(staffs: &[StaffInfo]) -> Vec<(usize, usize)> {
    let mut groups = Vec::new();
    let mut index = 0;
    while index < staffs.len() {
        if !staffs[index].bar_line_span || index + 1 >= staffs.len() {
            index += 1;
            continue;
        }
        let part = staffs[index].part;
        let mut end = index;
        // // Port of `nextVisibleSpannedStaff` (`barline.cpp:193-210`): the
        // bar line of a staff with `barLineSpan` reaches the next visible
        // staff of the same part. Only the *first* staff of a grand staff
        // carries `<barLineSpan>1</barLineSpan>` in `.mscx`; requiring the
        // flag on both staves excluded piano/organ groups entirely.
        while end + 1 < staffs.len() && staffs[end + 1].part == part {
            end += 1;
        }
        if end > index {
            groups.push((index, end));
            index = end + 1;
        } else {
            index += 1;
        }
    }
    groups
}

/// MuseScore hides instrument names when the score has a single part
/// (`hideInstrumentNameIfOneInstrument`, `styledef.cpp:543`). The private
/// choral score sets it explicitly; the default is the same.
pub fn instrument_names_visible(staffs: &[StaffInfo]) -> bool {
    staffs.iter().enumerate().any(|(index, staff)| {
        staffs
            .get(index.wrapping_sub(1))
            .is_some_and(|previous| previous.part != staff.part)
    })
}

/// Positions of the first and last **visible** staves of a group, indexed like
/// [`SystemPlan::visible_staves`] and `SystemPlan::staff_offsets`.
///
/// // Port of `SystemLayout::createBracket` (`systemlayout.cpp:2377-2407`) and
/// `layoutBracketsVertical` (`:2714-2744`): a group is defined on a range of
/// *model* staves; when empty staves are hidden its symbol is trimmed to the
/// first and last visible staff of that range, not dropped with its carrier
/// staff. A fully hidden group yields `None`.
fn visible_group_positions(
    staffs: &[StaffInfo],
    visible: &[usize],
    start: usize,
    end: usize,
) -> Option<(usize, usize)> {
    let end = end.min(staffs.len().saturating_sub(1));
    if start > end {
        return None;
    }
    let first = visible
        .iter()
        .position(|&index| (start..=end).contains(&index))?;
    let last = visible
        .iter()
        .rposition(|&index| (start..=end).contains(&index))?;
    Some((first, last))
}

/// Visible extent of a bracket defined on `start` over `span` model staves, or
/// `None` when the system keeps no symbol for it.
///
/// // Port of `createBracket` (`systemlayout.cpp:2398-2408`): a group narrowed
/// to a single visible staff keeps no symbol, unless it was defined on that
/// staff alone (`bracketSpan() == span`) or an
/// `alwaysShow…WhenEmptyStavesAreHidden` style asks for it (both default to
/// false, `styledef.cpp:541-542`). A choir bracket and a piano brace with one
/// staff left both disappear in MuseScore.
fn drawn_bracket(
    staffs: &[StaffInfo],
    visible: &[usize],
    start: usize,
    span: usize,
) -> Option<(usize, usize)> {
    let (first, last) =
        visible_group_positions(staffs, visible, start, start + span.saturating_sub(1))?;
    let visible_span = last - first + 1;
    if visible_span == 1 && span != visible_span {
        return None;
    }
    Some((first, last))
}

/// Bracket spanning a visible staff position. Unlike [`StaffInfo::bracket_span`]
/// this also finds a group whose first (carrier) staff is hidden on this
/// system, which is needed for the vertical spread factor
/// (`systemlayout.cpp:2730-2744`).
pub fn bracket_at(staffs: &[StaffInfo], visible: &[usize], position: usize) -> Option<(i8, usize)> {
    let index = *visible.get(position)?;
    staffs.iter().enumerate().find_map(|(start, staff)| {
        staff
            .brackets
            .iter()
            .find(|bracket| bracket.visible && (start..start + bracket.span).contains(&index))
            .map(|bracket| (bracket.kind, bracket.span))
    })
}

/// Lines of an instrument name. // Port of `TextBase::createBlocks`
/// (`dom/textbase.cpp`): a `\n` (or a `<br/>` in the model, turned into `\n`
/// by `StaffInfo::from_score_with_options`) ends a text block. MuseScore's
/// MusicXML writer puts the name of each voice of a shared staff on its own
/// line (`Minuit.xml`: `<part-name>S \nA</part-name>`), and the instrument
/// name is then a multi-line `InstrumentName` centred on its staff.
/// Trailing blanks are dropped: they are invisible and would shift a
/// right-aligned line.
fn name_lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines().map(str::trim_end)
}

/// Magnitude of the largest staff of a part, in 1/1024.
///
/// // Port of `InstrumentName::largestStaffSpatium`
/// (`dom/instrumentname.cpp:86-106`): an instrument name is a system child,
/// not a staff child, so its font size is `style size * largestStaffSpatium /
/// defaultSpatium` — the largest `Staff::staffMag` of its part, not the
/// magnitude of the staff it happens to be attached to. A part reduced by
/// `part_mag_percent` therefore gets a smaller name and a smaller indent,
/// while a part whose two staves have different magnitudes uses the larger.
pub fn part_mag(staffs: &[StaffInfo], part: usize) -> i32 {
    staffs
        .iter()
        .filter(|staff| staff.part == part)
        .map(|staff| staff.mag)
        .max()
        .unwrap_or(1024)
}

/// Em of an instrument name, in fixed staff spaces, for a part whose largest
/// staff magnitude is `part_mag` (see [`part_mag`]).
///
/// In Verovio mode (`PageSpec::lyric_em_override`, set by `cantus`'s
/// "Taille du texte" setting) Verovio draws every instrument label with the
/// lyric font's point size at the staff size; `verovio/src/view_page.cpp`,
/// `View::DrawLabels`:
///
/// ```text
/// FontInfo labelTxt = m_doc->GetDrawingTextFont(staffSize, textStyle);
/// labelTxt.SetPointSize(m_doc->GetDrawingLyricFont(staffSize)->GetPointSize());
/// ```
///
/// so the label em is the lyric em scaled by the part's staff magnitude, as
/// a lyric syllable is (`TextMetrics::with_lyric_mag`). Without the override
/// (MuseScore/CLI default) the `longInstrumentFontSize` /
/// `shortInstrumentFontSize` style size is kept, byte for byte.
fn instrument_name_em(spec: &PageSpec, style_size: f64, part_mag: i32) -> i32 {
    // The instrument-name styles are spatium-dependent
    // (`longInstrumentFontSpatiumDependent`, `styledef.cpp:1067`), so they
    // are measured at the default spatium like every other notation text;
    // the part's staff magnitude then scales the drawn name.
    crate::layout::text_font_em(spec, style_size, true) * part_mag / 1024
}

/// Total width of the visible brackets/braces covering `staff_index`,
/// including the gap to the staff lines. A bracket defined on an earlier
/// staff spans down to here and takes the same horizontal column
/// (`SystemLayout::totalBracketOffset`, `systemlayout.cpp:2215-2277`).
fn bracket_width_at(staffs: &[StaffInfo], staff_index: usize) -> i32 {
    staffs
        .iter()
        .enumerate()
        .flat_map(|(start, staff)| {
            staff.brackets.iter().filter(move |bracket| {
                bracket.visible && staff_index >= start && staff_index < start + bracket.span
            })
        })
        .map(|bracket| bracket_width(bracket.kind))
        .sum()
}

/// Maximum total width of the visible brackets/braces over the whole system,
/// including the gap to the staff lines (`SystemLayout::totalBracketOffset`,
/// `systemlayout.cpp:2215-2277`). The name zone is shifted left by this
/// maximum, so every name aligns to the same column regardless of which
/// bracket group covers its staff.
fn bracket_offset(staffs: &[StaffInfo]) -> i32 {
    (0..staffs.len())
        .map(|index| bracket_width_at(staffs, index))
        .max()
        .unwrap_or(0)
}

/// Space taken by one bracket column, including its gap to the staff
/// (`systemlayout.cpp:2215-2277`). Nested brackets accumulate these widths
/// from the staff outwards.
fn bracket_width(kind: i8) -> i32 {
    if kind == 1 {
        AKKOLADE_WIDTH + AKKOLADE_BAR_DISTANCE
    } else {
        BRACKET_WIDTH + BRACKET_DISTANCE
    }
}

/// Left indent of a system from the printable margin. // Port of
/// `SystemLayout::layoutSystem` (`systemlayout.cpp:2082-2127`): the widest
/// instrument name plus `instrumentNameOffset` (scaled for the font size),
/// plus the brackets, and at least `firstSystemIndentationValue` when
/// `first_system` is true. `first_system` is `LayoutContext::firstSystem()`
/// (`systemlayout.cpp:115-117, :169, :2115-2118`): true for the first system
/// of the score and of every section, so a section restarts the indentation.
/// Reserving this space keeps long names inside the page; before the port
/// they were drawn at `margin_left - bracket - offset`, with their left edge
/// outside the printable area.
pub fn system_left_indent(spec: &PageSpec, staffs: &[StaffInfo], first_system: bool) -> i32 {
    system_left_indent_at(spec, staffs, first_system, 0)
}

/// [`system_left_indent`] at the measure that opens the system, so the names
/// follow the instrument in force there (`SystemLayout::setInstrumentNames`,
/// `systemlayout.cpp:132-134,2820-2895`).
pub(crate) fn system_left_indent_at(
    spec: &PageSpec,
    staffs: &[StaffInfo],
    first_system: bool,
    measure: usize,
) -> i32 {
    if !instrument_names_visible(staffs) {
        return if first_system {
            spec.first_system_indent
        } else {
            0
        };
    }
    let size = if first_system {
        spec.long_instrument_font_size
    } else {
        spec.short_instrument_font_size
    };
    let names_width = staffs
        .iter()
        .enumerate()
        .filter(|(index, staff)| {
            staffs
                .get(index.wrapping_sub(1))
                .is_none_or(|previous| previous.part != staff.part)
        })
        .map(|(_, staff)| {
            let text = staff.name_at(measure, first_system);
            // The name's point size follows the part's largest staff
            // (`InstrumentName::largestStaffSpatium`, see [`part_mag`]).
            let em = instrument_name_em(spec, size, part_mag(staffs, staff.part));
            // `SystemLayout::instrumentNamesWidth` reads the width of the
            // text item (`systemlayout.cpp:2192-2210`); a multi-line name is
            // as wide as its widest line, not as the sum of its lines.
            name_lines(text)
                .map(|line| text_run_width(line, em, false, false))
                .max()
                .unwrap_or(0)
        })
        .max()
        .unwrap_or(0);
    let brackets = bracket_offset(staffs);
    // // Port of `SystemLayout::layoutSystem` (`systemlayout.cpp:2114-2128`):
    // the offset only counts with a name, the brackets only with an indent,
    // and `alignSystemToMargin` drops them entirely when there is none.
    let mut indent = if names_width > 0 {
        names_width + spec.instrument_name_offset
    } else {
        0
    };
    if first_system {
        indent = indent.max(spec.first_system_indent.saturating_sub(brackets));
    }
    if indent == 0 {
        // `alignSystemToMargin` is true by default (`styledef.cpp:60`) and
        // left so here: the brackets then sit in the page margin, outside the
        // printable width (`systemlayout.cpp:2120-2125`).
        0
    } else {
        indent + brackets
    }
}

/// Draws the brackets and braces of a system, trimmed to its visible staves.
///
/// // Port of `createBracket` (`systemlayout.cpp:2377-2407`) and
/// `layoutBracketsVertical` (`:2714-2746`): the
/// bracket spans from the top of `SysStaff::bbox()` of its first visible
/// staff to the bottom of its last one — the staff's own height, not the
/// default `STAFF_HEIGHT`, so a small staff ends at its real bottom line.
/// The brace is the SMuFL `brace` symbol scaled to that height
/// (`tdraw.cpp:1096-1112`: `mag = h / glyphHeight`, drawn from `0` to
/// `glyphHeight`); a normal bracket adds `0.5 sp` above and below
/// (`tdraw.cpp:1114-1127`, the Leland `bd`) for a thin vertical rule with
/// the two SMuFL hook glyphs.
pub fn place_brackets(
    out: &mut DisplayList,
    staffs: &[StaffInfo],
    visible: &[usize],
    system: &SystemPlan,
    left: i32,
) {
    let y_at = |position: usize| -> i32 {
        system.y + system.staff_offsets.get(position).copied().unwrap_or(0)
    };
    for (start, staff) in staffs.iter().enumerate() {
        // Every bracket item is a group of its own: nested brackets are
        // defined on the same carrier staff, in column order
        // (`systemlayout.cpp:2330-2360`).
        for (column, bracket) in staff
            .brackets
            .iter()
            .filter(|bracket| bracket.visible)
            .enumerate()
        {
            let column_shift: i32 = staff
                .brackets
                .iter()
                .filter(|bracket| bracket.visible)
                .take(column)
                .map(|bracket| bracket_width(bracket.kind))
                .sum();
            let Some((first, last)) = drawn_bracket(staffs, visible, start, bracket.span) else {
                continue;
            };
            let group_top = y_at(first);
            let group_bottom = y_at(last)
                + visible
                    .get(last)
                    .and_then(|&index| staffs.get(index))
                    .map_or(STAFF_HEIGHT, StaffInfo::height);
            if bracket.kind == 1 {
                let Some(index) = glyph_index("brace") else {
                    continue;
                };
                let Some(glyph) = GLYPHS.get(usize::from(index)) else {
                    continue;
                };
                let bbox = glyph.bbox;
                let width = units_to_fixed(bbox[2] - bbox[0]).max(1);
                let glyph_height = units_to_fixed(bbox[3] - bbox[1]).max(1);
                // `akkoladeWidth` is the distance between the brace's right edge
                // and the system's staff lines (`tlayout.cpp:1426-1429`).
                let sx = (AKKOLADE_WIDTH.max(1)) * 1024 / width;
                let sy = (group_bottom - group_top).max(1) * 1024 / glyph_height;
                let x = left
                    - AKKOLADE_BAR_DISTANCE
                    - AKKOLADE_WIDTH
                    - column_shift
                    - units_to_fixed(bbox[0]) * sx / 1024;
                let y = group_top + units_to_fixed(bbox[3]) * sy / 1024;
                out.push(DisplayItem::scaled(index, x, y, sx, sy));
            } else {
                // A choir square bracket: a line plus two short hooks, inside
                // `bracketWidth` (`tdraw.cpp:1120-1135`). `bd` is half the
                // *staff's* spatium (`tdraw.cpp:1119`), so a reduced part gets a
                // proportionally shorter overhang.
                let x = left - BRACKET_DISTANCE - BRACKET_WIDTH / 2 - column_shift;
                let bd = SP / 2
                    * visible
                        .get(first)
                        .and_then(|&index| staffs.get(index))
                        .map_or(1024, |staff| staff.mag)
                    / 1024;
                let top = group_top - bd;
                let bottom = group_bottom + bd;
                out.push(DisplayItem::rect(
                    ItemKind::Bracket,
                    x - BRACKET_WIDTH / 2,
                    top,
                    BRACKET_WIDTH,
                    bottom - top,
                ));
                for (name, y) in [("bracketTop", top), ("bracketBottom", bottom)] {
                    if let Some(index) = glyph_index(name) {
                        out.push(DisplayItem::glyph(
                            ItemKind::Bracket,
                            index,
                            x - BRACKET_WIDTH / 2,
                            y,
                        ));
                    }
                }
            }
        }
    }
}

/// Instrument names are drawn to the left of the first staff of each part;
/// a first system (`firstSystem()`, `systemlayout.cpp:109-133`: start of the
/// score or after a section break) shows the long name, other systems the
/// short one (`systemlayout.cpp:2748-2805`, `setInstrumentNames` at
/// `:2812-2865`).
/// A name holding several lines is one text block: `longInstrumentAlign` is
/// `Align(RIGHT, VCENTER)` (`styledef.cpp:1070`), so the block is centred on
/// the part's staff range and every line is right-aligned at the same x.
/// MuseScore's own MusicXML export uses one line per voice sharing a staff
/// (`Minuit.xml`: `S \nA`), which is why such a part shows "S" above "A".
pub fn place_instrument_names(
    out: &mut DisplayList,
    spec: &PageSpec,
    staffs: &[StaffInfo],
    visible: &[usize],
    system: &SystemPlan,
    left: i32,
    first_system: bool,
) {
    place_instrument_names_at(out, spec, staffs, visible, system, left, first_system, 0);
}

/// [`place_instrument_names`] with the measure ordinal opening the system:
/// the names are those of the instrument in force at its tick
/// (`SystemLayout::setInstrumentNames`, `systemlayout.cpp:132-134,2820-2895`).
#[allow(clippy::too_many_arguments)] // display list, page, staffs, layout and system
pub(crate) fn place_instrument_names_at(
    out: &mut DisplayList,
    spec: &PageSpec,
    staffs: &[StaffInfo],
    visible: &[usize],
    system: &SystemPlan,
    left: i32,
    first_system: bool,
    measure: usize,
) {
    if !instrument_names_visible(staffs) {
        return;
    }
    for (index, staff) in staffs.iter().enumerate() {
        if staffs
            .get(index.wrapping_sub(1))
            .is_some_and(|previous| previous.part == staff.part)
        {
            continue;
        }
        // `layoutInstrumentNames` (`systemlayout.cpp:2759-2773`): the name
        // lives on the part's first *model* staff, but it is centred on that
        // part's visible staves, which may start lower when empty staves are
        // condensed.
        let in_part = |staff_index: usize| {
            staffs
                .get(staff_index)
                .is_some_and(|other| other.part == staff.part)
        };
        let (Some(first), Some(last)) = (
            visible.iter().position(|&staff_index| in_part(staff_index)),
            visible
                .iter()
                .rposition(|&staff_index| in_part(staff_index)),
        ) else {
            continue;
        };
        let y_at = |position: usize| -> i32 {
            system.y + system.staff_offsets.get(position).copied().unwrap_or(0)
        };
        let top = y_at(first);
        let bottom = y_at(last)
            + visible
                .get(last)
                .and_then(|&staff_index| staffs.get(staff_index))
                .map_or(STAFF_HEIGHT, StaffInfo::height);
        let size = if first_system {
            spec.long_instrument_font_size
        } else {
            spec.short_instrument_font_size
        };
        // `InstrumentName::largestStaffSpatium` (`dom/instrumentname.cpp:86-106`).
        let em = instrument_name_em(spec, size, part_mag(staffs, staff.part));
        let text = staff.name_at(measure, first_system);
        if text.is_empty() {
            continue;
        }
        // The whole name column is shifted left by the system's widest bracket
        // stack (`SystemLayout::layoutInstrumentNames` uses
        // `totalBracketOffset()`), not by this staff's own brackets: a staff
        // covered by a bracket defined above it has no bracket of its own but
        // must still clear that bracket.
        let bracket = bracket_offset(staffs);
        let x = left - bracket - spec.instrument_name_offset;
        // `layoutInstrumentNames` (`systemlayout.cpp:2770-2793`) centres the
        // text block on the staff range; the line step is one em: a 12 pt
        // name in the 4.7.4 SVG of `Minuit.xml` has its two lines exactly
        // 200 units apart for an em of 200 (spatium 1.75 mm). The existing
        // single-line offset, validated against the same SVG, is kept and
        // the extra lines are spread symmetrically around it.
        let lines: Vec<&str> = name_lines(text).collect();
        let count = lines.len().max(1) as i32;
        let first_top = (top + bottom) / 2 - em * 2 / 5 - (count - 1) * em / 2;
        // MuseScore places every line on the font's ascent, not on the
        // tallest glyph of the line (`TextBase::baseLine`,
        // `dom/textbase.cpp:1903-1906`): a font-wide cap height keeps the
        // lines exactly one em apart.
        let cap = text_cap_height("M", em, false);
        for (index, line) in lines.iter().enumerate() {
            if line.is_empty() {
                continue;
            }
            let line_y = first_top + index as i32 * em + cap - text_cap_height(line, em, false);
            place_text_kind(
                out,
                ItemKind::InstrumentName,
                line,
                x,
                line_y,
                em,
                false,
                2,
                1024,
            );
        }
    }
}

/// System-initial bar line, continuous from the first to the last visible
/// staff of the system.
///
/// // Port of `MeasureLayout::createSystemBeginBarLine`
/// (`measurelayout.cpp:2843-2884`): with `n` visible staves the line is drawn
/// when `n > 1` (`startBarlineMultiple`, true by default) or when `n == 1` and
/// the system has a bracket (`startBarlineSingle` is false by default,
/// `styledef.cpp:152-153`). Every staff bar line gets `setSpanStaff(true)`, so
/// one stroke covers the whole visible range whatever `barLineSpan` says.
/// The interior bar lines still follow the `barLineSpan` groups.
pub(crate) fn initial_barline_drawn(staffs: &[StaffInfo], visible: &[usize]) -> bool {
    let multiple = visible.len() > 1;
    // `m->system()->brackets().size()` is the brackets actually kept on this
    // system, so the check shares [`drawn_bracket`] with [`place_brackets`].
    let single = visible.len() == 1 && has_drawn_bracket(staffs, visible);
    multiple || single
}

pub fn place_initial_barline(
    out: &mut DisplayList,
    staffs: &[StaffInfo],
    visible: &[usize],
    system: &SystemPlan,
    left: i32,
) {
    let count = visible.len();
    if !initial_barline_drawn(staffs, visible) {
        return;
    }
    // A zero-line carrier (LilyPond `ChordNames` without a `Staff`) has
    // no bar line. Clip the spanning stroke to the runs of staves that
    // actually have lines; ordinary grand staves keep their single stroke.
    let mut run = None;
    for position in 0..count {
        let has_lines = visible
            .get(position)
            .and_then(|&index| staffs.get(index))
            .is_some_and(|staff| staff.lines > 0);
        if has_lines {
            if run.is_none() {
                run = Some(position);
            }
            continue;
        }
        if let Some(begin) = run.take() {
            place_spanning_barline(out, staffs, visible, system, left, begin, position - 1);
        }
    }
    if let Some(begin) = run {
        place_spanning_barline(out, staffs, visible, system, left, begin, count - 1);
    }
}

/// Whether [`place_brackets`] draws at least one bracket on this system.
fn has_drawn_bracket(staffs: &[StaffInfo], visible: &[usize]) -> bool {
    staffs.iter().enumerate().any(|(start, staff)| {
        staff
            .brackets
            .iter()
            .filter(|bracket| bracket.visible)
            .any(|bracket| drawn_bracket(staffs, visible, start, bracket.span).is_some())
    })
}

/// One stroke from the top line of visible staff position `first` to the
/// bottom line of `last` (`setSpanStaff(true)`, `tdraw.cpp:752-805`).
fn place_spanning_barline(
    out: &mut DisplayList,
    staffs: &[StaffInfo],
    visible: &[usize],
    system: &SystemPlan,
    left: i32,
    first: usize,
    last: usize,
) {
    let y_at = |position: usize| -> i32 {
        system.y + system.staff_offsets.get(position).copied().unwrap_or(0)
    };
    let top = y_at(first);
    let bottom = y_at(last)
        + visible
            .get(last)
            .and_then(|&index| staffs.get(index))
            .map_or(STAFF_HEIGHT, StaffInfo::height);
    out.push(DisplayItem::rect(
        ItemKind::BarLine,
        left,
        top,
        THIN_BARLINE_WIDTH,
        bottom - top,
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::breaking::SystemPlan;
    use crate::display::Geometry;
    use crate::style::SP;
    use alloc::string::String;
    use alloc::vec;
    use scoretk_core::model::StaffBracket;

    fn staff(part: usize, kind: i8, span: usize, bar_line_span: bool) -> StaffInfo {
        StaffInfo {
            index: part,
            lines: 5,
            part,
            long_name: "Choir".into(),
            short_name: "Ch.".into(),
            instrument_names: Vec::new(),
            brackets: vec![StaffBracket {
                kind,
                span,
                visible: true,
            }],
            bar_line_span,
            merge_matching_rests: false,
            mag: 1024,
        }
    }

    fn system(staff_count: usize) -> SystemPlan {
        SystemPlan {
            first: 0,
            count: 1,
            first_system: true,
            scale: 1024,
            min_scale: 1024,
            justify_to: None,
            y: 9 * SP,
            page: 0,
            height: 4 * SP,
            min_bottom: 0,
            min_top: 0,
            page_break: false,
            staff_offsets: (0..staff_count)
                .map(|index| (index as i32) * 10 * SP)
                .collect(),
            visible_staves: (0..staff_count).collect(),
        }
    }

    #[test]
    fn a_system_without_instrument_names_gets_no_left_indent() {
        // `SystemLayout::layoutSystem` (`systemlayout.cpp:2114-2128`): the
        // `instrumentNameOffset` only counts with a name, and when the indent
        // is null `alignSystemToMargin` (true by default, `styledef.cpp:60`)
        // puts the brackets in the page margin instead of the system.
        let mut unnamed = staff(0, 0, 1, false);
        unnamed.long_name = String::new();
        unnamed.short_name = String::new();
        let staffs = vec![unnamed];
        let spec = PageSpec::default();
        assert_eq!(system_left_indent(&spec, &staffs, false), 0);
        assert_eq!(system_left_indent(&spec, &staffs, true), 0);
        // The first-system indentation is kept, brackets included.
        let spec = PageSpec {
            first_system_indent: 5 * SP,
            ..PageSpec::default()
        };
        assert_eq!(system_left_indent(&spec, &staffs, true), 5 * SP);
    }

    #[test]
    fn barlines_span_the_next_staff_of_a_grand_staff_part() {
        // A piano/organ part writes `<barLineSpan>1</barLineSpan>` only on
        // its first staff (`barline.cpp:193-210` spans to the next staff of
        // the part, whether or not that staff repeats the flag).
        let staffs = vec![
            staff(0, 1, 2, true),
            staff(0, 0, 1, false),
            staff(1, 0, 1, false),
        ];
        assert_eq!(barline_groups(&staffs), vec![(0, 1)]);
    }

    #[test]
    fn a_brace_covers_the_first_to_last_staff_of_its_group() {
        // `layoutBracketsVertical` (`systemlayout.cpp:2736-2744`): the brace
        // goes from the top of the first staff of the group to the bottom of
        // the last one, whatever the height of that staff.
        for end_mag in [1024, 512] {
            let mut staffs = vec![staff(0, 1, 2, false), staff(0, 0, 1, false)];
            staffs[1].mag = end_mag;
            let system = system(2);
            let mut out = DisplayList::new(0);
            place_brackets(&mut out, &staffs, &system.visible_staves, &system, 20 * SP);
            let brace = out
                .items
                .iter()
                .find(|item| matches!(item.geometry, Geometry::Scaled { .. }))
                .expect("one scaled brace glyph");
            let (x0, y0, x1, y1) = brace.bbox(&out).expect("a brace box");
            let group_bottom = system.y + 10 * SP + staffs[1].height();
            assert!(x0 < x1, "the brace has a width: {x0}..{x1}");
            assert!(
                (y0 - system.y).abs() <= SP / 8,
                "brace top {y0} must be the group's top line {}",
                system.y
            );
            assert!(
                (y1 - group_bottom).abs() <= SP / 8,
                "brace bottom {y1} must be the last staff's bottom line {group_bottom}"
            );
            assert!(
                y1 - y0 >= group_bottom - system.y,
                "the brace covers the whole group, not a fraction of it"
            );
        }
    }

    #[test]
    fn a_multi_line_instrument_name_is_one_line_per_voice() {
        // MuseScore's MusicXML export puts the name of each voice sharing a
        // staff on its own line (`Minuit.xml`: `<part-name>S \nA</part-name>`).
        // The `InstrumentName` is one text block, right-aligned and centred
        // on its staff (`styledef.cpp:1070`, `systemlayout.cpp:2770-2793`);
        // its lines are one em apart. Treating the newline as one text run
        // drew "S   A" on the staff's single line, because the text backend
        // gives an unknown character a half-em advance.
        let mut staffs = vec![staff(0, 0, 1, false), staff(1, 0, 1, false)];
        staffs[0].long_name = "S \nA".into();
        let spec = PageSpec::default();
        let em = crate::layout::text_font_em(&spec, spec.long_instrument_font_size, true);
        let system = system(2);
        let left = spec.margin_left + 20 * SP;
        let mut out = DisplayList::new(0);
        place_instrument_names(
            &mut out,
            &spec,
            &staffs,
            &system.visible_staves,
            &system,
            left,
            true,
        );

        let text_item = |codepoint: u8| {
            out.items
                .iter()
                .find_map(|item| match item.geometry {
                    Geometry::Text {
                        codepoint: found,
                        x,
                        y,
                        ..
                    } if found == u16::from(codepoint) => Some((x, y)),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("glyphe {} absent", codepoint as char))
        };
        let (s_x, s_y) = text_item(b'S');
        let (a_x, a_y) = text_item(b'A');
        assert_eq!(
            a_y - s_y,
            em,
            "S and A must be one line apart, not on one baseline"
        );
        let staff_centre = system.y + STAFF_HEIGHT / 2;
        assert!(s_y < staff_centre && a_y > staff_centre);
        // Both lines are right-aligned on the same edge.
        use scoretk_smufl::text_advance;
        assert_eq!(
            s_x + text_advance(u16::from(b'S'), em, false, false),
            a_x + text_advance(u16::from(b'A'), em, false, false)
        );

        // The indent is the widest line, not the sum of the lines.
        let mut single = staffs.clone();
        single[0].long_name = "A".into();
        assert_eq!(
            system_left_indent(&spec, &staffs, true),
            system_left_indent(&spec, &single, true)
        );
    }

    #[test]
    fn brackets_and_braces_are_drawn_with_instrument_names() {
        // One two-staff bracket and one single-staff bracket: a bracket whose
        // declared span runs past the last staff is narrowed to one and then
        // dropped by `createBracket` (`systemlayout.cpp:2384-2408`).
        let staffs = vec![staff(0, 0, 2, false), staff(1, 0, 1, false)];
        let system = system(2);
        let mut out = DisplayList::new(0);
        place_brackets(&mut out, &staffs, &system.visible_staves, &system, 20 * SP);
        place_instrument_names(
            &mut out,
            &PageSpec::default(),
            &staffs,
            &system.visible_staves,
            &system,
            20 * SP,
            true,
        );
        assert_eq!(out.count(ItemKind::Bracket), 6); // two brackets, each with a line and two hooks
        assert_eq!(out.count(ItemKind::InstrumentName), 10); // "Choir" on two parts

        let staffs = vec![staff(1, 1, 2, true), staff(1, 1, 1, true)];
        let mut out = DisplayList::new(0);
        place_brackets(&mut out, &staffs, &system.visible_staves, &system, 20 * SP);
        assert_eq!(out.count(ItemKind::Bracket), 2); // two scaled brace glyphs
    }

    #[test]
    fn instrument_names_fit_inside_the_system_indent() {
        // `SystemLayout::layoutSystem` (systemlayout.cpp:2082-2127): the left
        // indent must contain the longest name, the name offset and the
        // brackets, or the first glyphs are clipped at the page margin.
        let staffs = vec![
            staff(0, 0, 1, false),
            staff(1, 1, 2, true),
            staff(1, 0, 1, false),
        ];
        let spec = PageSpec::default();
        let indent = system_left_indent(&spec, &staffs, true);
        let em = crate::layout::text_font_em(&spec, spec.long_instrument_font_size, true);
        let name_width = text_run_width("Choir", em, false, false);
        assert!(indent >= name_width + spec.instrument_name_offset + AKKOLADE_WIDTH);
        let mut out = DisplayList::new(0);
        let system = system(3);
        let left = spec.margin_left + indent;
        place_instrument_names(
            &mut out,
            &spec,
            &staffs,
            &system.visible_staves,
            &system,
            left,
            true,
        );
        let boxes: Vec<(i32, i32, i32, i32)> = out
            .items
            .iter()
            .filter(|item| item.kind == ItemKind::InstrumentName)
            .filter_map(|item| item.bbox(&out))
            .collect();
        assert!(!boxes.is_empty());
        assert!(
            boxes.iter().all(|box_| box_.0 >= spec.margin_left),
            "names must start inside the printable margin: {boxes:?}"
        );
        // One part hides the names (`hideInstrumentNameIfOneInstrument`) and
        // leaves only the first-system indentation.
        let one = vec![staff(0, 0, 1, false), staff(0, 0, 1, false)];
        assert_eq!(system_left_indent(&spec, &one, false), 0);
    }

    #[test]
    fn instrument_name_clears_a_bracket_defined_on_an_earlier_staff() {
        // A bracket (or brace) is declared on the first staff of a group and
        // spans the staves below: a later staff covered by it carries no bracket
        // of its own, so its instrument name must still be shifted left by the
        // system's full bracket stack (`SystemLayout::layoutInstrumentNames` uses
        // `totalBracketOffset()`, not the staff's own brackets). Same for braces.
        fn assert_clears(bracket_kind: i8, brace: bool) {
            let mut s0 = staff(0, bracket_kind, 2, brace);
            s0.long_name = "Violon 1".into();
            s0.short_name = "Vln 1".into();
            let s1 = StaffInfo {
                index: 1,
                lines: 5,
                part: 1,
                long_name: "Violon 2".into(),
                short_name: "Vln 2".into(),
                instrument_names: Vec::new(),
                brackets: Vec::new(),
                bar_line_span: false,
                merge_matching_rests: false,
                mag: 1024,
            };
            let staffs = vec![s0, s1];
            let spec = PageSpec::default();
            let plan = system(2);
            let indent = system_left_indent(&spec, &staffs, false);
            let left = spec.margin_left + indent;
            let mut out = DisplayList::new(0);
            place_brackets(&mut out, &staffs, &plan.visible_staves, &plan, left);
            place_instrument_names(
                &mut out,
                &spec,
                &staffs,
                &plan.visible_staves,
                &plan,
                left,
                false,
            );
            let name_right = out
                .items
                .iter()
                .filter(|item| item.kind == ItemKind::InstrumentName)
                .filter_map(|item| item.bbox(&out))
                .map(|b| b.2)
                .max()
                .expect("instrument names drawn");
            let bracket_left = out
                .items
                .iter()
                .filter(|item| item.kind == ItemKind::Bracket)
                .filter_map(|item| item.bbox(&out))
                .map(|b| b.0)
                .min()
                .expect("bracket drawn");
            assert!(
                name_right <= bracket_left,
                "name right edge {name_right} overlaps bracket left edge {bracket_left} (kind {bracket_kind}) left={left} indent={indent} bo={} offset={}",
                bracket_offset(&staffs),
                spec.instrument_name_offset
            );
        }
        assert_clears(0, false); // normal bracket
        assert_clears(1, true); // brace / accolade
    }

    #[test]
    fn a_reduced_part_gets_a_smaller_name_centred_on_its_staves() {
        // `InstrumentName::largestStaffSpatium` (`dom/instrumentname.cpp:
        // 86-106`): the name of a part follows the largest `staffMag` of that
        // part, and `layoutInstrumentNames` (`systemlayout.cpp:2770-2793`)
        // centres it on the part's real staff range, not on a default staff
        // height.
        let spec = PageSpec::default();
        let mut staffs = vec![
            staff(0, 0, 1, false),
            staff(0, 0, 1, false),
            staff(1, 0, 1, false),
        ];
        staffs[0].long_name = "Piano".into();
        staffs[1].long_name = String::new();
        staffs[2].long_name = String::new();
        let system = |staffs: &[StaffInfo]| {
            let offsets = crate::staffs::system_offsets(staffs, &[0, 1, 2], &spec);
            SystemPlan {
                first: 0,
                count: 1,
                first_system: true,
                scale: 1024,
                min_scale: 1024,
                justify_to: None,
                y: 9 * SP,
                page: 0,
                height: offsets.last().copied().unwrap_or(0) + STAFF_HEIGHT,
                min_bottom: 0,
                min_top: 0,
                page_break: false,
                staff_offsets: offsets,
                visible_staves: vec![0, 1, 2],
            }
        };
        let drawn = |staffs: &[StaffInfo]| {
            let plan = system(staffs);
            let mut out = DisplayList::new(0);
            place_instrument_names(
                &mut out,
                &spec,
                staffs,
                &plan.visible_staves,
                &plan,
                20 * SP,
                true,
            );
            let items: Vec<(i32, i32)> = out
                .items
                .iter()
                .filter(|item| item.kind == ItemKind::InstrumentName)
                .filter_map(|item| match item.geometry {
                    Geometry::Text { y, size, .. } => Some((y, size)),
                    _ => None,
                })
                .collect();
            assert!(!items.is_empty(), "the piano name is drawn");
            items
        };

        let full = drawn(&staffs);
        let full_size = full.iter().map(|(_, size)| *size).max().unwrap_or(0);
        let full_baseline = full.iter().map(|(y, _)| *y).max().unwrap_or(0);
        staffs[0].mag = 512;
        staffs[1].mag = 512;
        let reduced = drawn(&staffs);
        let reduced_size = reduced.iter().map(|(_, size)| *size).max().unwrap_or(0);
        let reduced_baseline = reduced.iter().map(|(y, _)| *y).max().unwrap_or(0);
        assert_eq!(
            reduced_size,
            full_size / 2,
            "a 50 % part must draw its name at half the point size"
        );
        // The part's staff range is [0, offsets[1] + height(1)] around `y`.
        let plan = system(&staffs);
        let centre = plan.y + (plan.staff_offsets[1] + staffs[1].height()) / 2;
        assert!(
            (reduced_baseline - centre).abs() <= reduced_size,
            "the name baseline {reduced_baseline} must stay near the part centre {centre}"
        );
        assert!(
            reduced_baseline < full_baseline,
            "the shortened part pulls its name up ({reduced_baseline} >= {full_baseline})"
        );

        // The indent reserves the scaled name: a part with the long name must
        // not keep the full-size width once it is reduced.
        let mut named = vec![staff(0, 0, 1, false), staff(1, 0, 1, false)];
        named[0].long_name = "A very long instrument name".into();
        let wide = system_left_indent(&spec, &named, true);
        named[0].mag = 512;
        let narrow = system_left_indent(&spec, &named, true);
        assert!(
            narrow < wide,
            "the indent must follow the reduced name ({narrow} >= {wide})"
        );
    }

    #[test]
    fn verovio_lyric_size_is_the_instrument_name_em() {
        // Verovio mode (`spec.lyric_em_override`, `cantus`): instrument labels
        // take the lyric font's point size at the staff size
        // (`verovio/src/view_page.cpp`, `View::DrawLabels`:
        // `labelTxt.SetPointSize(m_doc->GetDrawingLyricFont(staffSize)->GetPointSize())`),
        // so the "Taille du texte" setting must grow the names with the
        // syllables. The label is a system child and follows the part's
        // largest staff magnitude (`InstrumentName::largestStaffSpatium`).
        let mut staffs = vec![staff(0, 0, 1, false), staff(1, 0, 1, false)];
        staffs[0].long_name = "Violon".into();
        staffs[0].short_name = "Vln.".into();
        staffs[1].short_name = "Alt.".into();
        let system = system(2);
        let drawn_sizes = |staffs: &[StaffInfo], spec: &PageSpec, first: bool| {
            let mut out = DisplayList::new(0);
            place_instrument_names(
                &mut out,
                spec,
                staffs,
                &system.visible_staves,
                &system,
                20 * SP,
                first,
            );
            let sizes: Vec<i32> = out
                .items
                .iter()
                .filter(|item| item.kind == ItemKind::InstrumentName)
                .filter_map(|item| match item.geometry {
                    Geometry::Text { size, .. } => Some(size),
                    _ => None,
                })
                .collect();
            assert!(!sizes.is_empty(), "the names are drawn");
            sizes
        };
        let mut spec = PageSpec::default();
        for (lyric_size, expected) in [(3.0, 1536), (6.0, 3072)] {
            spec.lyric_em_override = Some(crate::options::lyric_em_mei(lyric_size));
            assert_eq!(crate::layout::lyric_em(&spec), expected);
            // Both the long name (first system) and the short one (later
            // systems) use the lyric em.
            for first in [true, false] {
                assert!(
                    drawn_sizes(&staffs, &spec, first)
                        .iter()
                        .all(|size| *size == expected),
                    "lyricSize {lyric_size}: every instrument name must be {expected} \
                     (the lyric em), first system: {first}"
                );
            }
            // The reserved indent follows the same em.
            let indent = system_left_indent(&spec, &staffs, true);
            let em = expected;
            assert!(
                indent >= text_run_width("Violon", em, false, false) + spec.instrument_name_offset,
                "the indent must reserve the lyric-sized name"
            );
        }
        // The name still follows `part_mag`: half a staff, half the em.
        spec.lyric_em_override = Some(crate::options::lyric_em_mei(6.0));
        staffs[0].mag = 512;
        assert_eq!(
            drawn_sizes(&staffs, &spec, true)[0],
            3072 / 2,
            "a 50 % part must draw its lyric-sized name at half the em"
        );
    }

    #[test]
    fn muse_score_instrument_name_em_ignores_the_lyric_size_without_override() {
        // The MuseScore/CLI default (`lyric_em_override == None`) keeps the
        // instrument-name text styles byte for byte: the legacy lyric-size
        // path (`lyric_font_size`) and any lyric override must not move them.
        let mut staffs = vec![staff(0, 0, 1, false), staff(1, 0, 1, false)];
        staffs[0].long_name = "Violon".into();
        staffs[1].long_name = "Alto".into();
        let system = system(2);
        let drawn_sizes = |spec: &PageSpec, first: bool| {
            let mut out = DisplayList::new(0);
            place_instrument_names(
                &mut out,
                spec,
                &staffs,
                &system.visible_staves,
                &system,
                20 * SP,
                first,
            );
            let sizes: Vec<i32> = out
                .items
                .iter()
                .filter(|item| item.kind == ItemKind::InstrumentName)
                .filter_map(|item| match item.geometry {
                    Geometry::Text { size, .. } => Some(size),
                    _ => None,
                })
                .collect();
            assert!(!sizes.is_empty(), "the names are drawn");
            sizes
        };
        let spec = PageSpec::default();
        assert_eq!(spec.lyric_em_override, None);
        let long = crate::layout::text_font_em(&spec, spec.long_instrument_font_size, true);
        let short = crate::layout::text_font_em(&spec, spec.short_instrument_font_size, true);
        assert!(drawn_sizes(&spec, true).iter().all(|size| *size == long));
        assert!(drawn_sizes(&spec, false).iter().all(|size| *size == short));
        // Even when the style itself asks for a different lyric size, the
        // names keep their own styles.
        // Only the override switches the name to the lyric em, never the
        // lyric style on its own.
        let other = PageSpec {
            lyric_font_size: 20.0,
            ..spec
        };
        assert!(drawn_sizes(&other, true).iter().all(|size| *size == long));
    }

    #[test]
    fn bar_line_span_groups_consecutive_staves_of_a_part() {
        let staffs = vec![
            staff(0, 0, 2, true),
            staff(0, 0, 2, true),
            staff(1, 1, 2, false),
        ];
        assert_eq!(barline_groups(&staffs), vec![(0, 1)]);
    }

    /// System whose carrier staff of a group is hidden, with the offsets of
    /// the remaining staves recomputed as the page pass does.
    fn condensed_system(staffs: &[StaffInfo], visible: Vec<usize>) -> SystemPlan {
        let spec = PageSpec::default();
        let mut plan = system(staffs.len());
        plan.staff_offsets = crate::staffs::system_offsets(staffs, &visible, &spec);
        plan.height = plan.staff_offsets.last().copied().unwrap_or(0)
            + visible
                .last()
                .and_then(|&index| staffs.get(index))
                .map_or(STAFF_HEIGHT, StaffInfo::height);
        plan.visible_staves = visible;
        plan
    }

    #[test]
    fn a_bracket_is_trimmed_to_the_visible_staves_of_its_group() {
        let mut staffs = vec![
            staff(0, 1, 3, false),
            staff(0, 0, 1, false),
            staff(0, 0, 1, false),
            staff(1, 0, 1, false),
        ];
        for staff in staffs.iter_mut().skip(1) {
            staff.brackets.clear();
        }
        let system = condensed_system(&staffs, vec![1, 2]);
        let mut out = DisplayList::new(0);
        place_brackets(&mut out, &staffs, &system.visible_staves, &system, 20 * SP);
        let brace = out
            .items
            .iter()
            .find(|item| matches!(item.geometry, Geometry::Scaled { .. }))
            .expect("the brace survives its hidden carrier staff");
        let (_, y0, _, y1) = brace.bbox(&out).expect("a brace box");
        let top = system.y + system.staff_offsets[0];
        let bottom = system.y + system.staff_offsets[1] + staffs[2].height();
        assert!((y0 - top).abs() <= SP / 8, "brace top {y0} != {top}");
        assert!(
            (y1 - bottom).abs() <= SP / 8,
            "brace bottom {y1} != {bottom}"
        );

        // A group with no visible staff keeps no symbol at all.
        let hidden = condensed_system(&staffs, vec![3]);
        let mut out = DisplayList::new(0);
        place_brackets(&mut out, &staffs, &hidden.visible_staves, &hidden, 20 * SP);
        assert_eq!(out.count(ItemKind::Bracket), 0);
    }

    #[test]
    fn a_group_narrowed_to_one_visible_staff_draws_no_bracket() {
        // `createBracket` (`systemlayout.cpp:2398-2408`): after the group is
        // trimmed to the visible staves, a span of one is only kept when the
        // bracket was defined on that one staff (`bracketSpan() == span`) or
        // when a `alwaysShow…WhenEmptyStavesAreHidden` style asks for it (both
        // default false, `styledef.cpp:541-542`). A two-staff choir bracket
        // with one staff left therefore disappears, as in the PDF.
        let mut staffs = vec![staff(0, 0, 2, false), staff(0, 0, 1, false)];
        staffs[1].brackets.clear();
        let system = condensed_system(&staffs, vec![1]);
        let mut out = DisplayList::new(0);
        place_brackets(&mut out, &staffs, &system.visible_staves, &system, 20 * SP);
        assert_eq!(out.count(ItemKind::Bracket), 0);

        // A brace narrowed to one staff follows the same rule: MuseScore
        // hides staves individually (the choir PDF loses one staff of a
        // two-staff part), so a piano brace with one hand hidden goes too.
        let mut staffs = vec![staff(0, 1, 2, false), staff(0, 0, 1, false)];
        staffs[1].brackets.clear();
        let system = condensed_system(&staffs, vec![0]);
        let mut out = DisplayList::new(0);
        place_brackets(&mut out, &staffs, &system.visible_staves, &system, 20 * SP);
        assert_eq!(out.count(ItemKind::Bracket), 0);

        // Defined on a single staff: kept.
        let staffs = vec![staff(0, 0, 1, false)];
        let system = condensed_system(&staffs, vec![0]);
        let mut out = DisplayList::new(0);
        place_brackets(&mut out, &staffs, &system.visible_staves, &system, 20 * SP);
        assert_eq!(out.count(ItemKind::Bracket), 3);

        // Two visible staves: the span is still two, the bracket is kept.
        let mut staffs = vec![staff(0, 0, 2, false), staff(0, 0, 1, false)];
        staffs[1].brackets.clear();
        let system = condensed_system(&staffs, vec![0, 1]);
        let mut out = DisplayList::new(0);
        place_brackets(&mut out, &staffs, &system.visible_staves, &system, 20 * SP);
        assert_eq!(out.count(ItemKind::Bracket), 3);
    }

    #[test]
    fn nested_brackets_survive_condensation_in_their_columns() {
        let mut carrier = staff(0, 1, 3, false);
        carrier.brackets.push(StaffBracket {
            kind: 0,
            span: 3,
            visible: true,
        });
        let mut staffs = vec![carrier, staff(0, 0, 1, false), staff(0, 0, 1, false)];
        for staff in staffs.iter_mut().skip(1) {
            staff.brackets.clear();
        }
        let system = condensed_system(&staffs, vec![1, 2]);
        let mut out = DisplayList::new(0);
        place_brackets(&mut out, &staffs, &system.visible_staves, &system, 20 * SP);
        // One brace glyph plus the square bracket's line and two hooks.
        assert_eq!(out.count(ItemKind::Bracket), 4);
        let scaled = out
            .items
            .iter()
            .find_map(|item| match item.geometry {
                Geometry::Scaled { x, .. } => Some(x),
                _ => None,
            })
            .expect("the brace");
        let square = out
            .items
            .iter()
            .find_map(|item| match item.geometry {
                Geometry::Rect { x, .. } if item.kind == ItemKind::Bracket => Some(x),
                _ => None,
            })
            .expect("the square bracket");
        assert!(
            square < scaled,
            "the outer column sits left of the inner one: {square} >= {scaled}"
        );
    }

    #[test]
    fn the_initial_bar_line_spans_every_visible_staff_of_the_system() {
        // `createSystemBeginBarLine` (`measurelayout.cpp:2846-2858`): the
        // count is the visible staves of the whole system, and every bar line
        // gets `setSpanStaff(true)`, whatever `barLineSpan` says. Two parts
        // without a bracket still get one stroke from top to bottom.
        let mut staffs = vec![staff(0, 0, 1, false), staff(1, 0, 1, false)];
        for staff in staffs.iter_mut() {
            staff.brackets.clear();
        }
        let system = system(2);
        let mut out = DisplayList::new(0);
        place_initial_barline(&mut out, &staffs, &system.visible_staves, &system, 20 * SP);
        assert_eq!(out.count(ItemKind::BarLine), 1);
        let (_, y0, _, y1) = out.items[0].bbox(&out).expect("a bar line box");
        assert_eq!(y0, system.y);
        assert_eq!(y1, system.y + 10 * SP + staffs[1].height());
    }

    #[test]
    fn a_single_unbracketed_staff_gets_no_initial_bar_line() {
        // `startBarlineSingle` is false by default (`styledef.cpp:152`) and
        // there is no bracket: the `n == 1` branch of
        // `createSystemBeginBarLine` draws nothing.
        let mut staffs = vec![staff(0, 0, 1, false)];
        staffs[0].brackets.clear();
        let system = system(1);
        let mut out = DisplayList::new(0);
        place_initial_barline(&mut out, &staffs, &system.visible_staves, &system, 20 * SP);
        assert_eq!(out.count(ItemKind::BarLine), 0);
    }

    #[test]
    fn a_single_staff_with_a_drawn_bracket_gets_an_initial_bar_line() {
        // `m->system()->brackets().size()` (`measurelayout.cpp:2858`): a
        // bracket defined on the only staff is kept (`bracketSpan() == span`,
        // `systemlayout.cpp:2398-2408`), so the bar line is drawn.
        let staffs = vec![staff(0, 0, 1, false)];
        let system = system(1);
        let mut out = DisplayList::new(0);
        place_initial_barline(&mut out, &staffs, &system.visible_staves, &system, 20 * SP);
        assert_eq!(out.count(ItemKind::BarLine), 1);
    }

    #[test]
    fn a_piano_with_one_hidden_staff_gets_no_initial_bar_line() {
        // A brace spanning two staves narrowed to one visible staff keeps no
        // symbol unless it was defined on that staff alone
        // (`createBracket`, `systemlayout.cpp:2398-2408`), and
        // `startBarlineSingle` is false: nothing is drawn, from either staff.
        for visible in [vec![0], vec![1]] {
            let mut staffs = vec![staff(0, 1, 2, false), staff(0, 0, 1, false)];
            // The brace belongs to the first staff only; the second one has no
            // bracket item of its own.
            staffs[1].brackets.clear();
            let system = condensed_system(&staffs, visible);
            let mut out = DisplayList::new(0);
            place_initial_barline(&mut out, &staffs, &system.visible_staves, &system, 20 * SP);
            assert_eq!(out.count(ItemKind::BarLine), 0);
        }
    }

    #[test]
    fn a_zero_line_staff_splits_the_initial_bar_line() {
        // A zero-line carrier (LilyPond `ChordNames` without a `Staff`) has
        // no bar line: the spanning stroke is clipped to the runs of staves
        // that have lines, never drawn twice over the same run.
        let mut staffs = vec![
            staff(0, 0, 1, false),
            staff(1, 0, 1, false),
            staff(2, 0, 1, false),
        ];
        for staff in staffs.iter_mut() {
            staff.brackets.clear();
        }
        staffs[1].lines = 0;
        let system = system(3);
        let mut out = DisplayList::new(0);
        place_initial_barline(&mut out, &staffs, &system.visible_staves, &system, 20 * SP);
        assert_eq!(out.count(ItemKind::BarLine), 2);
        let (_, y0, _, y1) = out.items[0].bbox(&out).expect("the upper run");
        assert_eq!(y0, system.y);
        assert_eq!(y1, system.y + staffs[0].height());
        let (_, y0, _, y1) = out.items[1].bbox(&out).expect("the lower run");
        assert_eq!(y0, system.y + 20 * SP);
        assert_eq!(y1, system.y + 20 * SP + staffs[2].height());
    }
}
