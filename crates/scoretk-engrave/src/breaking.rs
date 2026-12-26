// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/systemlayout.cpp:95-225, 459-489`
// (`SystemLayout::collectSystem`, `shouldBeJustified`) and
// `pagelayout.cpp:119-265` (`PageLayout::collectPage`) of MuseScore Studio
// 4.7.4 (tag v4.7.4), Copyright (C) MuseScore Limited and others, modified
// (rewritten in Rust) in 2026. The `Measure`/`System` DOM is replaced by
// compact atoms: no drawing object is built while breaking lines or pages.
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

//! Line and page breaking on atoms only (plan §4, stage 2).

use alloc::vec::Vec;

use crate::header_layout::HeaderStyle;
use crate::layout::PageSpec;
use crate::MeasureAtom;

/// Squeezability floor: a system may be compressed (scale < 1024) only
/// down to this fraction of its duration spring. Applies only to the last
/// measure of the piece joining the previous system (a deliberate departure
/// from MuseScore, which never accepts overflow at collection except via
/// `squeezeSystemToFit` on single-measure systems). Each span first keeps its
/// incompressible demand (`MeasureAtom::segment_minima`: note collisions and
/// lyrics, `horizontalspacing.cpp:1216-1266`); only the spring beyond it is
/// scaled. The fixed part plus those minima must still fit
/// (`fixed_total <= printable`) and the scale needed on the springs
/// `raw = available*1024/spring_sum` must stay `>= 768`.
const SQUEEZE_FLOOR: i32 = 768;

/// One system, described entirely by atom indices and one scale factor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemPlan {
    /// Index of the first measure atom of the system.
    pub first: usize,
    /// Number of measure atoms in the system.
    pub count: usize,
    /// True when this system opens the score or follows a section break.
    /// // Port of `LayoutContext::firstSystem()` (`layoutcontext.h:293`,
    /// `systemlayout.cpp:113,122`): `firstSystem()` stays true for the first
    /// system of the score and is set again on the system after a measure
    /// carrying a section break. Long names, the first-system indentation
    /// and `dontHideStavesInFirstSystem` follow it (`systemlayout.cpp:115,
    /// :119,:133,:385,:2115`).
    pub first_system: bool,
    /// Stretch applied to the duration spring of chord/rest segments; 1024
    /// means natural width. Below 1024 only when the system had to be
    /// compressed (`squeezeSystemToFit`, see `min_scale`).
    pub scale: i32,
    /// Scale applied to the incompressible minimum of chord/rest segments
    /// when even a zero spring does not fit, 1024 meaning intact. // Port of
    /// the second loop of `HorizontalSpacing::squeezeSystemToFit`
    /// (`horizontalspacing.cpp:160-182`): once stretch and shape padding are
    /// exhausted, MuseScore shrinks every chord/rest segment itself
    /// (`segment.setWidth(w * widthReduction)`), fixed segments excluded.
    pub min_scale: i32,
    /// Width the measures of a justified system add up to, to the unit
    /// (`crate::justify`); `None` for a system left at its natural width or
    /// overflowing.
    pub justify_to: Option<i32>,
    /// Distance of the system's top staff line from the page top.
    pub y: i32,
    /// Page that holds this system (0-based).
    pub page: usize,
    /// Height of all staves of the system, top line to bottom line.
    /// `SystemLayout::setSystemHeight` uses the last `SysStaff` bbox bottom
    /// (`systemlayout.cpp:2583`), so this excludes anything drawn below the
    /// last staff, such as lyrics.
    pub height: i32,
    /// Distance from the bottom line of the last visible staff down to the
    /// lowest ink of the system, lyrics included. MuseScore's `minBottom` is
    /// added to the height both when deciding whether the next system still
    /// fits (`pagelayout.cpp:257`, `:267`) and when sizing the page
    /// (`pagelayout.cpp:394`, `debugpaint.cpp:174`). It is measured from the
    /// south skyline, which contains the lyric shapes (`lyricslayout.cpp:733,
    /// :739`), never from an arbitrary margin. Zero until the skyline pass.
    pub min_bottom: i32,
    /// Distance from the top line of the first visible staff up to the
    /// highest ink of the system (rehearsal and repeat marks, tempo text,
    /// dynamics above the staff…). // Port of `System::minTop()`
    /// (`dom/system.cpp:909-918`): `-firstVisibleSysStaff->skyline().north().max()`,
    /// never negative. `PageLayout::collectPage` (`pagelayout.cpp:196-201`)
    /// places the first system of a page at
    /// `max(staffUpperBorder, minTop())` below the top margin. Zero until
    /// the skyline pass.
    pub min_top: i32,
    /// A `<LayoutBreak>` page ends the page after this system
    /// (`pagelayout.cpp:246,266`). Set from the last measure atom of the
    /// system; ignored in Verovio's `breaks: "auto"` mode.
    pub page_break: bool,
    /// Top-line y of each **visible** staff, relative to `y` (the first
    /// visible staff's top line), indexed like `visible_staves`.
    pub staff_offsets: Vec<i32>,
    /// Staves that take part in this system's vertical spacing, in visual
    /// order. // Port of `SystemLayout::layoutSystem`'s `visibleStaves`
    /// (`systemlayout.cpp:2472-2483`): MuseScore keeps only staves with
    /// `Staff::show() && SysStaff::show()`, gives the others an empty bbox,
    /// measures distances only between adjacent visible staves
    /// (`:2499-2579`) and sets the system height from the last visible one
    /// (`:2583`). Decided once here, so skylines, page filling and drawing all
    /// agree on the same subset.
    pub visible_staves: Vec<usize>,
}

/// [`collect_systems_leading`] for atoms without horizontal frames.
#[cfg(test)]
fn collect_systems(
    atoms: &[MeasureAtom],
    headers: &[i32],
    spec: &PageSpec,
    staffs: &[crate::staffs::StaffInfo],
    ignore_encoded_breaks: bool,
) -> Vec<SystemPlan> {
    let mut leads = alloc::vec![0; atoms.len()];
    collect_systems_leading(
        atoms,
        headers,
        spec,
        staffs,
        ignore_encoded_breaks,
        &mut leads,
    )
}

