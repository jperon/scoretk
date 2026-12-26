// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage des épaisseurs de trait lues dans le style par
// `engraving/dom/stem.cpp`, `engraving/rendering/score/tdraw.cpp`,
// `engraving/rendering/score/tlayout.cpp`,
// `engraving/rendering/score/chordlayout.cpp` et
// `engraving/rendering/score/beamtremololayout.cpp` de MuseScore Studio 4.7.4,
// Copyright (C) MuseScore Limited and others, modifié (réécrit en Rust) en
// 2026.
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

//! Stroke widths and lengths read from the score style, in 1/1024 staff
//! spaces.
//!
//! MuseScore reads every one of them from the style (`Sid::stemWidth`
//! `styledef.cpp:217`, `staffLineWidth` `:237`, `ledgerLineWidth` `:238`,
//! `ledgerLineLength` `:239`, `beamWidth` `:225`, `beamMinLen` `:258`,
//! `hairpinLineWidth` `:288`, `slurEndWidth` `:562`, `slurMidWidth` `:563`,
//! `tieEndWidth` `:566`, `tieMidWidth` `:567`),
//! so a 3.x file keeps the thinner or thicker strokes of its inherited style
//! (`data/styles/legacy-style-defaults-v*.mss`). The page spec carries the
//! converted values; no module falls back to a private constant.

use scoretk_core::model::StyleSettings;

use crate::style::SP;

/// Stroke geometry of one score, in fixed 1/1024 staff spaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Strokes {
    /// `Sid::stemWidth` (`styledef.cpp:217`), read by `Stem::lineWidthMag`
    /// (`dom/stem.cpp:69-71`, initialized from `stemWidth` at `:39`),
    /// `TLayout::layoutNote` (`tlayout.cpp:4570`), `tdraw.cpp:2557`,
    /// `BeamTremoloLayout::chordBeamAnchorX` (`beamtremololayout.cpp:1309`),
    /// `ChordLayout` (`chordlayout.cpp:1920, 2721`) and
    /// `HorizontalSpacing::applyCrossBeamSpacingCorrection` (`:844`).
    pub stem_width: i32,
    /// `Sid::staffLineWidth` (`styledef.cpp:237`), read by
    /// `StaffType::y1` (`dom/stafftype.cpp:476`), `TDraw::draw(StaffLines*)`
    /// (`tdraw.cpp:1131`), `TLayout::layoutStaffLines` (`tlayout.cpp:5032`),
    /// the slur collision margin (`slurtielayout.cpp:892`) and the bar line
    /// margins (`dom/barline.cpp:271,314`).
    pub staff_line_width: i32,
    /// `Sid::ledgerLineWidth` (`styledef.cpp:238`), read by
    /// `ChordLayout::updateLedgerLines` (`tlayout.cpp:4598`) and
    /// `TDraw::draw(Chord*)` (`tdraw.cpp:2625`).
    pub ledger_width: i32,
    /// `Sid::ledgerLineLength` (`styledef.cpp:239`): the extra length added
    /// on each side of the notehead by `ChordLayout::layoutLedgerLines`
    /// (`chordlayout.cpp:1318, 1363-1419`), not a total line length.
    pub ledger_extension: i32,
    /// `Sid::beamWidth` (`styledef.cpp:225`), read by `Beam::setBeamWidth`
    /// (`beamlayout.cpp:333`) and `BeamTremoloLayout` (`:82`).
    pub beam_width: i32,
    /// `Sid::beamMinLen` (`styledef.cpp:258`), the minimum beamlet length
    /// (`BeamLayout::createBeamletSegment`, `beamlayout.cpp:1323`).
    pub beam_min_len: i32,
    /// `Sid::useWideBeams` (`styledef.cpp:257`): `beamSpacing` is 4 instead
    /// of 3 (`beamtremololayout.cpp:80`).
    pub use_wide_beams: bool,
    /// `Sid::hairpinLineWidth` (`styledef.cpp:288`), read by
    /// `TLayout::layoutHairpinSegment` (`tlayout.cpp:3017`).
    pub hairpin_line_width: i32,
    /// `Sid::slurEndWidth` (`styledef.cpp:562`): contour stroke width of a
    /// slur or tie (`dom/slur.cpp:347-350`).
    pub slur_end_width: i32,
    /// `Sid::slurMidWidth` (`styledef.cpp:563`): mid thickness of a slur
    /// (`slurtielayout.cpp:3178-3185`).
    pub slur_mid_width: i32,
    /// `Sid::tieEndWidth` (`styledef.cpp:566`): tie contour stroke width
    /// (`dom/tie.cpp:209-212`, `tdraw.cpp:3112`).
    pub tie_end_width: i32,
    /// `Sid::tieMidWidth` (`styledef.cpp:567`): tie mid thickness
    /// (`dom/tie.cpp:214-217`, `slurtielayout.cpp:3178-3185`).
    pub tie_mid_width: i32,
}

impl Strokes {
    /// Left edge of a stem relative to the notehead origin, in fixed units.
    ///
    /// `TLayout::layoutStem` (`tlayout.cpp:5143-5215`) sets the stem line to
    /// `_up * lineWidthCorrection` and grows its bbox by `lineWidthCorrection`
    /// on both sides: an up stem spans `[anchor - w, anchor]` and a down stem
    /// `[anchor, anchor + w]` (`anchor` is `StemLayout::stemPosX`,
    /// `stemlayout.cpp:187-198`). The same box is used by
    /// `TLayout::layoutNote` (`tlayout.cpp:4570-4578`), where the up stem
    /// ends at the head's right edge.
    pub const fn stem_left(self, anchor_x: i32, up: bool) -> i32 {
        if up {
            anchor_x - self.stem_width
        } else {
            anchor_x
        }
    }

    /// Horizontal centre of a stem relative to the notehead origin, in fixed
    /// units (`lineX = _up * lineWidthCorrection`, `tlayout.cpp:5194-5201`).
    pub const fn stem_center(self, anchor_x: i32, up: bool) -> i32 {
        if up {
            anchor_x - self.stem_width / 2
        } else {
            anchor_x + self.stem_width / 2
        }
    }

    /// Reads the stroke geometry from a score's [`StyleSettings`].
    pub fn from_style(style: &StyleSettings) -> Self {
        let fixed = |value: f64| (value * f64::from(SP)).round() as i32;
        Self {
            stem_width: fixed(style.stem_width_sp),
            staff_line_width: fixed(style.staff_line_width_sp),
            ledger_width: fixed(style.ledger_line_width_sp),
            ledger_extension: fixed(style.ledger_line_length_sp),
            beam_width: fixed(style.beam_width_sp),
            beam_min_len: fixed(style.beam_min_len_sp),
            use_wide_beams: style.use_wide_beams,
            hairpin_line_width: fixed(style.hairpin_line_width_sp),
            slur_end_width: fixed(style.slur_end_width_sp),
            slur_mid_width: fixed(style.slur_mid_width_sp),
            tie_end_width: fixed(style.tie_end_width_sp),
            tie_mid_width: fixed(style.tie_mid_width_sp),
        }
    }
}

impl Default for Strokes {
    /// The 4.7.4 defaults (`styledef.cpp:217,225,237-239,258`).
    fn default() -> Self {
        Self::from_style(&StyleSettings::for_version(4))
    }
}