/// // Port of `SystemLayout::collectSystem` (`:206-225`): append measures
/// until the system's natural width exceeds the printable width, or a line
/// break ends it. At least one measure is kept even if it is too wide.
/// `shouldBeJustified` (`:459-489`) leaves the last system unstretched when
/// it fills less than `lastSystemFillLimit` of the page width and no further
/// measure follows.
///
/// `headers` gives, per measure, the width of the clef/key header generated
/// when that measure opens a system (the widest staff, as `align_headers`
/// makes every staff carry the same one). The measure that opens a system is
/// measured *with* its generated header and every following measure
/// *without* one, exactly like MuseScore's sequential loop:
/// `MeasureLayout::addSystemHeader` (`measurelayout.cpp:2680-2745`) is called
/// on `m->isFirstInSystem()` before `HorizontalSpacing::
/// updateSpacingForLastAddedMeasure` (`systemlayout.cpp:161-178`), and
/// `MeasureLayout::removeSystemHeader` (`measurelayout.cpp:2746-2775`) on the
/// others. Deciding the header together with the break avoids the
/// oscillation of a fixed-point pass: a header that pushes a measure to the
/// next system must not stay on the measure it left behind.
fn collect_systems_leading(
    atoms: &[MeasureAtom],
    headers: &[i32],
    spec: &PageSpec,
    staffs: &[crate::staffs::StaffInfo],
    ignore_encoded_breaks: bool,
    leads: &mut [i32],
) -> Vec<SystemPlan> {
    let mut systems = Vec::new();
    let mut first = 0;
    // Index of a measure whose leading frame already stayed at the end of the
    // previous system.
    let mut frame_taken = usize::MAX;
    while first < atoms.len() {
        // `collectSystem` (`systemlayout.cpp:109-122`) sets `firstSystem` for
        // the system it is about to build from the preceding measure's
        // `sectionBreak()` (the first system starts with the context default
        // `true`, `layoutcontext.h:293`). Encoded breaks ignored by the
        // caller (Verovio `breaks: "auto"`) do not open a section.
        let first_system = first == 0 || (atoms[first - 1].section_break && !ignore_encoded_breaks);
        // The same left indent the page pass uses: instrument names and
        // brackets shorten the printable width of every system
        // (`systemlayout.cpp:2082-2127`), with the first-system indentation
        // applied when `firstSystem()` is true (`:115-117, :2115`).
        let indent =
            crate::decor::system_left_indent_at(spec, staffs, first_system, atoms[first].ordinal);
        let printable = spec.printable_width - indent;
        let mut count = 0;
        let mut width = 0;
        let mut fixed_extra = 0;
        let mut minimum_sum = 0;
        let mut stretch_sum = 0;
        // The generated header takes over a key signature standing at the
        // start of the measure that opens the system.
        let opening = atoms[first].start_key.filter(|_| first > 0).map(|key| {
            let mut atom = atoms[first].clone();
            crate::system_header::drop_start_key(&mut atom, key.segment);
            atom
        });
        while first + count < atoms.len() {
            let atom = match &opening {
                Some(opening) if count == 0 => opening,
                _ => &atoms[first + count],
            };
            // A frame is a measure base of its own (`collectSystem`,
            // `systemlayout.cpp:165-206`): in front of the next measure it
            // stays in this system if it fits, even when that measure does
            // not; after a break it opens the next system.
            let previous_break = count > 0
                && (atoms[first + count - 1].line_break
                    || atoms[first + count - 1].page_break
                    || atoms[first + count - 1].section_break)
                && !ignore_encoded_breaks;
            let frame = if frame_taken == first + count
                || (count == 0 && first_system && spec.drops_opening_indent(staffs))
            {
                0
            } else {
                atom.frame_before
            };
            if count > 0 && frame > 0 {
                if previous_break || width + frame > printable {
                    break;
                }
                width += frame;
                fixed_extra += frame;
                frame_taken = first + count;
            }
            let inside = count > 0 && frame > 0;
            // // Port of `SystemLayout::collectSystem` (`systemlayout.cpp:
            // 153-225`): append measures until the measured width reaches
            // the printable width. The former 3/5 discount for multi-staff
            // measures packed too many measures into a system; with the
            // justification solved from real segment widths (§15.1) the
            // full atom width can be used here.
            // The natural spring widths are the widths MuseScore measures
            // while collecting a system (`horizontalspacing.cpp:730-745,
            // :47-89`); justification only redistributes them afterwards.
            //
            // The first measure of the score already carries its own header
            // from the atom pass, so only a system opening later gets the
            // generated one; a measure that does not open the system is
            // measured without any header (`removeSystemHeader`).
            let header = if count == 0 {
                if first > 0 {
                    headers.get(first).copied().unwrap_or(0)
                } else {
                    0
                }
            } else {
                // The measure after a frame draws clef and key again
                // (`systemlayout.cpp:210-215`, `addSystemHeader`).
                if inside && atom.frame_header {
                    headers.get(first + count).copied().unwrap_or(0) - atom.header_width
                } else {
                    -atom.header_width
                }
            };
            // A leading frame is part of the system it opens.
            let lead = if count == 0 { frame } else { 0 };
            // The end bar line is a rigid part of the measure; a start repeat
            // here takes over the previous measure's plain one.
            let mut bar = crate::barline_width::width(atom.end_bar, &atom.bar_style);
            if count > 0 && !inside {
                let previous = atoms[first + count - 1].end_bar;
                let style = &atom.bar_style;
                bar -= crate::barline_width::width(previous, style)
                    - crate::barline_width::end_width(previous, atom.start_bar, style);
            }
            let end_bar_width = crate::barline_width::width(atom.end_bar, &atom.bar_style);
            let (_, min_extra) = crate::min_measure_width::needed_width(
                atom,
                spec,
                header.max(0),
                header > 0,
                printable,
                end_bar_width,
            );
            let break_width = lead + atom.width + bar + header + min_extra + atom.frame_after;
            // Verovio's `breaks: "auto"` discards encoded `<print
            // new-system>`/`<print new-page>` and fills each system to the
            // printable width. The default keeps MuseScore's encoded breaks.
            let encoded_break = count > 0
                && (atoms[first + count - 1].line_break
                    || atoms[first + count - 1].page_break
                    || atoms[first + count - 1].section_break)
                && !ignore_encoded_breaks;
            // Squeezability: only the LAST measure of the piece may join the
            // previous system by slight compression (deliberate departure from
            // MuseScore, which cuts as soon as `curSysWidth > targetSystemWidth`,
            // `systemlayout.cpp:206`). The fixed part and the spans'
            // incompressible minima must still fit, and the scale needed on
            // the remaining springs must stay `>= SQUEEZE_FLOOR`: a measure
            // that only fits by crushing the lyrics does not join.
            // A candidate last measure also carries its courtesy signs,
            // removed again when another measure joins (`systemlayout.cpp:
            // 176-190, 225-240`).
            let tail = crate::courtesy::system_end_extra(atom);
            let over = width + break_width + tail > printable;
            let (fixed, minimum, spring) = crate::layout::stretch_budget(atom);
            let proj_fixed_extra =
                fixed_extra + (fixed + header).max(0) + bar + lead + atom.frame_after;
            let proj_minimum_sum = minimum_sum + minimum;
            let proj_stretch_sum = stretch_sum + spring;
            let proj_available = printable - proj_fixed_extra - proj_minimum_sum - tail;
            let last_measure = first + count == atoms.len() - 1;
            // Screen and host-size pages keep the historical squeeze; print
            // pages follow MuseScore (`systemlayout.cpp:206`): cut as soon as
            // the width exceeds, never compress the last measure into the
            // previous system.
            let squeezable = spec.squeeze_last_measure
                && last_measure
                && proj_available >= 0
                && proj_stretch_sum > 0
                && proj_available * 1024 / proj_stretch_sum >= SQUEEZE_FLOOR;
            if count > 0 && (encoded_break || (over && !squeezable)) {
                break;
            }
            // Recorded for `shared_measures`; a frame left at the end of the
            // previous system takes no room here.
            leads[first + count] = if count == 0 { lead } else { frame };
            fixed_extra = proj_fixed_extra;
            minimum_sum = proj_minimum_sum;
            stretch_sum = proj_stretch_sum;
            width += break_width;
            count += 1;
            // `collectSystem` (`systemlayout.cpp:252-262`): `lineBreak =
            // pageBreak || lineBreak || sectionBreak`.
            if (atom.line_break || atom.page_break || atom.section_break) && !ignore_encoded_breaks
            {
                break;
            }
        }
        let tail = crate::courtesy::system_end_extra(&atoms[first + count - 1]);
        width += tail;
        fixed_extra += tail;
        // // Port of `SystemLayout::shouldBeJustified`
        // (`systemlayout.cpp:459-489`): a system whose natural width is
        // below `lastSystemFillLimit` of the target width is justified
        // **only when a measure follows it**. A short final system — e.g.
        // `copypaste_parts`'s last system with one whole-measure rest —
        // stays at its natural width. Step 7 justified it unconditionally,
        // a regression from eng2b; `testNoteheads2`'s final system fills
        // more than 0.3 and is still justified.
        // `curSysWidth` starts at `system->leftMargin()`
        // (`horizontalspacing.cpp:62-63`, `:79-89`) and
        // `targetSystemWidth` is the whole `pagePrintableWidth`
        // (`systemlayout.cpp:136-138`), so the fill ratio includes the
        // left indent while the measure widths alone are compared against
        // `printable` above.
        let is_last = first + count >= atoms.len();
        let fill = (width + indent) * 1024 / spec.printable_width.max(1);
        // A LilyPond source replaces that rule: every system is justified
        // unless ragged, a ragged one only being squeezed when overfull.
        let ragged = spec
            .ragged_lines
            .is_some_and(|lines| lines.is_ragged(first == 0, is_last));
        // `shouldBeJustified` (`systemlayout.cpp:459-489`): below
        // `lastSystemFillLimit`, a system whose last measure carries a
        // section break is not justified even when a measure follows it
        // (`:469-471`: `if (lm && lm->sectionBreak()) lastMb = nullptr;`).
        let ends_section = atoms[first + count - 1].section_break && !ignore_encoded_breaks;
        let justify = spec.ragged_lines.is_some()
            || !((is_last || ends_section) && fill < spec.last_system_fill_limit);
        let available = (printable - fixed_extra).max(0);
        let span_total = minimum_sum + stretch_sum;
        // A system is overfull when its measure grid passes the printable
        // width, the same test the collection loop above uses to break. Only
        // then does MuseScore squeeze it: `SystemLayout` calls
        // `squeezeSystemToFit` whenever `curSysWidth > targetSystemWidth`
        // (`systemlayout.cpp:414-417`). Systems that already fit keep their
        // natural or justified width.
        let overfull = width > printable;
        // Headers and fixed parts alone may fill the page: such a system is
        // squeezed to the maximum like any other overfull one, not left at
        // its natural width. A multi-measure rest keeps its width.
        let no_room = overfull
            && available == 0
            && !atoms[first..first + count]
                .iter()
                .any(|atom| atom.mm_rest_count > 1 || atom.mm_rest_one);
        let (scale, min_scale) = if justify && span_total > 0 && (available > 0 || no_room) {
            // `stretchSegmentsToWidth` (`horizontalspacing.cpp:1087-1111`):
            // the force fills the space left by fixed headers and minimum
            // shape widths. Solving it against the measured natural segment
            // widths, rather than `3.5 sp * spring`, keeps a short or dotted
            // note from stretching the system past the right margin.
            //
            // MuseScore only ever *stretches* a spring here (`force >
            // spring.preTension`, `:1107-1110`); an overfull system has
            // already gone through `squeezeSystemToFit` (`systemlayout.cpp:
            // 414-417`), so it never reaches this force at its natural width.
            if available >= span_total {
                // Enough room: justify the whole span, exactly as before.
                (available * 1024 / span_total, 1024)
            } else if is_last && count > 1 {
                // Deliberate departure for the squeezed last measure (see
                // collection above): the spring gives, but never below a
                // span's incompressible demand (`MeasureAtom::segment_minima`)
                // nor below `SQUEEZE_FLOOR`.
                let spring_scale = if stretch_sum > 0 && available >= minimum_sum {
                    (available - minimum_sum) * 1024 / stretch_sum
                } else {
                    0
                };
                if spring_scale >= SQUEEZE_FLOOR {
                    (spring_scale, 1024)
                } else {
                    (1024, 1024)
                }
            } else if overfull {
                // // Port of `HorizontalSpacing::squeezeSystemToFit`
                // (`horizontalspacing.cpp:135-182`), first loop (`:150-158`):
                // reduce the duration stretch alone, down to zero at most.
                if available >= minimum_sum {
                    let spring_scale = if stretch_sum > 0 {
                        (available - minimum_sum) * 1024 / stretch_sum
                    } else {
                        0
                    };
                    (spring_scale.max(0), 1024)
                } else {
                    // First loop exhausted ("Things don't fit without
                    // collisions, so give up and allow collisions", `:160`):
                    // // Port of the second loop (`:160-182`), which shrinks
                    // every chord/rest segment itself, fixed segments
                    // excluded. Reduce the note minima by the same factor,
                    // with no spring left. Deliberate departure: the text
                    // part of the minimum (`MeasureAtom::segment_text_minima`)
                    // never gives, so two syllables or two chord names never
                    // touch; the system overflows the page instead.
                    // `available < minimum_sum` here, so the latter is positive.
                    let min_scale = (available * 1024 / minimum_sum).max(0);
                    (0, min_scale)
                }
            } else {
                (1024, 1024)
            }
        } else {
            (1024, 1024)
        };
        let scale = if ragged { scale.min(1024) } else { scale };
        // The force reaches the target width, except where a floor stops it
        // (`SQUEEZE_FLOOR`, a spring already at zero, a ragged cap).
        let reaches_target = justify
            && span_total > 0
            && available > 0
            && min_scale == 1024
            && if available >= span_total {
                !ragged
            } else {
                scale < 1024 && available >= minimum_sum
            };
        systems.push(SystemPlan {
            // A trailing frame takes its room after the last measure.
            justify_to: reaches_target.then(|| {
                let trailing: i32 = atoms[first..first + count]
                    .iter()
                    .map(|atom| atom.frame_after)
                    .sum();
                printable - trailing
            }),
            first,
            count,
            first_system,
            scale,
            min_scale,
            y: 0,
            page: 0,
            height: 0,
            min_bottom: 0,
            min_top: 0,
            page_break: atoms[first + count - 1].page_break && !ignore_encoded_breaks,
            staff_offsets: alloc::vec![0],
            visible_staves: alloc::vec![0],
        });
        first += count;
    }
    systems
}

/// Decides once which staves of a system are shown.
/// Port of MuseScore `SystemLayout::hideEmptyStaves`
/// (`systemlayout.cpp:695-744`): staves empty for the system are hidden,
/// except the first system when `dontHideStavesInFirstSystem` is true
/// (`globalHideIfEmpty`, :710-711). When the whole system ends up empty,
/// MuseScore first unhides staves with `showIfEntireSystemEmpty` (:724-736),
/// then, if still empty, unhides only the first visible staff
/// (`:737-744`: "If there are no such staves, unhide the first one").
/// `showIfEntireSystemEmpty` is not modelled, so the fallback keeps the first
/// staff.
fn visible_staves(system: &SystemPlan, all: &[Vec<MeasureAtom>], spec: &PageSpec) -> Vec<usize> {
    if !spec.hide_empty_staves {
        return (0..all.len()).collect();
    }
    // `hideEmptyStaves(system, ctx, ctx.state().firstSystem())`
    // (`systemlayout.cpp:385`, `globalHideIfEmpty` at `:690-691`): the
    // exemption applies to the first system of every section.
    if spec.dont_hide_staves_in_first_system && system.first_system {
        return (0..all.len()).collect();
    }
    let kept: Vec<usize> = (0..all.len())
        .filter(|&index| {
            crate::atoms::staff_has_notes(&all[index], system.first, system.count)
                // `systemlayout.cpp:654-660`: a staff that receives moved
                // chords is not hidden.
                || crate::cross_staff::receives(all, index, system.first, system.count)
        })
        .collect();
    if kept.is_empty() {
        // `systemlayout.cpp:737-744`: keep only the first staff, not all.
        alloc::vec![0]
    } else {
        kept
    }
}

/// // Port of `PageLayout::collectPage` (`pagelayout.cpp:140-265`): systems
/// are placed from the top margin with `minDistance` between them
/// (`systemlayout.cpp:2900-2991`: 8.5 sp for one staff with no spacers) and
/// a page break once the next system would cross the bottom margin.
fn assign_pages(systems: &mut [SystemPlan], spec: &PageSpec) -> usize {
    if !spec.vertical_frames.is_empty() {
        return crate::vertical_frames::arrange(systems, spec, &[]);
    }
    let mut page = 0;
    // The first-page title frame (VBox + `frameSystemDistance`) precedes the
    // first system (`boxlayout.cpp`, `systemlayout.cpp:2900-2991`).
    let mut y = spec.margin_top + spec.title_frame_height;
    if spec.title_frame_height == 0 && !spec.screen {
        // `pagelayout.cpp:186-203`: without a frame, the first system of the
        // page clears `max(staffUpperBorder, minTop() [+ headerExtension +
        // padding])`. minTop() is zero before the skyline pass; `repaginate`
        // applies the measured value. Screen geometries and the horizontal
        // mode keep their top (client contract).
        let extra = if spec.header_footer.is_some() {
            spec.header_extra(0)
        } else {
            0
        };
        y += spec.staff_upper_border.max(extra);
    }
    // `pagelayout.cpp:139`: `endY = page->height() - page->bm()`, less the
    // footer extension and padding (`:258-272`).
    let mut bottom = spec.page_bottom(page);
    let forced: alloc::vec::Vec<bool> = systems.iter().map(|system| system.page_break).collect();
    for (index, system) in systems.iter_mut().enumerate() {
        let mut distance = if system.y == 0 && system.first == 0 {
            0
        } else {
            spec.min_system_distance
        };
        // A system's bottom is its staff height plus the ink below the last
        // staff (`pagelayout.cpp:257,394`): lyrics of the last verse must not
        // be pushed past the bottom margin. `pagelayout.cpp:262` reserves
        // `max(minBottom, staffLowerBorder)`, not their sum. The clearance is
        // used for the fit test only; the advance is `y += distance; y +=
        // height` (`pagelayout.cpp:204-211`), with no minBottom in the spacing.
        let clearance = system.min_bottom.max(spec.staff_lower_border);
        // An explicit page break ends the page after the *previous* system,
        // so the next system starts a new one even if it would still fit
        // (`pagelayout.cpp:246,266`).
        if (forced[index.saturating_sub(1)] || y + distance + system.height + clearance >= bottom)
            && index > 0
            && system.first > 0
        {
            page += 1;
            bottom = spec.page_bottom(page);
            // // Port of `pagelayout.cpp:179,196-201`: the first system of a
            // page starts below `staffUpperBorder`, and no system distance is
            // added above it. A header adds its extension and padding to the
            // top ink (`:199-201`).
            let top = if spec.header_footer.is_some() {
                spec.staff_upper_border
                    .max(system.min_top + spec.header_extra(page))
            } else {
                spec.staff_upper_border
            };
            y = spec.margin_top + top;
            distance = 0;
        }
        y += distance;
        system.y = y;
        system.page = page;
        y += system.height;
    }
    page + 1
}

/// // Port of `PageLayout::collectPage`'s page-break loop
/// (`pagelayout.cpp:140-265`): decide whether the next system still fits
/// using the *measured* distance from the skyline pass and the system's
/// actual height, not the nominal style distance. Page breaks stay honest:
/// a system moved to a new page starts below `staffUpperBorder`.
pub fn repaginate(systems: &mut [SystemPlan], spec: &PageSpec) {
    if systems.is_empty() {
        return;
    }

    let gaps: alloc::vec::Vec<i32> = systems
        .windows(2)
        .map(|pair| (pair[1].y - pair[0].y - pair[0].height).max(spec.min_system_distance))
        .collect();
    // `pagelayout.cpp:139,264`: the page ends at its bottom margin, and the
    // fit test reserves `max(minBottom, staffLowerBorder)` below the incoming
    // system (`:262`).
    if !spec.vertical_frames.is_empty() {
        crate::vertical_frames::arrange(systems, spec, &gaps);
        return;
    }
    let forced: alloc::vec::Vec<bool> = systems.iter().map(|system| system.page_break).collect();
    let mut page = 0;
    let mut bottom = spec.page_bottom(page);
    // Keep the first system where the skyline pass put it: the distance below
    // the title frame already includes the top staff's north skyline
    // (`systemlayout.cpp:2906-2913`). Without a frame, the top margin is the
    // floor and the north skyline can still push the system down
    // (`pagelayout.cpp:196-201`). A header adds its extension and padding
    // (`:199-201`). Page 0 follows the same rule as the following pages when
    // there is no title frame (`pagelayout.cpp:186-203`); screen and
    // one-system-per-page keep the previous top.
    let extra = if spec.header_footer.is_some() {
        spec.header_extra(0)
    } else {
        0
    };
    let first_top = if spec.title_frame_height == 0 && !spec.screen {
        spec.staff_upper_border.max(systems[0].min_top + extra)
    } else {
        systems[0].min_top + extra
    };
    let mut y = systems[0].y.max(spec.margin_top + first_top);
    for (index, system) in systems.iter_mut().enumerate() {
        if index > 0 {
            let mut gap = gaps[index - 1];
            let extent = system.height + system.min_bottom.max(spec.staff_lower_border);
            if forced[index - 1] || y + gap + extent >= bottom {
                page += 1;
                bottom = spec.page_bottom(page);
                // A page starts at its top border: the system distance only
                // separates systems that share a page. // Port of
                // `PageLayout::collectPage` (`pagelayout.cpp:196-201`):
                // `distance = max(staffUpperBorder, curSystem->minTop())`,
                // where `minTop()` is the highest ink above the top staff
                // (`dom/system.cpp:909-918`).
                let top = if spec.header_footer.is_some() {
                    spec.staff_upper_border
                        .max(system.min_top + spec.header_extra(page))
                } else {
                    spec.staff_upper_border.max(system.min_top)
                };
                y = spec.margin_top + top;
                gap = 0;
            }
            y += gap;
        }
        system.y = y;
        system.page = page;
        y += system.height;
    }
}

/// Computes the systems and pages, together with the atoms augmented with
/// the clef/key headers generated at every system start.
///
/// // Port of `measurelayout.cpp:2530-2590, 2597-2660`: `genClef`/`genKeysig`
/// add header segments to the first measure of a system before spacing, so
/// adding them changes the natural width and can move a break. Iterate until
/// the break pattern is stable (one pass is enough for ordinary scores).
/// One measure as seen by the breaking pass: the largest width and spring
/// over all staves at each segment, as `HorizontalSpacing` visits a segment
/// once for the whole system (`horizontalspacing.cpp:47-89, 262-327`).
fn merged_measure(all: &[Vec<MeasureAtom>], measure: usize) -> MeasureAtom {
    let mut merged = all[0][measure].clone();
    // `shared_measures` gives a segment a spring when *any* staff has a
    // chord/rest there. Keep the union for the breaking budget too.
    merged.events.clear();
    for atoms in all {
        merged.events.extend(atoms[measure].events.iter().cloned());
    }
    for atoms in all.iter().skip(1) {
        let atom = &atoms[measure];
        if atom.width > merged.width {
            merged.segment_bases = atom.segment_bases.clone();
        }
        // `shared_measures` adopts the widest base of every segment over all
        // staves. The merged atom used for breaking must budget that same
        // grid, otherwise the justification target is too small for it.
        for (index, base) in merged.segment_bases.iter_mut().enumerate() {
            *base = all
                .iter()
                .filter_map(|atoms| atoms[measure].segment_bases.get(index))
                .copied()
                .max()
                .unwrap_or(*base);
        }
        // A demand stated by any staff is incompressible for the system: the
        // grid is shared, so take the largest minimum of every span, like the
        // bases above.
        merged.segment_minima = (0..merged.segment_bases.len())
            .map(|index| {
                all.iter()
                    .filter_map(|atoms| atoms[measure].segment_minima.get(index))
                    .copied()
                    .max()
                    .unwrap_or(0)
            })
            .collect();
        merged.segment_stretch = (0..merged.segment_bases.len())
            .map(|index| {
                all.iter()
                    .filter_map(|atoms| atoms[measure].segment_stretch.get(index))
                    .copied()
                    .max()
                    .unwrap_or(0)
            })
            .collect();
        merged.segment_text_minima = (0..merged.segment_bases.len())
            .map(|index| {
                all.iter()
                    .filter_map(|atoms| atoms[measure].segment_text_minima.get(index))
                    .copied()
                    .max()
                    .unwrap_or(0)
            })
            .collect();
        merged.width = merged.width.max(atom.width);
        merged.spring = merged.spring.max(atom.spring);
        merged.start_bar.0 = merged.start_bar.0.max(atom.start_bar.0);
        merged.end_bar.0 = merged.end_bar.0.max(atom.end_bar.0);
        merged.line_break |= atom.line_break;
        merged.page_break |= atom.page_break;
        merged.section_break |= atom.section_break;
        merged.header_width = merged.header_width.max(atom.header_width);
        merged.start_key = merged.start_key.or(atom.start_key);
        merged.start_repeat_chord_x = merged.start_repeat_chord_x.max(atom.start_repeat_chord_x);
        merged.trailer = atom.trailer;
        merged.end_clef = merged.end_clef.or(atom.end_clef);
        merged.hidden_clef = merged.hidden_clef.or(atom.hidden_clef);
        merged.min_measure = match (merged.min_measure, atom.min_measure) {
            (Some(previous), Some(info)) => Some(previous.merge(info)),
            (None, info) | (info, None) => info,
        };
    }
    merged
}

fn merged_score(all: &[Vec<MeasureAtom>]) -> Vec<MeasureAtom> {
    (0..all[0].len())
        .map(|measure| merged_measure(all, measure))
        .collect()
}

/// Gives every staff of a system the same header width, the maximum of the
/// per-staff generated clef/key widths (`measurelayout.cpp:2530-2660`).
fn align_headers(all: &mut [Vec<MeasureAtom>], first: usize) {
    let common = all
        .iter()
        .map(|atoms| atoms[first].header_width)
        .max()
        .unwrap_or(0);
    // The KeySig segment is shared by every staff: its x is the largest
    // clef → key position over all staves (`HorizontalSpacing::
    // minHorizontalDistance(HeaderClef, KeySig)`,
    // `horizontalspacing.cpp:1294-1342`, `paddingtable.cpp:124`). A staff
    // with a wider clef (bass vs treble) therefore still draws its key at
    // the same x as the others.
    let common_key_x = all
        .iter()
        .filter_map(|atoms| {
            atoms[first].events.iter().find_map(|event| {
                (event.segment == u16::MAX
                    && matches!(event.kind, crate::atoms::AtomKind::KeySig { .. }))
                .then_some(event.x)
            })
        })
        .max();
    for atoms in all.iter_mut() {
        let atom = &mut atoms[first];
        if let Some(common_key_x) = common_key_x {
            for event in &mut atom.events {
                if event.segment == u16::MAX
                    && matches!(event.kind, crate::atoms::AtomKind::KeySig { .. })
                {
                    event.x = common_key_x;
                }
            }
        }
        let delta = common - atom.header_width;
        if delta == 0 {
            continue;
        }
        atom.header_width = common;
        atom.width += delta;
        for base in &mut atom.segment_bases {
            *base += delta;
        }
        for event in &mut atom.events {
            if event.segment != u16::MAX {
                event.x += delta;
            }
        }
    }
}

pub fn compute_with_atoms(
    all: &[Vec<MeasureAtom>],
    spec: &PageSpec,
    staffs: &[crate::staffs::StaffInfo],
    ignore_encoded_breaks: bool,
) -> (Vec<SystemPlan>, Vec<Vec<MeasureAtom>>) {
    // Generated header of every measure if it opened a system, widest staff
    // at each measure: `addSystemHeader` runs for every staff
    // (`measurelayout.cpp:2680-2745`) and `align_headers` gives them all the
    // same width afterwards. A measure opening with a start repeat needs the
    // header-width plus the start-repeat bar line position
    // (`horizontalspacing.cpp:1348-1362`).
    let start_repeat_style = crate::start_repeat::StartRepeatStyle::from_page(spec);
    let header_style = HeaderStyle::from_page(spec);
    let shape_style = crate::header_gap::ShapeStyle::from_page(spec);
    let all_visible: Vec<usize> = (0..all.len()).collect();
    let default_begin_bar = crate::decor::initial_barline_drawn(staffs, &all_visible);
    let headers: Vec<i32> = (0..all[0].len())
        .map(|measure| {
            crate::start_repeat::opening_width(
                all,
                measure,
                start_repeat_style,
                &header_style,
                &shape_style,
                default_begin_bar,
            )
            .unwrap_or_else(|| {
                let sources: Vec<&crate::atoms::MeasureAtom> =
                    all.iter().map(|atoms| &atoms[measure]).collect();
                crate::header_gap::prepare_system_headers(
                    &sources,
                    &header_style,
                    &shape_style,
                    default_begin_bar,
                )
                .iter()
                .map(|prepared| prepared.shift + prepared.chord_extra)
                .max()
                .unwrap_or(0)
            })
        })
        .collect();
    // // Port of `SystemLayout::collectSystem` (`systemlayout.cpp:153-225`):
    // one sequential pass, with the header of a measure included exactly when
    // that measure opens the system being measured. No fixed-point pass is
    // needed: the decision is made while the system is built, so a measure
    // that is pushed to the next system cannot leave its header behind.
    let mut leads = alloc::vec![0; all[0].len()];
    let mut systems = collect_systems_leading(
        &merged_score(all),
        &headers,
        spec,
        staffs,
        ignore_encoded_breaks,
        &mut leads,
    );
    let system_visible: Vec<Vec<usize>> = systems
        .iter()
        .map(|system| visible_staves(system, all, spec))
        .collect();
    let mut augmented = all.to_vec();
    for atoms in &mut augmented {
        for (atom, &lead) in atoms.iter_mut().zip(&leads) {
            atom.frame_lead = lead;
        }
    }
    for (system_index, system) in systems.iter().enumerate() {
        // Clef and key again after a frame standing inside the system
        // (`systemlayout.cpp:210-215`).
        let begin_bar = crate::decor::initial_barline_drawn(staffs, &system_visible[system_index]);
        for measure in system.first + 1..system.first + system.count {
            if leads[measure] == 0 || !all[0][measure].frame_header {
                continue;
            }
            let sources: Vec<&crate::atoms::MeasureAtom> =
                all.iter().map(|atoms| &atoms[measure]).collect();
            let prepared = crate::header_gap::prepare_system_headers(
                &sources,
                &header_style,
                &shape_style,
                begin_bar,
            );
            for (staff, atoms) in augmented.iter_mut().enumerate() {
                if let Some(prepared) = prepared.get(staff) {
                    if all.get(staff).is_some() {
                        atoms[measure] = all[staff][measure].with_prepared_header(prepared);
                        atoms[measure].frame_lead = leads[measure];
                    }
                }
            }
            align_headers(&mut augmented, measure);
            crate::start_repeat::adjust_system_opening(&mut augmented, measure, start_repeat_style);
        }
        if system.first > 0 && system.first < all[0].len() {
            // Each staff keeps its own clef/key header, built from its
            // own default clef and key (`measurelayout.cpp:2530-2660`).
            let start_key = all
                .iter()
                .find_map(|atoms| atoms[system.first].start_key)
                .map(|key| key.segment);
            let sources: Vec<crate::atoms::MeasureAtom> = all
                .iter()
                .map(|atoms| {
                    let mut source = atoms[system.first].clone();
                    if let Some(segment) = start_key {
                        crate::system_header::drop_start_key(&mut source, segment);
                    }
                    source
                })
                .collect();
            let refs: Vec<&crate::atoms::MeasureAtom> = sources.iter().collect();
            let prepared = crate::header_gap::prepare_system_headers(
                &refs,
                &header_style,
                &shape_style,
                begin_bar,
            );
            for (staff, atoms) in augmented.iter_mut().enumerate() {
                if let Some(prepared) = prepared.get(staff) {
                    if all.get(staff).is_some() {
                        atoms[system.first] = sources[staff].with_prepared_header(prepared);
                        atoms[system.first].frame_lead = leads[system.first];
                    }
                }
            }
            align_headers(&mut augmented, system.first);
            crate::start_repeat::adjust_system_opening(
                &mut augmented,
                system.first,
                start_repeat_style,
            );
        }
    }
    for system in &systems {
        for measure in system.first..system.first + system.count {
            for atoms in augmented.iter_mut() {
                crate::courtesy::settle(
                    &mut atoms[measure],
                    measure + 1 == system.first + system.count,
                );
            }
        }
    }
    // Share every staff's segment grid: a lyric spacing demand added on
    // one staff must survive in the merged (max) grid used for breaking
    // and drawing. Keeping per-staff bases let another staff's wider note
    // hide the demand and put the syllables back on top of one another.
    // The demand is part of the base itself, so one maximum per segment
    // is the only width arithmetic here.
    for measure in 0..augmented[0].len() {
        let count = augmented
            .iter()
            .map(|atoms| atoms[measure].segment_bases.len())
            .max()
            .unwrap_or(0);
        let bases: Vec<i32> = (0..count)
            .map(|index| {
                augmented
                    .iter()
                    .filter_map(|atoms| atoms[measure].segment_bases.get(index).copied())
                    .max()
                    .unwrap_or(0)
            })
            .collect();
        for atoms in augmented.iter_mut() {
            atoms[measure].segment_bases = bases.clone();
        }
    }
    // `HorizontalSpacing::enforceMinimumMeasureWidths`
    // (`horizontalspacing.cpp:1048-1064`): widen every measure below the
    // style's minimum width (or the header-relative minimum), before
    // justification and drawing. The breaking pass above already counted the
    // same extra width.
    for system in &systems {
        let indent = crate::decor::system_left_indent_at(
            spec,
            staffs,
            system.first_system,
            augmented
                .first()
                .and_then(|atoms| atoms.get(system.first))
                .map_or(0, |atom| atom.ordinal),
        );
        let max_sys_width = (spec.printable_width - indent).max(1);
        for measure in system.first..system.first + system.count {
            crate::min_measure_width::enforce_measure(&mut augmented, measure, spec, max_sys_width);
        }
    }
    // One visibility decision per system, before any height, skyline or
    // display-list pass: the same `visibleStaves` list is used everywhere
    // (`systemlayout.cpp:2472-2483`). Before skylines are known, adjacent
    // visible staves use the style distances (`:2485-2532`); the skyline pass
    // in `Engraver::new` can only widen them, never narrow them.
    for system in &mut systems {
        system.visible_staves = visible_staves(system, &augmented, spec);
        let subset: alloc::vec::Vec<crate::staffs::StaffInfo> = system
            .visible_staves
            .iter()
            .filter_map(|&index| staffs.get(index).cloned())
            .collect();
        let positions: alloc::vec::Vec<usize> = (0..system.visible_staves.len()).collect();
        let (offsets, height) = crate::staffs::system_offsets_and_height(&subset, &positions, spec);
        system.staff_offsets = offsets;
        system.height = height;
    }
    assign_pages(&mut systems, spec);
    (systems, augmented)
}

/// Computes all systems and pages from one staff's atoms (used by the unit
/// tests and by callers that already collapsed the staves).
pub fn compute(atoms: &[MeasureAtom], spec: &PageSpec) -> Vec<SystemPlan> {
    let mut systems = compute_with_atoms(&[atoms.to_vec()], spec, &[], false).0;
    crate::vertical::spread_all(&mut systems, &[], spec);
    systems
}

/// Number of pages of a plan.
pub fn page_count(systems: &[SystemPlan]) -> usize {
    systems.last().map_or(1, |system| system.page + 1)
}

/// The systems drawn on one page: a *range* of the canonical system list, not
/// a property of a `SystemPlan`, because an overlapped system belongs to two
/// pages. `ys` holds the top-line y of each drawn system, in page order; with
/// no overlap it is exactly the canonical `SystemPlan::y` of the range.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageRange {
    /// 0-based page index.
    pub page: usize,
    /// Index of the first drawn system in `systems`.
    pub first: usize,
    /// Number of drawn systems (the range is `first..first + count`).
    pub count: usize,
    /// Recomputed top-line y of every drawn system, one entry per system.
    pub ys: Vec<i32>,
}

/// Groups the canonical pages after `assign_pages`/`repaginate`. Kept as the
/// overlap-0 path: no system moves and every `ys` entry is its canonical y.
fn canonical_ranges(systems: &[SystemPlan]) -> Vec<PageRange> {
    if systems.is_empty() {
        return alloc::vec![PageRange {
            page: 0,
            first: 0,
            count: 0,
            ys: Vec::new(),
        }];
    }
    let mut ranges = Vec::new();
    for (index, system) in systems.iter().enumerate() {
        if index == 0 || system.page != systems[index - 1].page {
            ranges.push(PageRange {
                page: system.page,
                first: index,
                count: 1,
                ys: alloc::vec![system.y],
            });
        } else {
            let range = ranges.last_mut().expect("a page was just pushed");
            range.count += 1;
            range.ys.push(system.y);
        }
    }
    ranges
}

/// Measured distance between two consecutive systems (the same floor as
/// `repaginate`, `pagelayout.cpp:140-265`), used only to place repeated
/// systems and to decide how many following systems still fit.
fn system_gap(systems: &[SystemPlan], spec: &PageSpec, before: usize, next: usize) -> i32 {
    (systems[next].y - systems[before].y - systems[before].height).max(spec.min_system_distance)
}

/// Distance between two systems drawn one after the other on an overlap
/// page. The canonical gap is only meaningful when both systems shared a
/// page; a repeated system followed by the first system of the next page
/// used to inherit `minSystemDistance` alone, and the lyrics hanging below
/// the repeated system were drawn over the next staff.
///
/// The floor is the ink rule of `SystemLayout::minDistance`
/// (`systemlayout.cpp:2900-2989`, see `vertical::system_gap`): the south
/// skyline of the upper system's last staff and the north skyline of the
/// lower system's first staff, reduced to the extents kept in
/// [`SystemPlan::min_bottom`] and [`SystemPlan::min_top`], plus
/// `minVerticalDistance`. When the inks do not overlap horizontally the
/// real rule asks for less, never more, so this cannot under-clear a
/// collision.
fn drawn_system_gap(systems: &[SystemPlan], spec: &PageSpec, before: usize, next: usize) -> i32 {
    let ink = systems[before].min_bottom + systems[next].min_top + spec.min_vertical_distance;
    system_gap(systems, spec, before, next).max(ink)
}

/// Builds the pages drawn by `Engraver::page`, after the normal pagination.
///
/// With `overlap = n > 0`, page k+1 starts with the last
/// `min(n, systems_on_page_k - 1)` systems of page k, redrawn from the top
/// margin, then fills the remaining height with the following systems under
/// `repaginate`'s height rule. A one-system page repeats nothing, so at least
/// one new system is drawn on every page and the walk always terminates.
/// A last page that would contain only repeats is not emitted.
pub fn page_ranges(systems: &[SystemPlan], spec: &PageSpec, overlap: usize) -> Vec<PageRange> {
    let canonical = canonical_ranges(systems);
    if overlap == 0 || canonical.len() == 1 && canonical[0].count == 0 {
        return canonical;
    }
    let mut ranges = alloc::vec![canonical[0].clone()];
    let first = canonical[0].first;
    let mut previous: Vec<usize> = (first..first + canonical[0].count).collect();
    for page in 1.. {
        let bottom = spec.page_bottom(page);
        let last = *previous.last().expect("a page always draws a system");
        let next = last + 1;
        if next >= systems.len() {
            // Everything that would remain is already on the previous page.
            break;
        }
        let count = overlap.min(previous.len() - 1);
        let mut drawn = previous[previous.len() - count..].to_vec();
        let mut ys = Vec::with_capacity(drawn.len() + 1);
        // // Port of `PageLayout::collectPage` (`pagelayout.cpp:196-201`):
        // the repeated first system starts below
        // `max(staffUpperBorder, minTop())`. A one-system page repeats
        // nothing, so `drawn` can be empty.
        let top = drawn.first().map_or(0, |&system| systems[system].min_top);
        let top = if spec.header_footer.is_some() {
            spec.staff_upper_border.max(top + spec.header_extra(page))
        } else {
            spec.staff_upper_border.max(top)
        };
        let mut y = spec.margin_top + top;
        for (index, &system) in drawn.iter().enumerate() {
            if index > 0 {
                y += drawn_system_gap(systems, spec, drawn[index - 1], system);
            }
            ys.push(y);
            y += systems[system].height;
        }
        // Like `collect_systems`, at least one new system is drawn even if it
        // alone crosses the bottom margin.
        y += drawn_system_gap(systems, spec, last, next);
        ys.push(y);
        y += systems[next].height;
        drawn.push(next);
        while next + drawn.len() - count < systems.len() {
            let candidate = next + drawn.len() - count;
            let gap = drawn_system_gap(systems, spec, candidate - 1, candidate);
            let candidate_extent = systems[candidate].height
                + systems[candidate].min_bottom.max(spec.staff_lower_border);
            if y + gap + candidate_extent >= bottom {
                break;
            }
            y += gap;
            ys.push(y);
            y += systems[candidate].height;
            drawn.push(candidate);
        }
        ranges.push(PageRange {
            page,
            first: drawn[0],
            count: drawn.len(),
            ys,
        });
        previous = drawn;
    }
    ranges
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::atoms::{Atom, AtomKind, BarCode, ChordAtom, MeasureAtom, NoteAtom};
    use crate::identity::NoteIdentity;
    use crate::style::SP;
    use alloc::vec;

    fn quarter(at: i32) -> MeasureAtom {
        MeasureAtom {
            number: 0,
            width: at + 3584 + 1280,
            spring: 1024,
            events: vec![
                Atom::simple(
                    1280,
                    AtomKind::Rest {
                        duration: 4,
                        dots: 0,
                        measure: false,
                    },
                ),
                Atom {
                    x: at,
                    kind: AtomKind::Chord,
                    chord: Some(ChordAtom {
                        duration: 4,
                        dots: 0,
                        grace: false,
                        slash: false,
                        stem_up: true,
                        stem_len: 3072,
                        notes: vec![NoteAtom {
                            hidden: false,
                            spelling: (14, 60),
                            line: 4,
                            head: "noteheadBlack",
                            accidental: None,
                            accidental_bracket: Default::default(),
                            accidental_x: None,
                            id: NoteIdentity::default(),
                            parentheses: false,
                            dot_offset: 0,
                        }],
                        shared_head: false,
                        note_parens: Vec::new(),
                    }),
                    voice: 0,
                    measure: 0,
                    beams: 0,
                    beam_mode: scoretk_core::model::BeamMode::Auto,
                    beam_start: false,
                    beam_dir: None,
                    grace: false,
                    ..Default::default()
                },
            ],
            start_bar: BarCode(1),
            end_bar: BarCode(1),
            line_break: false,
            clef_name: "gClef",
            key_fifths: 0,
            mm_rest_count: 1,
            mm_rest_one: false,
            ..Default::default()
        }
    }

    #[test]
    fn only_the_measure_that_opens_a_system_is_measured_with_its_header() {
        // `collectSystem` measures the first measure of a system with its
        // generated clef/key header and every following measure without it:
        // `MeasureLayout::addSystemHeader` is called on the measure that
        // opens the system (`measurelayout.cpp:2680-2745`, consulted from
        // `systemlayout.cpp:153-178`), `removeSystemHeader` on the others
        // (`:2746-2775`). The header is fixed width, so it changes the break.
        let spec = PageSpec {
            printable_width: 9 * 1024,
            ..PageSpec::default()
        };
        let mut first = quarter(1280);
        first.width = 5 * 1024;
        let mut second = quarter(1280);
        second.width = 5 * 1024;
        // The second measure would carry a 2 sp header if it opened a system.
        let headers = [0, 2 * 1024];
        let systems = collect_systems(
            &[first.clone(), second.clone()],
            &headers,
            &spec,
            &[],
            false,
        );
        assert_eq!(
            systems.len(),
            1,
            "joined measure is measured without header"
        );
        assert_eq!(systems[0].count, 2);
        // Narrower page: the pair no longer fits, so the second measure opens
        // a system and its header is counted there.
        let narrow = PageSpec {
            printable_width: 8 * 1024,
            ..spec
        };
        let systems = collect_systems(&[first, second], &headers, &narrow, &[], false);
        assert_eq!(systems.len(), 2);
        assert_eq!(systems[1].count, 1);
    }

    #[test]
    fn carried_headers_match_the_final_systems() {
        // Regression for the stale-header defect: the old fixed-point pass
        // (up to 8 iterations) could settle on atoms whose generated header
        // sat on a measure that no longer opened a system while the system's
        // first measure had none. The drawing then kept a header the breaking
        // pass had measured as absent, and the system overflowed the page.
        // The sequential pass decides the header with the break, so every
        // system start carries exactly one and no interior measure does.
        let spec = PageSpec {
            printable_width: 9 * 1024,
            ..PageSpec::default()
        };
        let atoms: Vec<_> = (0..6)
            .map(|i| {
                let mut measure = quarter(1280 + i * 4864);
                measure.key_fifths = 1;
                measure
            })
            .collect();
        let (systems, augmented) = compute_with_atoms(&[atoms], &spec, &[], false);
        assert!(systems.len() > 2, "the narrow page must break");
        for system in &systems {
            for (offset, atom) in augmented[0][system.first..system.first + system.count]
                .iter()
                .enumerate()
            {
                let measure = system.first + offset;
                let header = atom.header_width;
                if measure == system.first {
                    if system.first == 0 {
                        assert_eq!(header, 0, "measure 0 keeps its own header");
                    } else {
                        assert!(header > 0, "system {measure} must open with its header");
                    }
                } else {
                    assert_eq!(header, 0, "interior measure {measure} carries no header");
                }
            }
        }
    }

    #[test]
    fn every_system_grid_fits_the_printable_width() {
        // After justification, the shared grid of a system (the same one the
        // page pass draws) must end inside the printable width. A header counted
        // by the break but not drawn (or the reverse) showed up here as a grid
        // wider than the page.
        let spec = PageSpec {
            printable_width: 12 * 1024,
            ..PageSpec::default()
        };
        let atoms: Vec<_> = (0..6)
            .map(|_| {
                let mut measure = quarter(1280);
                measure.width = 5 * 1024;
                measure.key_fifths = 1;
                measure
            })
            .collect();
        let (systems, augmented) = compute_with_atoms(&[atoms], &spec, &[], false);
        assert!(systems.len() > 2, "the page must break");
        for system in &systems {
            let grid: i32 = crate::layout::shared_measures(&augmented, system)
                .iter()
                .map(|measure| measure.xs.last().copied().unwrap_or(0))
                .sum();
            assert!(
                grid <= spec.printable_width,
                "system at {}: grid {grid} exceeds printable {}",
                system.first,
                spec.printable_width
            );
        }
    }

    #[test]
    fn a_final_measure_joins_previous_system_by_squeezing() {
        // Only the last measure of the piece may join the previous system by
        // slight compression (deliberate departure from MuseScore, which cuts
        // as soon as `curSysWidth > targetSystemWidth`). A non-final measure
        // of the same width is rejected and starts its own system.
        let spec = PageSpec {
            printable_width: 9 * 1024,
            ..PageSpec::default()
        };
        let mk = || {
            let mut m = quarter(1280);
            m.width = 5 * 1024;
            m.header_width = 0;
            m
        };
        let systems = collect_systems(&[mk(), mk(), mk()], &[], &spec, &[], false);
        assert_eq!(systems.len(), 2, "middle measure must not squeeze");
        assert_eq!(systems[0].count, 1, "first measure stays alone");
        assert_eq!(systems[1].count, 2, "last measure joins the previous one");
        assert!(systems[1].scale < 1024, "joined system is compressed");
        assert!(systems[1].scale >= SQUEEZE_FLOOR);
    }

    #[test]
    fn a_final_measure_does_not_join_by_crushing_lyrics() {
        // A span already at its lyric demand has no duration spring left
        // (`MeasureAtom::segment_minima`): squeezing it would put two
        // syllables on top of each other, so the final measure must start a
        // new system instead of joining the previous one.
        let spec = PageSpec {
            printable_width: 9 * 1024,
            ..PageSpec::default()
        };
        let mk = || {
            let mut m = quarter(1280);
            m.width = 5 * 1024;
            m.header_width = 0;
            m.segment_bases = vec![0, 5 * 1024];
            // The whole span is lyric ink and padding: nothing squeezable.
            m.segment_minima = vec![5 * 1024];
            m.events = vec![
                Atom::at_segment(0, AtomKind::Chord, 0),
                Atom::at_segment(5 * 1024, AtomKind::Chord, 1),
            ];
            m
        };
        let systems = collect_systems(&[mk(), mk()], &[], &spec, &[], false);
        assert_eq!(systems.len(), 2, "lyrics leave no spring to squeeze");
        assert_eq!(systems[0].count, 1);

        // Same measures with duration spring on the spans: they join.
        let mut first = mk();
        first.segment_minima = vec![0];
        let mut last = mk();
        last.segment_minima = vec![0];
        let systems = collect_systems(&[first, last], &[], &spec, &[], false);
        assert_eq!(systems.len(), 1);
        assert!(systems[0].scale < 1024);
    }

    #[test]
    fn measures_are_grouped_by_printable_width() {
        // A narrow printable width forces a break after every measure.
        let spec = PageSpec {
            printable_width: 8 * 1024,
            ..PageSpec::default()
        };
        let atoms: Vec<_> = (0..5).map(|i| quarter(1280 + i * 4864)).collect();
        let systems = compute(&atoms, &spec);
        assert!(systems.len() >= 2);
        assert_eq!(systems[0].first, 0);
        assert_eq!(systems.iter().map(|s| s.count).sum::<usize>(), 5);
        assert!(systems.iter().all(|s| s.scale > 0));
    }

    #[test]
    fn a_short_last_system_is_left_unstretched() {
        // `shouldBeJustified` (systemlayout.cpp:459-489): a system below
        // `lastSystemFillLimit` is justified only when a measure follows.
        // `copypaste_parts`'s final system holds one whole-measure rest and
        // MuseScore leaves it short.
        let spec = PageSpec::default();
        let atoms = vec![quarter(1280)];
        let systems = compute(&atoms, &spec);
        assert_eq!(systems.len(), 1);
        assert_eq!(systems[0].scale, 1024);
    }

    #[test]
    fn a_last_system_whose_fill_including_indent_passes_the_limit_is_justified() {
        // `SystemLayout::shouldBeJustified` compares `curSysWidth` — the
        // system from its left margin (`horizontalspacing.cpp:62-63`) — with
        // the entire `pagePrintableWidth` (`systemlayout.cpp:136-138`):
        // below the limit by measure width alone, the left indent can lift
        // the fill ratio past it.
        let spec = PageSpec {
            printable_width: 100 * SP,
            first_system_indent: 6 * SP,
            ..PageSpec::default()
        };
        let indent = 6 * SP;
        let width = 28 * SP;
        assert!(width * 1024 / (spec.printable_width - indent) < spec.last_system_fill_limit);
        assert!(
            (width + indent) * 1024 / spec.printable_width >= spec.last_system_fill_limit,
            "indent {indent} must push the last system over the limit"
        );
        let mut atom = quarter(1280);
        atom.width = width;
        let (systems, _) = compute_with_atoms(&[vec![atom]], &spec, &[], false);
        assert_eq!(systems.len(), 1);
        assert!(
            systems[0].scale > 1024,
            "the last system passes the fill limit once the indent counts"
        );
    }

    #[test]
    fn a_short_non_final_system_is_justified() {
        let spec = PageSpec::default();
        // One measure per system (each carries a line break), each below
        // `lastSystemFillLimit`. Every system but the last is followed by a
        // measure and is justified; the last one is left at natural width.
        let atoms: Vec<_> = (0..4)
            .map(|_| {
                let mut atom = quarter(1280);
                atom.width = 20 * 1024;
                atom.line_break = true;
                atom
            })
            .collect();
        let systems = compute(&atoms, &spec);
        assert_eq!(systems.len(), 4);
        assert!(systems[..3].iter().all(|system| system.scale > 1024));
        assert_eq!(systems[3].scale, 1024);
    }

    #[test]
    fn a_section_break_ends_the_system() {
        // `SystemLayout::collectSystem` (`systemlayout.cpp:252-262`):
        // `lineBreak = pageBreak || lineBreak || sectionBreak`. The model
        // stores the break as `section_break_before` on the measure that
        // follows, so the atom ending before it carries `section_break`.
        let spec = PageSpec::default();
        let mut atoms: Vec<_> = (0..4).map(|_| quarter(1280)).collect();
        atoms[1].section_break = true;
        let systems = collect_systems(&atoms, &[], &spec, &[], false);
        assert_eq!(systems.len(), 2);
        assert_eq!(systems[0].count, 2);
        assert_eq!(systems[1].count, 2);
        assert!(systems[0].first_system);
        assert!(systems[1].first_system, "the next system opens a section");
    }

    #[test]
    fn a_short_system_ended_by_a_section_is_not_justified() {
        // `shouldBeJustified` (`systemlayout.cpp:459-489`): below
        // `lastSystemFillLimit`, a system whose last measure carries a
        // section break is not justified even though a measure follows
        // (`:469-471`). A system of the same width followed by a line break
        // is justified.
        let spec = PageSpec::default();
        let short = || {
            let mut atom = quarter(1280);
            atom.width = 20 * 1024;
            atom
        };
        let mut by_section = vec![short(), quarter(1280)];
        by_section[0].section_break = true;
        let systems = collect_systems(&by_section, &[], &spec, &[], false);
        assert_eq!(systems.len(), 2);
        assert_eq!(
            systems[0].scale, 1024,
            "a section break refuses justification of a short system"
        );

        let mut by_line = vec![short(), quarter(1280)];
        by_line[0].line_break = true;
        let systems = collect_systems(&by_line, &[], &spec, &[], false);
        assert_eq!(systems.len(), 2);
        assert!(
            systems[0].scale > 1024,
            "a short system followed by a plain line break is justified"
        );
    }

    #[test]
    fn ignored_encoded_breaks_ignore_the_section_break() {
        // Verovio's `breaks: "auto"` discards encoded breaks, section breaks
        // included; the measures stay on one system and no section restarts.
        let spec = PageSpec::default();
        let atoms: Vec<_> = (0..2)
            .map(|index| {
                let mut atom = quarter(1280);
                atom.section_break = index == 0;
                atom
            })
            .collect();
        let kept = collect_systems(&atoms, &[], &spec, &[], false);
        assert_eq!(kept.len(), 2);
        assert!(kept[1].first_system);
        let ignored = collect_systems(&atoms, &[], &spec, &[], true);
        assert_eq!(ignored.len(), 1);
        assert_eq!(ignored[0].count, 2);
        assert!(ignored[0].first_system);
    }

    #[test]
    fn page_breaks_use_the_measured_system_heights() {
        // `pagelayout.cpp:248-265`: a tall system can force a page break
        // even when the nominal `minSystemDistance` would still fit.
        let spec = PageSpec::default();
        let system = |y: i32, height: i32| SystemPlan {
            first: 0,
            count: 1,
            first_system: true,
            scale: 1024,
            min_scale: 1024,
            justify_to: None,
            y,
            page: 0,
            height,
            min_bottom: 0,
            min_top: 0,
            page_break: false,
            staff_offsets: vec![0],
            visible_staves: vec![0],
        };
        let mut systems = vec![system(spec.margin_top, 20 * SP), system(200 * SP, 4 * SP)];
        repaginate(&mut systems, &spec);
        assert_eq!(systems[0].page, 0);
        assert_eq!(systems[1].page, 1);
        assert!(systems[1].y >= spec.margin_top + spec.staff_upper_border);
    }

    #[test]
    fn the_first_system_of_a_page_clears_its_top_skyline() {
        // `pagelayout.cpp:196-201`: with no previous system the distance from
        // the top margin is `max(staffUpperBorder, curSystem->minTop())`,
        // `minTop()` being the highest ink above the top staff
        // (`dom/system.cpp:909-918`). The first system of a page must not be
        // clipped by the top margin.
        let spec = PageSpec::default();
        let mk = |y: i32, height: i32, min_top: i32| SystemPlan {
            first: 0,
            count: 1,
            first_system: true,
            scale: 1024,
            min_scale: 1024,
            justify_to: None,
            y,
            page: 0,
            height,
            min_bottom: 0,
            min_top,
            page_break: false,
            staff_offsets: vec![0],
            visible_staves: vec![0],
        };
        // The first system's mark protrudes 10 sp, past the 7 sp border.
        // The second one is pushed to page 1 and protrudes 12 sp.
        let mut systems = vec![
            mk(spec.margin_top, 20 * SP, 10 * SP),
            mk(200 * SP, 4 * SP, 12 * SP),
        ];
        repaginate(&mut systems, &spec);
        assert_eq!(systems[0].y, spec.margin_top + 10 * SP);
        assert_eq!(systems[1].page, 1);
        assert_eq!(
            systems[1].y,
            spec.margin_top + 12 * SP,
            "the second page starts below the top skyline, not at the margin"
        );
    }

    #[test]
    fn staff_lower_border_is_a_floor_not_an_extra_reservation() {
        // `pagelayout.cpp:262`: the fit test reserves
        // `max(minBottom, staffLowerBorder)`, not their sum. With a small
        // lyric overhang the page still holds the second system.
        let base = PageSpec::default();
        let first_y = base.margin_top + base.staff_upper_border;
        let second_y = first_y + 4 * SP + base.min_system_distance;
        // Top of the first system, both system heights and the distance
        // between them, plus the larger of the lyric ink and the border.
        let required = first_y + 2 * 4 * SP + base.min_system_distance + base.staff_lower_border;
        let spec = PageSpec {
            page_height: required + base.margin_bottom + SP,
            ..base
        };
        let system = |y: i32, min_bottom: i32| SystemPlan {
            first: 0,
            count: 1,
            first_system: true,
            scale: 1024,
            min_scale: 1024,
            justify_to: None,
            y,
            page: 0,
            height: 4 * SP,
            min_bottom,
            min_top: 0,
            page_break: false,
            staff_offsets: vec![0],
            visible_staves: vec![0],
        };
        let mut systems = vec![system(first_y, 0), system(second_y, 2 * SP)];
        repaginate(&mut systems, &spec);
        assert_eq!(
            systems[1].page, 0,
            "staffLowerBorder already covers the small lyric overhang"
        );
    }

    #[test]
    fn assign_pages_gaps_by_min_distance_not_bottom_clearance() {
        // `pagelayout.cpp:204-211, 243-265`: the inter-system advance is
        // `y += distance; ... y += curSystem->height()` (no minBottom). The
        // bottom clearance `max(minBottom, staffLowerBorder)` is reserved only
        // for the page-break fit test (`:257-262`), not added to spacing.
        let spec = PageSpec::default();
        let mk = |first: usize, min_bottom: i32| SystemPlan {
            first,
            count: 1,
            first_system: first == 0,
            scale: 1024,
            min_scale: 1024,
            justify_to: None,
            y: 0,
            page: 0,
            height: 4 * SP,
            min_bottom,
            min_top: 0,
            page_break: false,
            staff_offsets: vec![0],
            visible_staves: vec![0],
        };
        // Gap is minSystemDistance, not minSystemDistance + bottom clearance.
        let mut systems = vec![mk(0, 2 * SP), mk(1, 0)];
        assign_pages(&mut systems, &spec);
        let gap = systems[1].y - systems[0].y - systems[0].height;
        assert_eq!(
            gap, spec.min_system_distance,
            "clearance must not widen gap"
        );

        // The clearance still counts for the fit test: a system whose bottom
        // ink would cross the margin moves to the next page.
        let base = PageSpec::default();
        let first_y = base.margin_top + base.staff_upper_border;
        let extent = 4 * SP + base.min_system_distance + 4 * SP; // h + gap + h
                                                                 // Just enough for two systems with only the staff lower border...
        let tight = PageSpec {
            page_height: first_y + extent + base.staff_lower_border + base.margin_bottom + SP,
            ..base
        };
        let mut fits = vec![mk(0, 0), mk(1, 0)];
        assign_pages(&mut fits, &tight);
        assert_eq!(fits[1].page, 0, "two systems fit without extra clearance");
        // ...but a large min_bottom on the last system must push it over.
        let mut over = vec![mk(0, 0), mk(1, base.staff_lower_border + 2 * SP)];
        assign_pages(&mut over, &tight);
        assert_eq!(over[1].page, 1, "bottom clearance must still be reserved");
    }

    #[test]
    fn the_bottom_margin_comes_from_margin_bottom() {
        // `pagelayout.cpp:139`: `endY = page->height() - page->bm()`, not the
        // top margin. A large bottom margin moves the break earlier.
        let base = PageSpec::default();
        let first_y = base.margin_top;
        let second_y = first_y + 4 * SP + base.min_system_distance;
        let system = |y: i32| SystemPlan {
            first: 0,
            count: 1,
            first_system: true,
            scale: 1024,
            min_scale: 1024,
            justify_to: None,
            y,
            page: 0,
            height: 4 * SP,
            min_bottom: 0,
            min_top: 0,
            page_break: false,
            staff_offsets: vec![0],
            visible_staves: vec![0],
        };
        // A page tall enough for the pair with the ordinary 9 sp bottom
        // margin, but not with a 30 sp one.
        let mut fits = vec![system(first_y), system(second_y)];
        repaginate(
            &mut fits,
            &PageSpec {
                page_height: 50_000,
                ..base.clone()
            },
        );
        assert_eq!(fits[1].page, 0);
        let mut breaks = vec![system(first_y), system(second_y)];
        repaginate(
            &mut breaks,
            &PageSpec {
                page_height: 50_000,
                margin_bottom: 30 * SP,
                ..base.clone()
            },
        );
        assert_eq!(
            breaks[1].page, 1,
            "the bottom margin, not the top one, bounds the page"
        );
    }

    #[test]
    fn the_last_verse_moves_a_system_to_the_next_page() {
        // `pagelayout.cpp:257`: the page-fit test adds `minBottom` to the
        // incoming system's height. Without the last verse's ink the system
        // still fits; with it, it belongs to the next page.
        let base = PageSpec::default();
        let first_y = base.margin_top + base.title_frame_height;
        let fits = first_y + base.min_system_distance + 4 * SP;
        let spec = PageSpec {
            page_height: fits + base.margin_top + base.staff_lower_border + 10 * SP,
            ..base
        };
        let system = |y: i32, min_bottom: i32| SystemPlan {
            first: 0,
            count: 1,
            first_system: true,
            scale: 1024,
            min_scale: 1024,
            justify_to: None,
            y,
            page: 0,
            height: 4 * SP,
            min_bottom,
            min_top: 0,
            page_break: false,
            staff_offsets: vec![0],
            visible_staves: vec![0],
        };
        let mut systems = vec![
            system(first_y, 0),
            system(first_y + 4 * SP + spec.min_system_distance, 20 * SP),
        ];
        repaginate(&mut systems, &spec);
        assert_eq!(systems[0].page, 0);
        assert_eq!(
            systems[1].page, 1,
            "the lyric ink below the staff overflows"
        );
    }

    #[test]
    fn a_system_taller_than_the_page_is_kept_whole_on_its_own_page() {
        // The server sizes its page image from the lowest item it draws, so
        // the breaking pass must never shrink or clip a system that does not
        // fit: it gets a page of its own and keeps its full height.
        let spec = PageSpec::default();
        let system = |y: i32, height: i32| SystemPlan {
            first: 0,
            count: 1,
            first_system: true,
            scale: 1024,
            min_scale: 1024,
            justify_to: None,
            y,
            page: 0,
            height,
            min_bottom: 0,
            min_top: 0,
            page_break: false,
            staff_offsets: vec![0],
            visible_staves: vec![0],
        };
        let first = spec.margin_top + spec.title_frame_height;
        let tall = spec.page_height;
        let mut systems = vec![
            system(first, 4 * SP),
            system(first + 12 * SP, 4 * SP),
            system(first + 40 * SP, tall),
        ];
        repaginate(&mut systems, &spec);
        assert_eq!(
            systems[..2].iter().map(|s| s.page).collect::<Vec<_>>(),
            [0, 0]
        );
        assert_eq!(systems[2].page, 1);
        assert_eq!(systems[2].y, spec.margin_top + spec.staff_upper_border);
        assert_eq!(systems[2].height, tall);
        assert!(
            systems[2].y + systems[2].height > spec.page_height - spec.margin_top,
            "the tall system must overflow the page instead of being clipped"
        );
    }

    #[test]
    fn auto_breaks_discard_encoded_system_breaks() {
        let spec = PageSpec::default();
        let atoms: Vec<_> = (0..6)
            .map(|_| {
                let mut atom = quarter(1280);
                atom.line_break = true;
                atom
            })
            .collect();
        assert_eq!(compute(&atoms, &spec).len(), 6);
        let (auto, _) = compute_with_atoms(&[atoms], &spec, &[], true);
        assert_eq!(auto.len(), 1, "Verovio auto fills the system to the width");
        assert_eq!(auto[0].count, 6);
    }

    #[test]
    fn pages_follow_system_heights() {
        let spec = PageSpec::default();
        let atoms: Vec<_> = (0..60).map(|i| quarter(1280 + i * 4864)).collect();
        let systems = compute(&atoms, &spec);
        assert!(page_count(&systems) > 1);
        assert!(systems.iter().any(|s| s.page == 1));
    }

    #[test]
    fn overlap_one_repeats_the_last_system_of_the_previous_page() {
        let spec = PageSpec::default();
        // One short measure per system: several systems share every page and
        // the score spans several pages.
        let atoms: Vec<_> = (0..40)
            .map(|i| {
                let mut atom = quarter(1280);
                atom.width = 12 * 1024;
                atom.line_break = true;
                atom.number = i;
                atom
            })
            .collect();
        let systems = compute(&atoms, &spec);
        let plain = page_ranges(&systems, &spec, 0);
        assert!(
            plain.len() > 1 && plain[0].count > 1,
            "test score must have several systems per page"
        );

        // Without overlap, every range is exactly the canonical page.
        for (page, range) in plain.iter().enumerate() {
            assert_eq!(range.page, page);
            let drawn = &systems[range.first..range.first + range.count];
            assert!(drawn.iter().all(|system| system.page == page));
            assert_eq!(
                range.ys,
                drawn.iter().map(|system| system.y).collect::<Vec<_>>()
            );
        }

        let overlap = page_ranges(&systems, &spec, 1);
        assert_eq!(overlap[0], plain[0], "the first page is unchanged");
        let last_on_first = plain[0].first + plain[0].count - 1;
        // The repeated system is the last system of page 0, identified by its
        // measure range, and it is redrawn at the top of page 1.
        assert_eq!(overlap[1].first, last_on_first);
        assert_eq!(
            (
                systems[overlap[1].first].first,
                systems[overlap[1].first].count
            ),
            (systems[last_on_first].first, systems[last_on_first].count)
        );
        assert_eq!(
            overlap[1].ys[0],
            spec.margin_top + spec.staff_upper_border,
            "a repeated system starts at the top of the new page"
        );
        assert_eq!(overlap[1].count, overlap[1].ys.len());
    }
}

/// Horizontal mode: one system per page. Cantus sets Verovio's
/// `systemMaxPerPage: 1` when the score has a single system on its first page;
/// a later, shorter movement must not get two systems on one page.
pub fn one_system_per_page(systems: &mut [SystemPlan], spec: &PageSpec) {
    for (page, system) in systems.iter_mut().enumerate() {
        system.page = page;
        // // Port of `PageLayout::collectPage` (`pagelayout.cpp:196-201`):
        // a page's first system clears `max(staffUpperBorder, minTop())`;
        // the first page's frame distance already contains the top ink
        // (`systemlayout.cpp:2906-2913`).
        let base = if page == 0 {
            spec.title_frame_height
        } else {
            spec.staff_upper_border
        };
        system.y = spec.margin_top + base.max(system.min_top);
    }
}

/// Limits the number of systems on a page (`systemMaxPerPage` > 1). The
/// measured vertical gaps from the skyline pass are kept; only the page
/// assignment and the top y of the first system of each new page change.
/// 0 means unlimited and leaves the plan untouched.
pub fn limit_systems_per_page(systems: &mut [SystemPlan], spec: &PageSpec, max: usize) {
    if max <= 1 {
        return;
    }
    let mut page = 0;
    let mut on_page = 0;
    let mut y = spec.margin_top
        + spec
            .title_frame_height
            .max(systems.first().map_or(0, |system| system.min_top));
    let mut previous: Option<(i32, i32)> = None;
    for system in systems.iter_mut() {
        if on_page == max {
            page += 1;
            on_page = 0;
            previous = None;
            // // Port of `PageLayout::collectPage` (`pagelayout.cpp:196-201`):
            // the new page's first system clears `max(staffUpperBorder,
            // minTop())`.
            y = spec.margin_top + spec.staff_upper_border.max(system.min_top);
        }
        let (old_y, height) = (system.y, system.height);
        if let Some((previous_y, previous_height)) = previous {
            y += (old_y - previous_y - previous_height).max(spec.min_system_distance);
        }
        system.y = y;
        system.page = page;
        y += height;
        previous = Some((old_y, height));
        on_page += 1;
    }
}

/// Bottom of the last system on the fullest page, including the symmetric
/// bottom margin. Used by `adjustPageHeight` to shrink the page viewBox to
/// its content without changing any item coordinate.
pub fn content_height(systems: &[SystemPlan], spec: &PageSpec) -> i32 {
    systems
        .iter()
        // `pagelayout.cpp:394`: the page box ends at the system's height plus
        // its `minBottom`, so a last lyric line is part of the content height.
        .map(|system| system.y + system.height + system.min_bottom)
        .max()
        .unwrap_or(0)
        + spec.margin_top
}

#[cfg(test)]
mod option_tests {
    use super::*;
    use crate::style::SP;

    fn system(index: usize) -> SystemPlan {
        SystemPlan {
            first: index,
            count: 1,
            first_system: index == 0,
            scale: 1024,
            min_scale: 1024,
            justify_to: None,
            y: 100 * index as i32,
            page: 0,
            height: 4 * SP,
            min_bottom: 0,
            min_top: 0,
            page_break: false,
            staff_offsets: alloc::vec![0],
            visible_staves: alloc::vec![0],
        }
    }

    #[test]
    fn systems_per_page_limits_the_page_without_moving_items_apart() {
        let spec = PageSpec::default();
        let mut systems = (0..5).map(system).collect::<Vec<_>>();
        // Keep the measured gaps: the original y positions are not uniform.
        systems[2].y += 3 * SP;
        let original: Vec<(i32, i32)> = systems.iter().map(|s| (s.y, s.height)).collect();
        limit_systems_per_page(&mut systems, &spec, 2);
        assert_eq!(
            systems.iter().map(|s| s.page).collect::<Vec<_>>(),
            [0, 0, 1, 1, 2]
        );
        for (index, system) in systems.iter().enumerate() {
            let gap = if index == 0 || index == 2 || index == 4 {
                0
            } else {
                original[index].0 - original[index - 1].0 - original[index - 1].1
            };
            let expected = if index == 0 {
                spec.margin_top + spec.title_frame_height
            } else if index % 2 == 0 {
                spec.margin_top + spec.staff_upper_border
            } else {
                systems[index - 1].y + systems[index - 1].height + gap.max(spec.min_system_distance)
            };
            assert_eq!(system.y, expected);
        }
        limit_systems_per_page(&mut systems, &spec, 0);
        assert_eq!(
            systems.iter().map(|s| s.page).collect::<Vec<_>>(),
            [0, 0, 1, 1, 2]
        );
    }

    #[test]
    fn horizontal_mode_gives_each_system_its_own_page() {
        let mut systems = (0..3).map(system).collect::<Vec<_>>();
        let spec = PageSpec::default();
        one_system_per_page(&mut systems, &spec);
        assert_eq!(breaking_page_count(&systems), 3);
        for (page, system) in systems.iter().enumerate() {
            assert_eq!(system.page, page);
            assert_eq!(
                system.y,
                spec.margin_top
                    + if page == 0 {
                        spec.title_frame_height
                    } else {
                        spec.staff_upper_border
                    }
            );
        }
        assert_eq!(
            content_height(&systems, &spec),
            2 * spec.margin_top + spec.staff_upper_border + 4 * SP
        );
    }

    #[test]
    fn a_page_with_one_system_neither_overlaps_nor_adds_a_page() {
        // m = min(overlap, s_k - 1) is 0 for a one-system page: the cursor
        // always advances, so an overlap of 8 cannot loop or add a last page
        // made only of systems already drawn on the previous one.
        let spec = PageSpec::default();
        let systems: Vec<_> = (0..3)
            .map(|page| {
                let mut system = system(page);
                system.page = page;
                system.y = spec.margin_top + spec.title_frame_height + (page as i32) * (100 * SP);
                // A system too tall to share a page with another one.
                system.height = 80 * SP;
                system
            })
            .collect();
        let ranges = page_ranges(&systems, &spec, 8);
        assert_eq!(ranges.len(), 3);
        for (page, range) in ranges.iter().enumerate() {
            assert_eq!(range.page, page);
            assert_eq!(range.count, 1);
            assert_eq!(range.first, page);
        }
    }

    fn breaking_page_count(systems: &[SystemPlan]) -> usize {
        systems.iter().map(|system| system.page).max().unwrap_or(0) + 1
    }
}
