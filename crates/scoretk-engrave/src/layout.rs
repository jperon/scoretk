// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/systemlayout.cpp:2900-2991`
// (`minDistance`), `pagelayout.cpp:524-613` (`layoutPage`) and
// `chordlayout.cpp:1287-1442` (`updateLedgerLines`), `:2468-2564`
// (`placeDots`) of MuseScore Studio 4.7.4 (tag v4.7.4), Copyright (C)
// MuseScore Limited and others, modified (rewritten in Rust) in 2026.
// The `EngravingItem` graph is replaced by system/page geometry from atoms
// plus plain vertical intervals.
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

//! Page-local placement from precomputed atoms. `page(n)` never touches the
//! `Score` and never recomputes an atom.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use scoretk_core::model::{
    AlignH, BeamMode, ClefType, Credit, LyricsSyllabic, MeasureNumberPlacement, Placement,
    RaggedLines, RehearsalFrame, Score, StemDirection, VerticalFrameKind,
};
use scoretk_smufl::{
    anchor, glyph, glyph_by_codepoint, glyph_index, text_advance, text_glyph, text_symbol,
    units_to_fixed, UPEM,
};

use crate::atoms::{
    flag_name, rest_name, Atom, AtomKind, ChordAtom, DirectionKind, FreeTextStyle, LyricAtom,
    MeasureAtom, MelismaEnd, RepeatClass,
};
use crate::direction_offset::DirectionOffset;
use crate::display::{DisplayItem, DisplayList, Geometry, ItemKind};
use crate::grace::{intrinsic_mag, ledger_lines, push_glyph, push_path, scaled, stem_left};
use crate::header_layout::HeaderStyle;
use crate::rests::{plan_rest_merges, plan_rest_offsets};
use crate::skyline::Skyline;
use crate::staffs::StaffInfo;
use crate::strokes::Strokes;
use crate::style::*;

/// Page geometry in fixed 1/1024 staff-space units.
///
/// // Port of `styledef.cpp:41-59, 279` (4.7.4 defaults): A4 210 × 297 mm,
/// 15 mm margins, 180 mm printable width, `minSystemDistance` 8.5 sp,
/// `maxSystemDistance` 15 sp and `lastSystemFillLimit` 0.3.
#[derive(Clone, Debug, PartialEq)]
pub struct PageSpec {
    /// Printable width (180 mm on A4 with 15 mm margins at 1.75 mm/sp).
    pub printable_width: i32,
    /// Left margin from the page edge.
    pub margin_left: i32,
    /// Top margin from the page edge.
    pub margin_top: i32,
    /// Bottom margin from the page edge (`pageOddBottomMargin`): the page-fit
    /// rule reserves it below the last system (`pagelayout.cpp:139,264`).
    pub margin_bottom: i32,
    /// A4 page height (297 mm / 1.75 mm per sp).
    pub page_height: i32,
    /// // Port of `styledef.cpp:2931` (`minSystemDistance` 8.5 sp).
    pub min_system_distance: i32,
    /// // Port of `styledef.cpp:66` (`minSystemSpread` 8.5 sp): floor between
    /// systems when vertical spreading is enabled (`systemlayout.cpp:2932`).
    pub min_system_spread: i32,
    /// // Port of `styledef.cpp:2933` (`maxSystemDistance` 15 sp).
    pub max_system_distance: i32,
    /// // Port of `styledef.cpp:279` (`lastSystemFillLimit` 0.3).
    pub last_system_fill_limit: i32,
    /// `Sid::bracketedAccidentalPadding` (`styledef.cpp:245`), in fixed staff
    /// spaces: gap between an accidental and its parentheses or brackets
    /// (`TLayout::layoutAccidental`, `rendering/score/tlayout.cpp:576`).
    pub bracketed_accidental_padding: i32,
    /// `Sid::dotNoteDistance` (`styledef.cpp:264`, 0.5 sp in 4.7.4; 0.35 sp
    /// in legacy v3 styles, `style_legacy.rs`), in fixed staff spaces. Read
    /// by `ChordLayout` (`chordlayout.cpp:266, 621, 3146-3147`),
    /// `RestLayout` (`restlayout.cpp:139`) and `TDraw` (`tdraw.cpp:2581`).
    pub dot_note_distance: i32,
    /// `Sid::dotDotDistance` (`styledef.cpp:266`, 0.65 sp in 4.7.4; 0.5 sp
    /// in legacy v3 styles), in fixed staff spaces.
    pub dot_dot_distance: i32,
    /// `Sid::stemSlashPosition` (`styledef.cpp:240`, 2.0 sp) in fixed staff
    /// spaces; `TLayout::layoutStemSlash` (`tlayout.cpp:5245-5246`).
    pub stem_slash_position: i32,
    /// `Sid::stemSlashAngle` (`styledef.cpp:241`, 40 degrees).
    pub stem_slash_angle_deg: f64,
    /// `Sid::stemSlashThickness` (`styledef.cpp:242`, 0.125 sp) in fixed
    /// staff spaces; `tlayout.cpp:5279`.
    pub stem_slash_thickness: i32,
    /// `Sid::useStraightNoteFlags` (`styledef.cpp:216`, false).
    pub use_straight_note_flags: bool,
    /// Stroke widths and beam lengths of the score style
    /// ([`crate::strokes::Strokes`]: `stemWidth`, `staffLineWidth`,
    /// `ledgerLineWidth`, `ledgerLineLength`, `beamWidth`, `beamMinLen`).
    pub strokes: crate::strokes::Strokes,
    /// LilyPond justification of the source
    /// ([`StyleSettings::ragged_lines`](scoretk_core::model::StyleSettings));
    /// `None` keeps `last_system_fill_limit`.
    pub ragged_lines: Option<RaggedLines>,
    /// // Port of `styledef.cpp:540` (`firstSystemIndentationValue` 5 sp):
    /// the left indent of the first system when the score opens with a
    /// vertical frame (title, subtitle, composer).
    pub first_system_indent: i32,
    /// Height of the hairpins, which follows the file's version.
    pub hairpin_positions: scoretk_core::model::HairpinPositions,
    /// Spatium in millimetres, to convert point font sizes into staff spaces.
    pub spatium_mm: f64,
    /// Millimetres of one staff space on the page as output (SVG `width` and
    /// `height`). The score's spatium on the print page. Screen and pixel
    /// pages keep their own: unlike `spatium_mm`, it follows no zoom.
    pub display_spatium_mm: f64,
    /// Height of the first-page VBox plus `frameSystemDistance` (7 sp),
    /// added above the first system. Zero when the score has no title frame.
    pub title_frame_height: i32,
    /// Gap between the leading title `VBox` and the first system: the frame's
    /// `<bottomGap>` (`dom/box.cpp:187`, used by `systemlayout.cpp:2911`)
    /// when one is set, otherwise `frameSystemDistance`.
    pub title_frame_bottom_gap: i32,
    /// Margins of the leading title `VBox`, in millimetres. `Some` only on a
    /// print page whose single title frame comes from a MuseScore `VBox`;
    /// screen geometries and host page sizes keep `None` (historical layout).
    pub title_frame_margins: Option<crate::frame_margins::FrameMargins>,
    /// `paddingToNotationAbove` (`styledef.cpp:141`), between a system and a
    /// following vertical frame. Zero for MuseScore files older than 4.60
    /// (measured).
    pub padding_to_notation_above: i32,
    /// `paddingToNotationBelow` (`styledef.cpp:142`), between a vertical
    /// frame and the following system. Zero for MuseScore files older than
    /// 4.60 (measured).
    pub padding_to_notation_below: i32,
    /// Whether the last measure of the piece may join the previous system by
    /// compression. True on screen and host page sizes (historical), false on
    /// print pages, which cut as soon as the width exceeds
    /// (`systemlayout.cpp:206`).
    pub squeeze_last_measure: bool,
    /// Bottom-aligned title-frame credits that the credit layout moved below
    /// a top-aligned one, as page-coordinate ink boxes. The first system must
    /// keep its own ink clear of them.
    pub descended_credits: Vec<crate::credits::DescendedCredit>,
    /// Vertical and text frames placed one by one; empty when the score has a
    /// title frame at most.
    pub vertical_frames: Vec<crate::vertical_frames::FrameBox>,
    /// Final positions of `vertical_frames`.
    pub placed_frames: Vec<crate::vertical_frames::Placed>,
    /// A screen geometry, which keeps the title frame alone.
    pub screen: bool,
    /// Page headers and footers, when the `header_footer` engraving option
    /// is on and the page is in page mode.
    pub header_footer: Option<crate::header_footer::HeaderFooter>,
    /// `StyleSettings::credit_bold_runs`.
    pub credit_bold_runs: bool,
    /// // Port of `styledef.cpp:55` (`staffDistance` 6.5 sp): gap between
    /// staves of different parts.
    pub staff_distance: i32,
    /// // Port of `styledef.cpp:57` (`akkoladeDistance` 6.5 sp): gap between
    /// staves of the same part (grand staff).
    pub akkolade_distance: i32,
    /// Stretch factors and bounds of the vertical spread pass
    /// (`styledef.cpp:62-70`, `verticalgapdata.cpp:71-128`).
    pub enable_vertical_spread: bool,
    pub spread_system: i32,
    pub spread_square_bracket: i32,
    pub spread_curly_bracket: i32,
    pub max_page_fill_spread: i32,
    pub min_staff_spread: i32,
    pub max_staff_spread: i32,
    pub max_system_spread: i32,
    pub max_akkolade_distance: i32,
    pub staff_upper_border: i32,
    pub staff_lower_border: i32,
    pub frame_system_distance: i32,
    pub instrument_name_offset: i32,
    /// Point sizes of the long and short instrument-name text styles
    /// (`styledef.cpp:1065,1081`).
    pub long_instrument_font_size: f64,
    pub short_instrument_font_size: f64,
    /// Vertical style positions of a `StaffText` (`staffTextPosAbove/Below`,
    /// `styledef.cpp:1319-1320`; the 3.x legacy styles differ, see
    /// `StyleSettings::staff_text_pos_above_sp`).
    pub staff_text_pos_above: i32,
    pub staff_text_pos_below: i32,
    /// // Port of `styledef.cpp:749` (`minVerticalDistance` 0.5 sp): clearance
    /// added once between two outlines that share an x range.
    pub min_vertical_distance: i32,
    /// // Port of `styledef.cpp:750` (`skylineMinHorizontalClearance` 0.25 sp).
    pub skyline_clearance: i32,
    /// Rehearsal-mark frame and autoplace clearance, in fixed staff spaces
    /// (`styledef.cpp:1370-1371,1379`): padding 0.5 sp, pen 0.16 sp,
    /// `rehearsalMarkMinDistance` 0.5 sp.
    pub rehearsal_mark_frame_padding: i32,
    pub rehearsal_mark_frame_width: i32,
    /// Corner radius of the rehearsal-mark frame (`rehearsalMarkFrameRound`,
    /// `styledef.cpp:1372`: 0 in 4.7.4, `0.403` sp in 1.x–3.01).
    pub rehearsal_mark_frame_round: i32,
    pub rehearsal_mark_min_distance: i32,
    /// // Port of `styledef.cpp:527` (`mmRestNumberPos` -0.5 sp): the ink
    /// centre of the MMRest number relative to the rest's middle-line origin
    /// (`dom/mmrest.cpp:82-98`).
    pub mm_rest_number_pos: i32,
    /// // Port of `styledef.cpp:529` (`mmRestNumberMaskHBar`): interrupt the
    /// MMRest bar around its number (`tdraw.cpp:2288-2296`).
    pub mm_rest_number_mask_h_bar: bool,
    /// // Port of `styledef.cpp:528` (`mmRestBetweenStaves`): a multi-staff
    /// part centres the MMRest number between its staves instead of showing
    /// it above the first one (`dom/mmrest.cpp:49-60`,
    /// `systemlayout.cpp:3269-3290`).
    pub mm_rest_between_staves: bool,
    /// // Port of `styledef.cpp:521` (`singleMeasureMMRestUseNormalRest`,
    /// true): a one-measure MMRest is drawn as a normal whole rest instead of
    /// the modern thick bar (`MMRest::isOldStyle`, `dom/mmrest.cpp:75-80`).
    pub single_measure_mm_rest_use_normal_rest: bool,
    /// // Port of `styledef.cpp:522` (`singleMeasureMMRestShowNumber`, true):
    /// whether the number "1" of an old-style one-measure MMRest is shown
    /// (`MMRest::shouldShowNumberByDefault`, `dom/mmrest.cpp:57-68`).
    pub single_measure_mm_rest_show_number: bool,
    /// // Port of `styledef.cpp` (`mmRestShowMeasureNumberRange`): draw the
    /// covered-measure range under the bar. The Magnificat style sets it to 0
    /// and the MuseScore 4.7.4 reference shows no range.
    pub mm_rest_show_measure_number_range: bool,
    /// // Port of `styledef.cpp:1251` (`mmRestRangeBracketType`):
    /// `MMRestRangeBracketType` 0 brackets, 1 parentheses, 2 none
    /// (`dom/mmrestrange.cpp:92-106`).
    pub mm_rest_range_bracket_type: u8,
    /// // Port of `styledef.cpp:1256` (`mmRestRangeFontStyle`): the style is
    /// a `FontStyle` mask whose bit 1 is italic (`types.h`).
    pub mm_rest_range_italic: bool,
    /// // Port of `styledef.cpp:75` (`lyricsPosBelow` 3 sp).
    pub lyrics_pos_below: i32,
    /// // Port of `styledef.cpp:76` (`lyricsMinTopDistance` 1 sp).
    pub lyrics_min_top_distance: i32,
    /// // Port of `styledef.cpp:77` (`lyricsMinBottomDistance` 1.5 sp).
    pub lyrics_min_bottom_distance: i32,
    /// // Port of `styledef.cpp:79` (`lyricsLineHeight` 1.0), fixed 1024 = 1.0.
    pub lyrics_line_height: i32,
    /// // Port of `styledef.cpp:92` (`lyricsDashYposRatio` 0.5): the dash
    /// segment's baseline shift in x-heights (`dom/lyricsline.cpp:181-191`).
    pub lyrics_dash_y_pos_ratio: f64,
    /// // Port of `styledef.cpp:80-83,89-91`: hyphen dash and melisma extender
    /// geometry, in fixed staff spaces. `LyricsLayout::layoutDashes` uses the
    /// dash length/pad/force for a `Begin`/`Middle` syllable without melisma
    /// ticks; `layoutMelismaLine` uses the melisma pad and `lyricsLineThickness`
    /// for a syllable that carries a melisma.
    pub lyrics_dash_min: i32,
    pub lyrics_dash_max: i32,
    pub lyrics_dash_pad: i32,
    pub lyrics_dash_force: bool,
    pub lyrics_dash_width: i32,
    pub lyrics_melisma_pad: i32,
    /// Point size of the lyric style (`lyricsOddFontSize`, 10 pt by
    /// default) and whether it follows the staff space
    /// (`lyricsOddFontSpatiumDependent`, true). A spatium-dependent point size
    /// is measured against MuseScore's 1.75 mm default spatium
    /// (`TextFragment::calculatedFontSize`, `dom/textbase.cpp:935-947`), not
    /// against the score's own spatium. // Port of `LyricsLayout::layout`.
    pub lyric_font_size: f64,
    pub lyric_font_spatium_dependent: bool,
    /// Tempo text and metronome symbol styles (`tempoFontSize` 12 pt,
    /// `tempoFontStyle`, `tempoMusicalSymbolSize` 20 pt). The `FontStyle`
    /// mask is MuseScore's: bit 0 bold, bit 1 italic (`types.h`).
    // Source: MuseScore 4.7.4 `styledef.cpp:1149,1152,2181`.
    pub tempo_font_size: f64,
    pub tempo_font_style: u8,
    pub tempo_musical_symbol_size: f64,
    /// Whether `musicalTextFont` is « Leland Text »: the tempo `<sym>` then
    /// uses the text-metric Leland glyphs instead of the notation ones.
    pub tempo_symbol_text_font: bool,
    /// Rehearsal-mark style (`rehearsalMarkFontSize` 14 pt,
    /// `rehearsalMarkFontStyle` bold). // `styledef.cpp:1363,1368`.
    pub rehearsal_mark_font_size: f64,
    pub rehearsal_mark_font_style: u8,
    /// Whether measure numbers follow the staff space
    /// (`measureNumberFontSpatiumDependent`): 4.7.4 defaults to false,
    /// 4.7.3 and earlier style files say true.
    pub measure_number_font_spatium_dependent: bool,
    /// `measureNumberFontStyle` (`styledef.cpp:1214`, 4.7.4 default italic):
    /// bit 1 of the `FontStyle` mask is italic (`types.h`).
    pub measure_number_font_italic: bool,
    /// Measure-number selection and layout rules (`styledef.cpp:467-471,
    /// 1215-1231`; `measure.cpp:556-625`; `measurenumberlayout.cpp`).
    pub show_measure_number: bool,
    pub show_measure_number_one: bool,
    pub measure_number_interval: i32,
    pub measure_number_system: bool,
    pub measure_number_placement_mode: MeasureNumberPlacement,
    pub measure_number_below: bool,
    pub measure_number_h_placement: AlignH,
    pub measure_number_align_to_barline: bool,
    pub measure_number_pos_above: i32,
    pub measure_number_pos_below: i32,
    pub measure_number_min_distance: i32,
    /// SMuFL dynamic glyph scale (`dynamicsSize`, 1.0 = natural size). When
    /// present (read from a MuseScore style) the glyph mag is this value
    /// instead of the point-size em formula.
    // Source: MuseScore 4.7.4 `engraving/style/styledef.cpp` (`Sid::dynamicsSize`,
    // default 1.0) and `dom/dynamic.cpp` (glyph mag = `dynamicsSize`).
    pub dynamics_size: Option<f64>,
    /// `expressionFontSize` in points (`styledef.cpp:1129`).
    pub expression_font_size: f64,
    /// `dynamicsPosAbove` / `dynamicsPosBelow`: baseline of a dynamic from
    /// the top and bottom staff lines.
    pub dynamics_pos_above: i32,
    pub dynamics_pos_below: i32,
    /// Place dynamics above vocal staves.
    // Source: MuseScore 4.7.4 `styledef.cpp` Sid::dynamicsHairpinsAboveForVocalStaves.
    pub dynamics_above_vocal_staves: bool,
    /// Per-part vocal flag bitmask (see `is_vocal_instrument`).
    // Source: MuseScore 4.7.4 `dom/engravingitem.cpp`
    // setPlacementBasedOnVoiceAssignment() tests `isVocalInstrument()`.
    pub vocal_parts_mask: u64,
    /// Bit `i` is set when part `i` is normally written on several staves:
    /// its dynamics and hairpins are centred between them.
    pub multi_staff_parts_mask: u64,
    /// Verovio `lyricSize` converted to a fixed em (1/1024 staff space).
    /// Overrides `lyric_font_size` in the lyric em only; `None` keeps the
    /// MuseScore 10 pt style byte for byte.
    pub lyric_em_override: Option<i32>,
    /// Verovio `lyricSize` in its original MEI unit, kept alongside the em so
    /// that chord symbols can keep their 12/10 ratio to the effective lyric
    /// em rather than convert the 12 pt style at the page's spatium. `None`
    /// keeps every style em (the print / MuseScore path).
    pub lyric_size_mei: Option<f64>,
    /// Screen-only scale of frame text (titles, composer, subtitle). Print
    /// geometry keeps 1.0; a small screen scales credit runs down to its own
    /// printable width so a 22 pt title cannot overrun a 600 px page.
    pub text_scale: f64,
    /// Caller multiplier of every text style (credits, lyrics, measure
    /// numbers, instrument names). It multiplies `text_scale` for frame
    /// credits and applies to the other text on its own. 1.0 is a no-op and
    /// it never changes the staff size.
    pub user_text_scale: f64,
    /// Extra multiplier of spatium-dependent text only (lyrics, tempo,
    /// rehearsal marks, dynamics, instrument names), so a screen viewer can
    /// keep notation text readable when it zooms the staff out: such text is
    /// measured against MuseScore's default spatium, and the serve geometry
    /// sets this to `reference staff px / effective staff px`, which makes
    /// its pixel size independent of the zoom. Frame text and
    /// spatium-independent text ignore it. 1.0 on the print path.
    pub notation_text_scale: f64,
    /// Verovio `condense: "auto"` / MuseScore `hideEmptyStaves`: hide staves
    /// with no note in a system, except the first system.
    pub hide_empty_staves: bool,
    /// Ne pas masquer les portées vides du premier système
    /// (`dontHideStavesInFirstSystem`, défaut vrai comme MuseScore).
    pub dont_hide_staves_in_first_system: bool,
    /// Break beams between notes of different syllables on sung staves.
    /// Source: LilyPond `lily/auto-beam-engraver.cc` `set_beaming` breaks at a
    /// lyric event (`lyrics_.size() == 1`); notes of the same melisma (no new
    /// lyric) keep their beam. Default true.
    pub syllabic_beams: bool,
    /// Volta bracket style (`styledef.cpp:613-636,1972`), in fixed staff
    /// spaces where applicable.
    pub volta_pos_above: i32,
    pub volta_hook: i32,
    pub volta_line_width: i32,
    pub volta_font_size: f64,
    pub volta_font_style: u8,
    pub volta_offset_x: i32,
    pub volta_offset_y: i32,
    pub volta_align_start_before_key_sig: bool,
    pub volta_align_end_left_of_barline: bool,
    pub volta_min_distance: i32,
    /// `barNoteDistance` (`styledef.cpp:143`, 1.25 sp), used by
    /// `Volta::linePos` at a system start and by `computeMinMeasureWidth`.
    pub bar_note_distance: i32,
    /// `barAccidentalDistance` (`styledef.cpp:144`, 0.65 sp): distance from
    /// the bar line to a first accidental (`computeMinMeasureWidth`, `:1035`).
    pub bar_accidental_distance: i32,
    /// `minMeasureWidth` (`styledef.cpp:143`, 8 sp; legacy 1.x 4 sp, 2.x-3.x
    /// 5 sp): minimum width of a measure (`computeMinMeasureWidth`, `:1015`).
    pub min_measure_width: i32,
    /// Open-ended line margins (`styledef.cpp:576-578`): start after a
    /// system header (1 sp), end before a bar line (0.25 sp) and start after
    /// a preceding bar line (0.65 sp).
    pub header_to_line_start_distance: i32,
    pub line_end_to_barline_distance: i32,
    /// `systemHeaderDistance` (2.5 sp), `systemHeaderTimeSigDistance` (2 sp),
    /// `endBarWidth` (0.55 sp) and `endBarDistance` (0.37 sp): the spacing of
    /// a start-repeat bar line after a system header
    /// (`horizontalspacing.cpp:1348-1362`).
    pub system_header_distance: i32,
    pub system_header_time_sig_distance: i32,
    pub end_bar_width: i32,
    pub end_bar_distance: i32,
    /// Header margins and padding table distances (`styledef.cpp:144,174-183,
    /// 253-254`, `paddingtable.cpp:116-160`).
    pub bar_width: i32,
    pub clef_left_margin: i32,
    pub keysig_left_margin: i32,
    pub timesig_left_margin: i32,
    pub clef_key_right_margin: i32,
    pub clef_key_distance: i32,
    pub clef_timesig_distance: i32,
    pub key_timesig_distance: i32,
    pub keysig_accidental_distance: i32,
    pub keysig_natural_distance: i32,
    /// Fretboard-diagram geometry and typography, frozen from the style
    /// (`styledef.cpp:356-357, 440-462, 513, 1330-1360`): distances in fixed
    /// staff spaces, the percussion number position/suffix, and the two
    /// number/fingering point sizes (drawn in Edwin, see `fret_diagram.rs`).
    pub harmony_fret_dist: i32,
    pub min_harmony_distance: i32,
    pub chord_alignment_to_fretboard: AlignH,
    pub fret_num_pos: i32,
    pub fret_y: i32,
    pub fret_min_distance: i32,
    pub fret_string_spacing: i32,
    pub fret_fret_spacing: i32,
    pub fret_dot_spatium_size: i32,
    pub fret_nut_thickness: i32,
    pub fret_use_custom_suffix: bool,
    pub fret_custom_suffix: String,
    pub barre_appearance_slur: bool,
    pub barre_line_width: f64,
    pub fret_style_extended: bool,
    pub fret_num_font_size: f64,
    pub fret_num_font_spatium_dependent: bool,
    pub fret_fingering_font_size: f64,
    pub fret_fingering_font_spatium_dependent: bool,
}

impl Default for PageSpec {
    fn default() -> Self {
        Self {
            printable_width: 103 * SP,
            margin_left: 9 * SP,
            margin_top: 9 * SP,
            margin_bottom: 9 * SP,
            page_height: 170 * SP,
            min_system_distance: 8704, // styledef.cpp:58 (8.5 sp)
            min_system_spread: 8704,   // styledef.cpp:66 (8.5 sp)
            max_system_distance: 15 * SP,
            last_system_fill_limit: 307,
            bracketed_accidental_padding: 179, // styledef.cpp:245 (0.175 sp)
            dot_note_distance: 512,            // styledef.cpp:264 (0.5 sp)
            dot_dot_distance: 665,             // styledef.cpp:266 (0.65 sp)
            stem_slash_position: 2 * SP,       // styledef.cpp:240 (2.0 sp)
            stem_slash_angle_deg: 40.0,        // styledef.cpp:241
            stem_slash_thickness: SP / 8,      // styledef.cpp:242 (0.125 sp)
            use_straight_note_flags: false,    // styledef.cpp:216
            strokes: crate::strokes::Strokes::default(),
            ragged_lines: None,
            first_system_indent: 0,
            hairpin_positions: Default::default(),
            spatium_mm: 1.75,
            display_spatium_mm: 1.75,
            title_frame_height: 0,
            title_frame_bottom_gap: 7 * SP,
            title_frame_margins: None,
            padding_to_notation_above: 2 * SP,
            padding_to_notation_below: 2 * SP,
            squeeze_last_measure: true,
            vertical_frames: Vec::new(),
            placed_frames: Vec::new(),
            screen: false,
            header_footer: None,
            descended_credits: Vec::new(),
            credit_bold_runs: false,
            staff_distance: 6656,
            akkolade_distance: 6656,
            enable_vertical_spread: true,
            spread_system: 2560,
            spread_square_bracket: 1229,
            spread_curly_bracket: 1126,
            max_page_fill_spread: 6144,
            min_staff_spread: 3584,
            max_staff_spread: 20 * SP,
            max_system_spread: 32 * SP,
            max_akkolade_distance: 6656,
            staff_upper_border: 7 * SP,
            staff_lower_border: 7 * SP,
            frame_system_distance: 7 * SP,
            instrument_name_offset: SP,
            long_instrument_font_size: 10.0,
            short_instrument_font_size: 10.0,
            staff_text_pos_above: -SP,
            staff_text_pos_below: 5 * SP / 2,
            min_vertical_distance: SP / 2,
            skyline_clearance: SP / 4,
            rehearsal_mark_frame_padding: SP / 2,
            rehearsal_mark_frame_width: (16 * SP) / 100,
            rehearsal_mark_frame_round: 0,
            rehearsal_mark_min_distance: SP / 2,
            mm_rest_number_pos: -SP / 2,     // styledef.cpp:527 (-0.5 sp)
            mm_rest_number_mask_h_bar: true, // styledef.cpp:529
            mm_rest_between_staves: true,    // styledef.cpp:528
            single_measure_mm_rest_use_normal_rest: true, // styledef.cpp:521
            single_measure_mm_rest_show_number: true, // styledef.cpp:522
            mm_rest_show_measure_number_range: false, // styledef.cpp (MM rest range): off by default
            mm_rest_range_bracket_type: 0,            // styledef.cpp:1251 (BRACKETS)
            mm_rest_range_italic: true,               // styledef.cpp:1256 (Italic)
            lyrics_pos_below: 3 * SP,
            lyrics_min_top_distance: SP,
            lyrics_min_bottom_distance: 3 * SP / 2,
            lyrics_line_height: 1024,
            lyrics_dash_y_pos_ratio: 0.5,
            lyrics_dash_min: LYRIC_DASH_MIN,
            lyrics_dash_max: LYRIC_DASH_MAX,
            lyrics_dash_pad: LYRIC_DASH_PAD,
            lyrics_dash_force: true,
            lyrics_dash_width: LYRIC_LINE_WIDTH,
            lyrics_melisma_pad: LYRIC_MELISMA_PAD,
            lyric_font_size: 10.0,
            lyric_font_spatium_dependent: true,
            tempo_font_size: TEMPO_FONT_SIZE,
            tempo_font_style: 1,
            tempo_musical_symbol_size: TEMPO_SYMBOL_SIZE,
            tempo_symbol_text_font: true,
            rehearsal_mark_font_size: REHEARSAL_MARK_FONT_SIZE,
            rehearsal_mark_font_style: 1,
            measure_number_font_spatium_dependent: false,
            // `styledef.cpp:1214` (4.7.4): italic.
            measure_number_font_italic: true,
            // `styledef.cpp:467-471, 1215-1219, 1231`.
            show_measure_number: true,
            show_measure_number_one: false,
            measure_number_interval: 5,
            measure_number_system: true,
            measure_number_placement_mode: MeasureNumberPlacement::AboveSystem,
            measure_number_below: false,
            measure_number_h_placement: AlignH::Left,
            measure_number_align_to_barline: true,
            measure_number_pos_above: -2 * SP,
            measure_number_pos_below: 2 * SP,
            measure_number_min_distance: SP / 2,
            dynamics_size: None,
            expression_font_size: 10.0,
            dynamics_pos_above: DYNAMICS_POS_ABOVE,
            dynamics_pos_below: DYNAMICS_POS_BELOW,
            dynamics_above_vocal_staves: true,
            vocal_parts_mask: 0,
            multi_staff_parts_mask: 0,
            lyric_em_override: None,
            lyric_size_mei: None,
            text_scale: 1.0,
            user_text_scale: 1.0,
            notation_text_scale: 1.0,
            hide_empty_staves: false,
            dont_hide_staves_in_first_system: true,
            syllabic_beams: true,
            volta_pos_above: -3 * SP,
            volta_hook: 2253,      // 2.2 sp rounded like the style reader
            volta_line_width: 113, // 0.11 sp rounded like the style reader
            volta_font_size: 11.0,
            volta_font_style: 1,
            volta_offset_x: 614,  // 0.6 sp rounded
            volta_offset_y: 2253, // 2.2 sp rounded
            volta_align_start_before_key_sig: false,
            volta_align_end_left_of_barline: false,
            volta_min_distance: SP,
            bar_note_distance: 5 * SP / 4,
            bar_accidental_distance: 13 * SP / 20,
            min_measure_width: 8 * SP,
            header_to_line_start_distance: SP,
            line_end_to_barline_distance: SP / 4,
            system_header_distance: 5 * SP / 2,
            system_header_time_sig_distance: 2 * SP,
            end_bar_width: 563,    // 0.55 sp, `styledef.cpp:147`
            end_bar_distance: 379, // 0.37 sp, `styledef.cpp:149`
            bar_width: 184,        // 0.18 sp, `styledef.cpp:144`
            clef_left_margin: 768, // 0.75 sp, `styledef.cpp:174`
            keysig_left_margin: 512,
            timesig_left_margin: 645,
            clef_key_right_margin: 819,
            clef_key_distance: 768,
            clef_timesig_distance: 1024,
            key_timesig_distance: 1024,
            keysig_accidental_distance: 307,
            keysig_natural_distance: 410,
            harmony_fret_dist: SP,
            min_harmony_distance: SP / 2,
            chord_alignment_to_fretboard: AlignH::HCenter,
            fret_num_pos: 0,
            fret_y: SP,
            fret_min_distance: SP / 2,
            fret_string_spacing: 717,
            fret_fret_spacing: 717,
            fret_dot_spatium_size: SP / 2,
            fret_nut_thickness: 307,
            fret_use_custom_suffix: false,
            fret_custom_suffix: String::from("fr"),
            barre_appearance_slur: false,
            barre_line_width: 0.85,
            fret_style_extended: false,
            fret_num_font_size: 6.0,
            fret_num_font_spatium_dependent: true,
            fret_fingering_font_size: 6.0,
            fret_fingering_font_spatium_dependent: true,
        }
    }
}

impl PageSpec {
    /// Derives page geometry from the score's `<Style>` (`pagestyle.cpp:26-41`,
    /// `styledef.cpp:41-59`). A 3.x score with 10 mm margins and a 1.764 mm
    /// spatium has a 107.7 sp printable width, not the 4.x default 103 sp;
    /// using the default changed every measure width and every line break.
    /// Arithmetic stays in `f64` here (no libm call), then rounds to fixed
    /// staff spaces; the rest of the engraver stays fixed point.
    pub fn from_score(score: &Score) -> Self {
        Self::from_score_with_options(score, &crate::options::EngraveOptions::default())
    }

    /// Style-driven geometry with the caller's rendering options applied.
    /// Without options this is byte-for-byte `from_score`.
    pub fn from_score_with_options(
        score: &Score,
        options: &crate::options::EngraveOptions,
    ) -> Self {
        // Same gate as `vertical_frames::applies` for the options that turn
        // the page into a screen or a host-sized page rather than the print
        // page. Host geometries keep their historical title layout.
        let host = options.page_width_px.is_some()
            || options.page_height_px.is_some()
            || options.measure_range.is_some()
            || options.one_system_per_page;
        // The last-measure squeeze follows the page format only: it stays for
        // a host page size, the screen and `one_system_per_page`; a measure
        // range alone keeps the print rule (`systemlayout.cpp:206`).
        let squeeze_host = options.page_width_px.is_some()
            || options.page_height_px.is_some()
            || options.one_system_per_page;
        if options.page_width_px.is_none()
            && options.page_height_px.is_none()
            && options.scale == 1.0
            && options.lyric_size == crate::options::VEROVIO_LYRIC_SIZE
            && options.lyric_size_mei.is_none()
            && options.text_scale == 1.0
            && !options.hide_empty_staves
            && options.syllabic_beams
            && options.transpose_semitones == 0
        {
            let mut spec = Self::from_score_plain(score);
            if host {
                spec.title_frame_margins = None;
            }
            if squeeze_host {
                spec.squeeze_last_measure = true;
            }
            return spec;
        }
        let print = Self::from_score_plain(score);
        // Host values are bounded before any arithmetic sees them.
        let scale = crate::options::page_scale(options.scale);
        let bounded = |px: u32| px.min(crate::options::MAX_PAGE_PX);
        let page_px = (
            options.page_width_px.map(bounded),
            options.page_height_px.map(bounded),
        );
        let mut spec = match page_px {
            (Some(width), Some(height)) => match options.page_units {
                crate::options::PageUnits::Verovio => Self::for_verovio_px(width, height, scale),
                crate::options::PageUnits::Score | crate::options::PageUnits::Screen => {
                    Self::for_px(width, height, scale)
                }
            },
            (width, height) => {
                // A single pixel dimension is turned into staff spaces at the
                // pixels per staff space of `for_px` / `for_verovio_px`, which
                // include the zoom; the other one keeps the page's physical
                // size, whose staff spaces shrink as the zoom grows.
                let staff_px = match options.page_units {
                    crate::options::PageUnits::Verovio => crate::screen::verovio_staff_px(scale),
                    crate::options::PageUnits::Score | crate::options::PageUnits::Screen => {
                        f64::from(crate::screen::screen_staff_px_at(
                            width.unwrap_or(0),
                            height.unwrap_or(0),
                            scale,
                        ))
                    }
                };
                let to_sp = |px: u32| (f64::from(px) * SP as f64 / staff_px).round() as i32;
                let zoomed = |sp: i32| (f64::from(sp) / scale) as i32;
                let width_sp = width.map_or_else(
                    || zoomed(print.printable_width + 2 * print.margin_left),
                    to_sp,
                );
                Self {
                    spatium_mm: print.spatium_mm * scale,
                    // The margins alone may exceed a narrow zoomed page.
                    printable_width: width_sp.saturating_sub(2 * print.margin_left).clamp(
                        crate::options::MIN_PRINTABLE_WIDTH,
                        crate::options::MAX_PRINTABLE_WIDTH,
                    ),
                    page_height: height
                        .map_or_else(|| zoomed(print.page_height), to_sp)
                        .min(crate::options::MAX_PAGE_HEIGHT),
                    ..print
                }
            }
        };
        if let Some(mei) = options.lyric_size_mei {
            // Verovio compatibility: one MEI unit is half a staff space, and
            // `GetDrawingLyricFont(staffSize)` scales both the lyric font and
            // the staff space by the staff size, so the ratio is constant.
            // Set the em directly, before `user_text_scale`, to keep the exact
            // ratio at any spatium, zoom or text scale.
            spec.lyric_em_override = Some(crate::options::lyric_em_mei(mei));
            spec.lyric_size_mei = Some(mei);
        } else if options.lyric_size != crate::options::VEROVIO_LYRIC_SIZE {
            // Legacy scoretk-name path: scale the 10 pt MuseScore style.
            spec.lyric_font_size =
                print.lyric_font_size * options.lyric_size / crate::options::VEROVIO_LYRIC_SIZE;
        }
        if options.hide_empty_staves {
            spec.hide_empty_staves = true;
            // Verovio `condense: "auto"` keeps the first system (`condenseFirstPage: false`).
            spec.dont_hide_staves_in_first_system = true;
        }
        spec.syllabic_beams = options.syllabic_beams;
        spec.title_frame_height = print.title_frame_height;
        spec.title_frame_bottom_gap = print.title_frame_bottom_gap;
        spec.padding_to_notation_above = print.padding_to_notation_above;
        spec.padding_to_notation_below = print.padding_to_notation_below;
        spec.credit_bold_runs = print.credit_bold_runs;
        spec.ragged_lines = print.ragged_lines;
        if host || spec.screen {
            spec.title_frame_margins = None;
        }
        if squeeze_host || spec.screen {
            spec.squeeze_last_measure = true;
        }
        spec.text_scale = (spec.printable_width.max(1) as f64
            / print.printable_width.max(1) as f64)
            .clamp(0.0, 1.0);
        spec.user_text_scale = options.text_scale;
        spec
    }

    fn from_score_plain(score: &Score) -> Self {
        let style = &score.engraving.style;
        let spatium = style.spatium_mm.max(0.1);
        let to_fixed = |mm: f64| ((mm / spatium) * SP as f64 + 0.5) as i32;
        let left = style.page_odd_left_margin_in * 25.4;
        let top = style.page_odd_top_margin_in * 25.4;
        let bottom = style.page_odd_bottom_margin_in * 25.4;
        // The margins and bottom gap of the leading title `VBox`
        // (`systemlayout.cpp:2911`) only apply to the single title-frame path
        // (`credits.rs`, `vertical.rs`); a score with several frames lays each
        // one out in `vertical_frames.rs`.
        let title_frame = match score.engraving.vertical_frames.as_slice() {
            [frame] if frame.measure == 0 && frame.kind == VerticalFrameKind::Vertical => {
                Some(frame)
            }
            _ => None,
        };
        let title_frame_margins = title_frame.map(|frame| crate::frame_margins::FrameMargins {
            left: frame.left_margin,
            right: frame.right_margin,
            top: frame.top_margin,
            bottom: frame.bottom_margin,
        });
        let title_frame_bottom_gap = (title_frame
            .and_then(|frame| frame.bottom_gap)
            .unwrap_or(style.frame_system_distance_sp)
            * f64::from(SP)) as i32;
        Self {
            printable_width: to_fixed(style.page_printable_width_in * 25.4),
            margin_left: to_fixed(left),
            margin_top: to_fixed(top),
            margin_bottom: to_fixed(bottom),
            page_height: to_fixed(style.page_height_in * 25.4),
            last_system_fill_limit: (style.last_system_fill_limit * 1024.0) as i32,
            bracketed_accidental_padding: (style.bracketed_accidental_padding_sp * SP as f64)
                as i32,
            dot_note_distance: (style.dot_note_distance_sp * SP as f64) as i32,
            dot_dot_distance: (style.dot_dot_distance_sp * SP as f64) as i32,
            stem_slash_position: (style.stem_slash_position_sp * SP as f64).round() as i32,
            stem_slash_angle_deg: style.stem_slash_angle_deg,
            stem_slash_thickness: (style.stem_slash_thickness_sp * SP as f64).round() as i32,
            use_straight_note_flags: style.use_straight_note_flags,
            strokes: crate::strokes::Strokes::from_style(style),
            ragged_lines: style.ragged_lines,
            // `enableIndentationOnFirstSystem` is true by default in 4.x
            // (legacy 3.x style files disable it).
            first_system_indent: if style.enable_indentation_on_first_system {
                (style.first_system_indentation_sp * SP as f64) as i32
            } else {
                0
            },
            hairpin_positions: style.hairpin_positions,
            spatium_mm: spatium,
            display_spatium_mm: spatium,
            staff_distance: (style.staff_distance_sp * SP as f64) as i32,
            akkolade_distance: (style.akkolade_distance_sp * SP as f64) as i32,
            min_system_distance: (style.min_system_distance_sp * SP as f64) as i32,
            min_system_spread: (style.min_system_spread_sp * SP as f64) as i32,
            max_system_distance: (style.max_system_distance_sp * SP as f64) as i32,
            enable_vertical_spread: style.enable_vertical_spread,
            spread_system: (style.spread_system * SP as f64) as i32,
            spread_square_bracket: (style.spread_square_bracket * SP as f64) as i32,
            spread_curly_bracket: (style.spread_curly_bracket * SP as f64) as i32,
            max_page_fill_spread: (style.max_page_fill_spread_sp * SP as f64) as i32,
            min_staff_spread: (style.min_staff_spread_sp * SP as f64) as i32,
            max_staff_spread: (style.max_staff_spread_sp * SP as f64) as i32,
            max_system_spread: (style.max_system_spread_sp * SP as f64) as i32,
            max_akkolade_distance: (style.max_akkolade_distance_sp * SP as f64) as i32,
            staff_upper_border: (style.staff_upper_border_sp * SP as f64) as i32,
            staff_lower_border: (style.staff_lower_border_sp * SP as f64) as i32,
            frame_system_distance: (style.frame_system_distance_sp * SP as f64) as i32,
            instrument_name_offset: (style.instrument_name_offset_sp * SP as f64) as i32,
            long_instrument_font_size: style.long_instrument_font_size,
            short_instrument_font_size: style.short_instrument_font_size,
            staff_text_pos_above: (style.staff_text_pos_above_sp * SP as f64).round() as i32,
            staff_text_pos_below: (style.staff_text_pos_below_sp * SP as f64).round() as i32,
            min_vertical_distance: (style.min_vertical_distance_sp * SP as f64) as i32,
            skyline_clearance: (style.skyline_min_horizontal_clearance_sp * SP as f64) as i32,
            rehearsal_mark_frame_padding: (style.rehearsal_mark_frame_padding_sp * SP as f64)
                as i32,
            rehearsal_mark_frame_width: (style.rehearsal_mark_frame_width_sp * SP as f64) as i32,
            rehearsal_mark_frame_round: (style.rehearsal_mark_frame_round_sp * SP as f64) as i32,
            rehearsal_mark_min_distance: (style.rehearsal_mark_min_distance_sp * SP as f64) as i32,
            mm_rest_number_pos: (style.mm_rest_number_pos_sp * SP as f64) as i32,
            mm_rest_number_mask_h_bar: style.mm_rest_number_mask_h_bar,
            mm_rest_between_staves: style.mm_rest_between_staves,
            single_measure_mm_rest_use_normal_rest: style.single_measure_mm_rest_use_normal_rest,
            single_measure_mm_rest_show_number: style.single_measure_mm_rest_show_number,
            mm_rest_show_measure_number_range: style.mm_rest_show_measure_number_range,
            mm_rest_range_bracket_type: style.mm_rest_range_bracket_type,
            mm_rest_range_italic: style.mm_rest_range_font_style & 2 != 0,
            lyrics_pos_below: (style.lyrics_pos_below_sp * SP as f64) as i32,
            lyrics_min_top_distance: (style.lyrics_min_top_distance_sp * SP as f64) as i32,
            lyrics_min_bottom_distance: (style.lyrics_min_bottom_distance_sp * SP as f64) as i32,
            lyrics_line_height: (style.lyrics_line_height * 1024.0) as i32,
            lyrics_dash_y_pos_ratio: style.lyrics_dash_y_pos_ratio,
            lyrics_dash_min: (style.lyrics_dash_min_length_sp * SP as f64) as i32,
            lyrics_dash_max: (style.lyrics_dash_max_length_sp * SP as f64) as i32,
            lyrics_dash_pad: (style.lyrics_dash_pad_sp * SP as f64) as i32,
            lyrics_dash_force: style.lyrics_dash_force,
            lyrics_dash_width: (style.lyrics_dash_line_thickness_sp * SP as f64) as i32,
            lyrics_melisma_pad: (style.lyrics_melisma_pad_sp * SP as f64) as i32,
            lyric_font_size: style.lyrics_font_size,
            lyric_font_spatium_dependent: style.lyrics_font_spatium_dependent,
            tempo_font_size: style.tempo_font_size,
            tempo_font_style: style.tempo_font_style,
            tempo_musical_symbol_size: style.tempo_musical_symbol_size,
            tempo_symbol_text_font: style.musical_text_font_is_leland,
            rehearsal_mark_font_size: style.rehearsal_mark_font_size,
            rehearsal_mark_font_style: style.rehearsal_mark_font_style,
            measure_number_font_spatium_dependent: style.measure_number_font_spatium_dependent,
            measure_number_font_italic: style.measure_number_font_style & 2 != 0,
            show_measure_number: style.show_measure_number,
            show_measure_number_one: style.show_measure_number_one,
            measure_number_interval: style.measure_number_interval,
            measure_number_system: style.measure_number_system,
            measure_number_placement_mode: style.measure_number_placement_mode,
            measure_number_below: style.measure_number_v_placement == Placement::Below,
            measure_number_h_placement: style.measure_number_h_placement,
            measure_number_align_to_barline: style.measure_number_align_to_barline,
            measure_number_pos_above: (style.measure_number_pos_above_sp * SP as f64) as i32,
            measure_number_pos_below: (style.measure_number_pos_below_sp * SP as f64) as i32,
            measure_number_min_distance: (style.measure_number_min_distance_sp * SP as f64) as i32,
            dynamics_size: style.dynamics_size,
            expression_font_size: style.expression_font_size,
            dynamics_pos_above: (style.dynamics_pos_above_sp * SP as f64) as i32,
            dynamics_pos_below: (style.dynamics_pos_below_sp * SP as f64) as i32,
            dynamics_above_vocal_staves: style.dynamics_above_vocal_staves,
            vocal_parts_mask: score
                .parts
                .iter()
                .enumerate()
                .fold(0u64, |mask, (i, part)| {
                    if i < 64 && is_vocal_instrument(&part.instrument) {
                        mask | (1u64 << i)
                    } else {
                        mask
                    }
                }),
            multi_staff_parts_mask: crate::centering::multi_staff_parts_mask(&score.parts),
            lyric_em_override: None,
            lyric_size_mei: None,
            // // Port of `boxlayout.cpp` and `systemlayout.cpp`: a VBox on
            // page 1 pushes the first system down by its own height plus
            // `frameSystemDistance` (7 sp, styledef.cpp:139).
            title_frame_height: score
                .engraving
                .credits
                .iter()
                .filter(|credit| credit.page == 1)
                .map(|credit| (credit.vbox_height * SP as f64) as i32)
                .max()
                .map_or(0, |height| height + title_frame_bottom_gap),
            title_frame_bottom_gap,
            title_frame_margins,
            padding_to_notation_above: (style.padding_to_notation_above_sp * SP as f64).round()
                as i32,
            padding_to_notation_below: (style.padding_to_notation_below_sp * SP as f64).round()
                as i32,
            squeeze_last_measure: false,
            text_scale: 1.0,
            user_text_scale: 1.0,
            notation_text_scale: 1.0,
            // Port of MuseScore `StyleDef::hideEmptyStaves` /
            // `dontHideStavesInFirstSystem` (`styledef.cpp`): the style drives
            // the default; options may force hiding on (Verovio condense).
            hide_empty_staves: style.hide_empty_staves,
            dont_hide_staves_in_first_system: style.dont_hide_staves_in_first_system,
            syllabic_beams: true,
            descended_credits: Vec::new(),
            credit_bold_runs: style.credit_bold_runs,
            volta_pos_above: (style.volta_pos_above_sp * SP as f64).round() as i32,
            volta_hook: (style.volta_hook_sp * SP as f64).round() as i32,
            volta_line_width: (style.volta_line_width_sp * SP as f64).round() as i32,
            volta_font_size: style.volta_font_size,
            volta_font_style: style.volta_font_style,
            volta_offset_x: (style.volta_offset_x_sp * SP as f64).round() as i32,
            volta_offset_y: (style.volta_offset_y_sp * SP as f64).round() as i32,
            volta_align_start_before_key_sig: style.volta_align_start_before_key_sig,
            volta_align_end_left_of_barline: style.volta_align_end_left_of_barline,
            volta_min_distance: (style.volta_min_distance_sp * SP as f64).round() as i32,
            bar_note_distance: (style.bar_note_distance_sp * SP as f64) as i32,
            bar_accidental_distance: (style.bar_accidental_distance_sp * SP as f64) as i32,
            min_measure_width: (style.min_measure_width_sp * SP as f64).round() as i32,
            header_to_line_start_distance: (style.header_to_line_start_distance_sp * SP as f64)
                .round() as i32,
            line_end_to_barline_distance: (style.line_end_to_barline_distance_sp * SP as f64)
                .round() as i32,
            system_header_distance: (style.system_header_distance_sp * SP as f64).round() as i32,
            system_header_time_sig_distance: (style.system_header_time_sig_distance_sp * SP as f64)
                .round() as i32,
            end_bar_width: (style.end_bar_width_sp * SP as f64).round() as i32,
            end_bar_distance: (style.end_bar_distance_sp * SP as f64).round() as i32,
            bar_width: (style.bar_width_sp * SP as f64).round() as i32,
            clef_left_margin: (style.clef_left_margin_sp * SP as f64).round() as i32,
            keysig_left_margin: (style.keysig_left_margin_sp * SP as f64).round() as i32,
            timesig_left_margin: (style.timesig_left_margin_sp * SP as f64).round() as i32,
            clef_key_right_margin: (style.clef_key_right_margin_sp * SP as f64).round() as i32,
            clef_key_distance: (style.clef_key_distance_sp * SP as f64).round() as i32,
            clef_timesig_distance: (style.clef_timesig_distance_sp * SP as f64).round() as i32,
            key_timesig_distance: (style.key_timesig_distance_sp * SP as f64).round() as i32,
            keysig_accidental_distance: (style.keysig_accidental_distance_sp * SP as f64).round()
                as i32,
            keysig_natural_distance: (style.keysig_natural_distance_sp * SP as f64).round() as i32,
            harmony_fret_dist: (style.harmony_fret_dist_sp * SP as f64).round() as i32,
            min_harmony_distance: (style.min_harmony_distance_sp * SP as f64).round() as i32,
            chord_alignment_to_fretboard: style.chord_alignment_to_fretboard,
            fret_num_pos: style.fret_num_pos,
            fret_y: (style.fret_y_sp * SP as f64).round() as i32,
            fret_min_distance: (style.fret_min_distance_sp * SP as f64).round() as i32,
            fret_string_spacing: (style.fret_string_spacing_sp * SP as f64).round() as i32,
            fret_fret_spacing: (style.fret_fret_spacing_sp * SP as f64).round() as i32,
            fret_dot_spatium_size: (style.fret_dot_spatium_size_sp * SP as f64).round() as i32,
            fret_nut_thickness: (style.fret_nut_thickness_sp * SP as f64).round() as i32,
            fret_use_custom_suffix: style.fret_use_custom_suffix,
            fret_custom_suffix: style.fret_custom_suffix.clone(),
            barre_appearance_slur: style.barre_appearance_slur,
            barre_line_width: style.barre_line_width,
            fret_style_extended: style.fret_style_extended,
            fret_num_font_size: style.fret_num_font_size,
            fret_num_font_spatium_dependent: style.fret_num_font_spatium_dependent,
            fret_fingering_font_size: style.fret_fingering_font_size,
            fret_fingering_font_spatium_dependent: style.fret_fingering_font_spatium_dependent,
            vertical_frames: Vec::new(),
            placed_frames: Vec::new(),
            screen: false,
            header_footer: None,
        }
    }

    /// Converts a fixed staff-space coordinate to millimetres at this page's
    /// own spatium (`display_spatium_mm`).
    pub fn fixed_to_mm(&self, fixed: i32) -> f64 {
        (fixed as f64) * self.display_spatium_mm / SP as f64
    }

    /// Page width in millimetres.
    pub fn page_width_mm(&self) -> f64 {
        self.fixed_to_mm(self.printable_width + 2 * self.margin_left)
    }

    /// Page height in millimetres.
    pub fn page_height_mm(&self) -> f64 {
        self.fixed_to_mm(self.page_height)
    }
}

/// Start and end anchors of a beam centre line, in final page coordinates.
pub(crate) type BeamAxis = ((i32, i32), (i32, i32));

/// Distance between successive beams (`beamSpacing = 3`,
/// `beamlayout.cpp:328-331`: 3/4 sp). `beamWidth` and `beamMinLen` come from
/// the style (`Strokes::beam_width`, `Strokes::beam_min_len`).
pub(crate) const BEAM_DIST: i32 = 768;
/// // Port of `beamtremololayout.cpp:48` (`_maxSlopes`): the maximum slant
/// in quarter spaces for a given note interval (seconds, thirds, …).
const MAX_SLOPES: [i32; 8] = [0, 1, 2, 3, 4, 5, 6, 7];
/// // Port of `BeamTremoloLayout::minStemLength` (`beamtremololayout.cpp:88-100`):
/// minimum stem length in quarter spaces, indexed by beam count minus one.
pub(crate) const MIN_STEM_LENGTHS: [i32; 8] = [11, 13, 15, 18, 21, 24, 27, 30];

/// Beam geometry of one system: display items plus a stem override per
/// event (system-local event index).
#[derive(Default)]
struct BeamPlan {
    items: Vec<DisplayItem>,
    /// `Some((stem_up, stem_length))` for a chord whose stem must reach a
    /// beam instead of stopping at the default length.
    stems: Vec<Option<(bool, i32)>>,
    /// Items drawn for another staff (beams of moved chords).
    moved: Vec<crate::cross_staff::Moved>,
    /// What beams between two staves require of the distance between them.
    floors: Vec<crate::cross_staff::BeamFloor>,
    /// `Some((is_first, is_last))` for an event of a drawn beam group, in
    /// time order: the slur anchor needs the ends of the beam
    /// (`Beam::elements()` in `SlurTieLayout::slurPos`).
    beam_ends: Vec<Option<(bool, bool)>>,
    /// Centre-line anchors of the beam each event belongs to, in final page
    /// coordinates; read by the stem slash (`tlayout.cpp:5261-5264`).
    beam_axes: Vec<Option<BeamAxis>>,
}

fn round_quarter(value: i32) -> i32 {
    // Rust truncates toward zero; round half away from zero like C++'s
    // `std::round` (`beamtremololayout.cpp:703-704`).
    if value >= 0 {
        (value + 128) / 256 * 256
    } else {
        (value - 128) / 256 * 256
    }
}

// // Port of `BeamTremoloLayout::isBeamInsideStaff`
// (`beamtremololayout.cpp:324-330`), in quarter spaces.
fn is_beam_inside_staff(y_pos: i32, staff_lines: i32, allow_floater: bool) -> bool {
    let above_staff = if allow_floater { -2 } else { -3 };
    let below_staff = (staff_lines - 1) * 4 + if allow_floater { 2 } else { 3 };
    y_pos > above_staff && y_pos < below_staff
}

// // Port of `BeamTremoloLayout::isValidBeamPosition`
// (`beamtremololayout.cpp:385-415`), in quarter spaces.
fn is_valid_beam_position(
    is_up: bool,
    y_pos: i32,
    is_start: bool,
    is_ascending: bool,
    is_flat: bool,
    staff_lines: i32,
    is_outer: bool,
) -> bool {
    let slants_away = (is_up && is_ascending == is_start) || (!is_up && is_ascending != is_start);
    if !is_beam_inside_staff(y_pos, staff_lines, is_outer && (slants_away || is_flat)) {
        return true;
    }
    let y = y_pos + 8;
    if y % 4 == 2 {
        return false; // floater
    }
    if is_flat {
        return true;
    }
    if y % 4 == 0 {
        return true; // on line
    }
    if y % 4 == 3 {
        // sitting
        return is_ascending != is_start;
    }
    // hanging (y % 4 == 1)
    is_ascending == is_start
}

fn get_outer_beam_pos_offset(
    inner_beam: i32,
    beam_count: i32,
    staff_lines: i32,
    is_up: bool,
    beam_spacing: i32,
) -> i32 {
    let spacing = if is_up { -beam_spacing } else { beam_spacing };
    let mut offset = (beam_count - 1) * spacing;
    let mut is_inner = false;
    while offset != 0 && !is_beam_inside_staff(inner_beam + offset, staff_lines, is_inner) {
        offset -= spacing;
        is_inner = true;
    }
    offset
}

fn is_64th_beam_exception(beam_spacing: i32, y_pos: i32, staff_lines: i32) -> bool {
    if beam_spacing == 4 {
        return false;
    }
    y_pos == 2 || y_pos == staff_lines * 4 - 2 || y_pos == staff_lines * 4 - 6 || y_pos == -2
}

#[allow(clippy::too_many_arguments)]
fn find_valid_beam_offset(
    is_up: bool,
    outer: i32,
    beam_count: i32,
    staff_lines: i32,
    is_start: bool,
    is_ascending: bool,
    is_flat: bool,
    beam_spacing: i32,
) -> i32 {
    let mut is_beam_valid = false;
    let mut offset = 0i32;
    let inner_beam = outer + (beam_count - 1) * if is_up { beam_spacing } else { -beam_spacing };
    let mut guard = 0;
    while !is_beam_valid && guard < 64 {
        guard += 1;
        while !is_valid_beam_position(
            is_up,
            inner_beam + offset,
            is_start,
            is_ascending,
            is_flat,
            staff_lines,
            beam_count < 2,
        ) {
            offset += if is_up { -1 } else { 1 };
        }
        let outer_most = inner_beam
            + offset
            + get_outer_beam_pos_offset(
                inner_beam + offset,
                beam_count,
                staff_lines,
                is_up,
                beam_spacing,
            );
        if is_valid_beam_position(
            is_up,
            outer_most,
            is_start,
            is_ascending,
            is_flat,
            staff_lines,
            true,
        ) || (beam_count == 4 && is_64th_beam_exception(beam_spacing, outer_most, staff_lines))
        {
            is_beam_valid = true;
        } else {
            offset += if is_up { -1 } else { 1 };
        }
    }
    offset
}

#[allow(clippy::too_many_arguments)]
fn set_valid_beam_positions(
    is_up: bool,
    is_flat: bool,
    is_ascending: bool,
    is_start_dictator: bool,
    dictator: &mut i32,
    pointer: &mut i32,
    beam_count_d: i32,
    beam_count_p: i32,
    staff_lines: i32,
    beam_spacing: i32,
) {
    let mut are_beams_valid = false;
    let has3 = beam_count_d >= 3 || beam_count_p >= 3;
    let mut guard3 = 0;
    while !are_beams_valid && has3 && beam_spacing != 4 && guard3 < 64 {
        guard3 += 1;
        let dictator_inner =
            *dictator + (beam_count_d - 1) * if is_up { beam_spacing } else { -beam_spacing };
        let outer_dictator_offset = get_outer_beam_pos_offset(
            dictator_inner,
            beam_count_d,
            staff_lines,
            is_up,
            beam_spacing,
        );
        if outer_dictator_offset.abs() <= beam_spacing {
            break;
        }
        let offset_d = find_valid_beam_offset(
            is_up,
            *dictator,
            beam_count_d,
            staff_lines,
            is_start_dictator,
            false,
            true,
            beam_spacing,
        );
        let offset_p = find_valid_beam_offset(
            is_up,
            *pointer,
            beam_count_p,
            staff_lines,
            is_start_dictator,
            false,
            true,
            beam_spacing,
        );
        let offset = if offset_d == 0 { offset_p } else { offset_d };
        if *pointer == *dictator {
            *dictator += offset;
        }
        *pointer = *dictator;
        if offset == 0 {
            are_beams_valid = true;
        }
    }
    if is_flat {
        are_beams_valid = false;
    }
    // Guard against infinite loops: cap iterations.
    let mut guard = 0;
    while !are_beams_valid && guard < 64 {
        guard += 1;
        let offset_d = find_valid_beam_offset(
            is_up,
            *dictator,
            beam_count_d,
            staff_lines,
            is_start_dictator,
            is_ascending,
            is_flat,
            beam_spacing,
        );
        *dictator += offset_d;
        *pointer += offset_d;
        if is_flat {
            *pointer = *dictator;
            let mut curr_offset = 0i32;
            for &bc in &[beam_count_d, beam_count_p] {
                curr_offset = find_valid_beam_offset(
                    is_up,
                    *dictator,
                    bc,
                    staff_lines,
                    is_start_dictator,
                    is_ascending,
                    is_flat,
                    beam_spacing,
                );
                if curr_offset != 0 {
                    break;
                }
            }
            if curr_offset == 0 {
                are_beams_valid = true;
            } else {
                *dictator += curr_offset;
                *pointer += curr_offset;
            }
        } else {
            let offset_p = find_valid_beam_offset(
                is_up,
                *pointer,
                beam_count_p,
                staff_lines,
                !is_start_dictator,
                is_ascending,
                is_flat,
                beam_spacing,
            );
            *pointer += offset_p;
            if (is_up && *pointer <= *dictator) || (!is_up && *pointer >= *dictator) {
                *dictator = *pointer + if is_up { -1 } else { 1 };
            } else {
                are_beams_valid = true;
            }
        }
    }
}

/// Port of `beam_groups` (`beamlayout.cpp:622-809`) reduced to one question:
/// for a sequence of events of a single voice, which of them end up in a
/// beam group of at least two chords (and therefore draw no traditional
/// flag)? The returned vector has the same length as `events`; `true` means
/// "beamed, no flag". Shared by `plan_beams` and the atom pass so the two
/// never disagree about whether a chord carries a flag.
///
/// Each event is `(beams, beam_mode, beam_start, measure, is_rest, syllabic_break)`.
/// `syllabic_break` is true when any lyric syllable (Begin/Middle/End/Single)
/// starts on this chord, which forbids beaming it with the previous syllable
/// (LilyPond `auto-beam-engraver.cc` `set_beaming`, `lyrics_.size() == 1`).
pub(crate) fn beamed_flags(events: &[(u8, BeamMode, bool, usize, bool, bool)]) -> Vec<bool> {
    let mut result = vec![false; events.len()];
    for group in beamed_index_groups(events) {
        for index in group {
            result[index] = true;
        }
    }
    result
}

/// The groups behind [`beamed_flags`]: indices into `events` of each beam
/// holding at least two chords.
pub(crate) fn beamed_index_groups(
    events: &[(u8, BeamMode, bool, usize, bool, bool)],
) -> Vec<Vec<usize>> {
    // Group indices (into `events`) that belong to the same beam group.
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut current: Vec<usize> = Vec::new();
    for (index, &(beams, mode, beam_start, measure, is_rest, syllabic_break)) in
        events.iter().enumerate()
    {
        let close = |current: &mut Vec<usize>, groups: &mut Vec<Vec<usize>>| {
            if current.len() > 1 {
                groups.push(core::mem::take(current));
            } else {
                current.clear();
            }
        };
        // Any lyric syllable breaks the beam from the previous syllable,
        // then may start a beam for following melisma notes.
        if syllabic_break {
            close(&mut current, &mut groups);
            if beams > 0 && !is_rest {
                current.push(index);
            }
            continue;
        }
        if beam_no_continue(mode) {
            if mode == BeamMode::End && beams > 0 {
                current.push(index);
            }
            close(&mut current, &mut groups);
            continue;
        }
        if beam_start
            || matches!(
                mode,
                BeamMode::Begin | BeamMode::Begin16 | BeamMode::Begin32
            )
        {
            close(&mut current, &mut groups);
            current.push(index);
            continue;
        }
        let crosses_measure = current
            .last()
            .is_some_and(|&previous| events[previous].3 != measure);
        if crosses_measure && !beam_mode_mid(mode) {
            close(&mut current, &mut groups);
        }
        if !beam_mode_mid(mode) && (beams == 0 || is_rest) {
            close(&mut current, &mut groups);
            continue;
        }
        current.push(index);
    }
    if current.len() > 1 {
        groups.push(current);
    }
    // A group with at least two chords is beamed (no flags). Rests ride
    // along in a group but never make a lone chord "beamed": counting
    // them hid the flag width of an isolated eighth followed by rests.
    groups.retain(|group| {
        group
            .iter()
            .filter(|&&index| events[index].0 > 0 && !events[index].4)
            .count()
            >= 2
    });
    groups
}

fn beam_no_continue(mode: BeamMode) -> bool {
    matches!(mode, BeamMode::End | BeamMode::None)
}

fn beam_mode_mid(mode: BeamMode) -> bool {
    matches!(mode, BeamMode::Mid | BeamMode::Begin16 | BeamMode::Begin32)
}

/// // Port of `Beam::calcBeamBreaks` (`beam.cpp:186-231` in the 4.7.4
/// source): an explicit or time-signature `Begin16`/`Begin32` breaks the
/// corresponding beam levels. Rests with `Mid` never break a level; our
/// automatic `beam_mode` is already the `Groups` result, so no second
/// lookup is needed. Tuplets are not part of the reduced atom model.
pub(crate) fn calc_beam_breaks(event: &Atom, level: i32) -> (bool, bool) {
    let mode = event.beam_mode;
    if matches!(event.kind, AtomKind::Rest { .. } | AtomKind::MeasureRepeat)
        && matches!(mode, BeamMode::Mid | BeamMode::Begin16 | BeamMode::Begin32)
    {
        return match mode {
            BeamMode::Begin16 => (level > 0, false),
            BeamMode::Begin32 => (false, level > 1),
            _ => (false, false),
        };
    }
    (
        level >= 1 && mode == BeamMode::Begin16,
        level >= 2 && mode == BeamMode::Begin32,
    )
}

/// // Port of `BeamLayout::calcIsBeamletBefore` (`beamlayout.cpp:1059-1145`):
/// first chord → forward, last chord → backward; a following beam break or
/// a chord with fewer strokes on one side points toward that side; otherwise
/// a lone note that ends a beat subdivision hooks back. Our atoms carry no
/// tuplet, so that branch of the port is not represented here.
pub(crate) fn is_beamlet_before(
    events: &[(i32, &Atom)],
    group: &[usize],
    position: usize,
    level: i32,
) -> bool {
    if position == 0 {
        return false;
    }
    if position + 1 == group.len() {
        return true;
    }
    let current = events[group[position]].1;
    let next = events[group[position + 1]].1;
    let previous = events[group[position - 1]].1;
    let (next_break16, next_break32) = calc_beam_breaks(next, level);
    let (current_break16, _) = calc_beam_breaks(current, i32::from(previous.beams));
    if (next_break16 && level >= 1) || (!current_break16 && next_break32 && level >= 2) {
        return true;
    }
    let mut previous_level = -1;
    for &index in group[..position].iter().rev() {
        if matches!(events[index].1.kind, AtomKind::Chord) {
            previous_level = i32::from(events[index].1.beams);
            break;
        }
    }
    let mut next_level = -1;
    for &index in &group[position + 1..] {
        if matches!(events[index].1.kind, AtomKind::Chord) {
            next_level = i32::from(events[index].1.beams);
            break;
        }
    }
    let (after16, after32) = calc_beam_breaks(current, i32::from(previous.beams));
    if after16 {
        previous_level = previous_level.min(1);
    } else if after32 {
        previous_level = previous_level.min(2);
    }
    let difference = next_level - previous_level;
    if difference != 0 {
        return difference < 0;
    }
    // `tickNext` is measured from the measure's start tick; atom ticks are
    // already relative to it (`atoms.rs:1700`). `timeStretch` is 1 without
    // tuplets (`beamlayout.cpp:1123-1141`).
    let large = current.ticks * 2;
    if large > 0 {
        let remainder = next.tick % large;
        if remainder <= 6 || (large - remainder) <= 6 {
            return true;
        }
    }
    false
}

/// // Port of `BeamLayout::createBeams` (`beamlayout.cpp:622-809`) and
/// `beamGraceNotes` (`:546-619`): walk the events of one voice and split
/// them at beam boundaries. `beamNoContinue` ends a group, `beamModeMid`
/// continues it, `Begin` starts a new one, `Auto` continues over rests and
/// short notes only while the strokes continue.
///
/// When `syllabic_beams` is on, any lyric syllable on a chord breaks the
/// beam: notes of different syllables are never beamed together, including
/// across an explicit beam from the author. Only a note with no lyric at all
/// (a melisma continuation) keeps the grouping. Source: LilyPond
/// `lily/auto-beam-engraver.cc` `set_beaming` breaks at a lyric event
/// (`lyrics_.size() == 1`).
pub(crate) fn syllable_breaks_beam(syllabic: scoretk_core::model::LyricsSyllabic) -> bool {
    matches!(
        syllabic,
        scoretk_core::model::LyricsSyllabic::Begin
            | scoretk_core::model::LyricsSyllabic::Single
            | scoretk_core::model::LyricsSyllabic::Middle
            | scoretk_core::model::LyricsSyllabic::End
    )
}

pub(crate) fn beam_groups(
    events: &[(i32, &Atom)],
    voice: u32,
    syllabic_beams: bool,
) -> Vec<Vec<usize>> {
    let mut groups = Vec::new();
    let mut current: Vec<usize> = Vec::new();
    for (index, (_, event)) in events.iter().enumerate() {
        // Grace notes have beams of their own (`crate::grace_beams`); a main
        // beam continues over them.
        if event.voice != voice || event.grace {
            continue;
        }
        let mode = event.beam_mode;
        let close = |current: &mut Vec<usize>, groups: &mut Vec<Vec<usize>>| {
            if current.len() > 1 {
                groups.push(core::mem::take(current));
            } else {
                current.clear();
            }
        };
        // Any lyric syllable (Begin/Middle/End/Single) starts a fresh beam
        // group: notes of different syllables must not be beamed together on
        // sung staves, even when the author wrote an explicit beam. Only a
        // melisma continuation (no lyric at all) keeps the grouping.
        // Source: LilyPond lily/auto-beam-engraver.cc set_beaming breaks at a
        // lyric event (`lyrics_.size() == 1`).
        let syllabic_break = syllabic_beams
            && matches!(event.kind, AtomKind::Chord)
            && event
                .lyrics
                .iter()
                .any(|lyric| syllable_breaks_beam(lyric.syllabic));
        if syllabic_break {
            close(&mut current, &mut groups);
            if event.beams > 0
                && !matches!(event.kind, AtomKind::Rest { .. } | AtomKind::MeasureRepeat)
            {
                current.push(index);
            }
            continue;
        }
        if beam_no_continue(mode) {
            // // Port of `BeamLayout::createBeams` (`beamlayout.cpp:753-770`):
            // an `End` chord still joins the open beam before it is laid
            // out; only `None` discards the chord. Our former code dropped
            // every `End` chord, so a two-note MusicXML beam had no slab.
            if mode == BeamMode::End && event.beams > 0 {
                current.push(index);
            }
            close(&mut current, &mut groups);
            continue;
        }
        if event.beam_start
            || matches!(
                mode,
                BeamMode::Begin | BeamMode::Begin16 | BeamMode::Begin32
            )
        {
            close(&mut current, &mut groups);
            current.push(index);
            continue;
        }
        // `beamModeMid` keeps a beam open over a segment or measure
        // boundary (`beamlayout.cpp:660, 748`); only an explicit continuation
        // mode crosses a barline, never an auto-computed one.
        let crosses_measure = current
            .last()
            .is_some_and(|&previous| events[previous].1.measure != event.measure);
        if crosses_measure && !(beam_mode_mid(mode) && event.beam_explicit) {
            close(&mut current, &mut groups);
        }
        if event.beams == 0
            && !matches!(event.kind, AtomKind::Rest { .. } | AtomKind::MeasureRepeat)
            && !beam_mode_mid(mode)
        {
            close(&mut current, &mut groups);
            continue;
        }
        current.push(index);
    }
    if current.len() > 1 {
        groups.push(current);
    }
    groups
}

/// Scales a length expressed in the staff's spatium. `mag` is 1/1024, as in
/// [`crate::display::DisplayItem::scale_staff`].
pub(crate) fn staff_len(value: i32, mag: i32) -> i32 {
    value * mag / 1024
}

/// Scales an x offset from its segment's shared horizontal grid to the
/// staff's spatium. MuseScore's `Staff::staffMag` (`staff.cpp:977-1004`)
/// scales the whole staff, but our systems share one segment grid: only the
/// offsets *inside* a staff (stem side, flag, dot, accidental, ledger or
/// beam end) follow the magnitude, never the segment x itself. `mag == 1024`
/// is exact, so the default output stays byte-identical.
pub(crate) fn staff_x(anchor: i32, value: i32, mag: i32) -> i32 {
    if mag == 1024 {
        return value;
    }
    anchor + staff_len(value - anchor, mag)
}

/// A beam `plan_beams` draws: the events of its group, the chords among them
/// and the direction `Beam::layout1` gives them all.
pub(crate) struct DrawnBeam {
    pub(crate) group: Vec<usize>,
    pub(crate) chords: Vec<usize>,
    pub(crate) up: bool,
    /// Two chords joined by a tremolo, laid out as a beam.
    pub(crate) tremolo: bool,
}

/// The beams of one staff and their directions. Shared by `plan_beams` and by
/// the curve pass, which needs the final stem of a beamed chord before any
/// system exists: `BeamLayout::createBeams` runs while the measure is laid out
/// (`measurelayout.cpp:1041`), before ties and slurs take their direction.
/// `getMaxSlope` (`beamtremololayout.cpp:1252-1271`), in quarter spaces, for
/// a beam `width_sp` staff spaces long.
pub(crate) fn max_beam_slope(width_sp: i32) -> i32 {
    match width_sp {
        ..3 => 1,
        3..5 => 2,
        5..7 => 3,
        7..10 => 4,
        10..15 => 5,
        15..20 => 6,
        _ => 7,
    }
}

/// Left edge of the stem of a chord at `x`, or `x` for a rest.
///
/// `TLayout::layoutStem` (`tlayout.cpp:5143-5215`) and
/// `TLayout::layoutNote` (`tlayout.cpp:4570-4578`): the up stem occupies
/// `[anchor - stemWidth, anchor]` and the down stem `[anchor, anchor +
/// stemWidth]`; `StemLayout::stemPosX` (`stemlayout.cpp:187-198`) supplies
/// the SMuFL stem anchor.
pub(crate) fn beam_stem_x(x: i32, event: &Atom, up: bool, strokes: Strokes) -> i32 {
    // A beam group may contain a rest (an explicit `<Beam>` can span one).
    // Rests have no stem or notehead anchor; the slab still starts at their
    // segment x.
    let Some(chord) = event.chord.as_ref() else {
        return x;
    };
    let anchor = if up {
        chord.notes.first()
    } else {
        chord.notes.last()
    };
    let head = anchor.map_or("noteheadBlack", |note| note.head);
    let left = glyph(head).map_or(0, |g| units_to_fixed(g.bbox[0]));
    x - left + strokes.stem_left(stem_anchor_x(head, up), up)
}

/// Horizontal anchor of a beam endpoint, as
/// `BeamTremoloLayout::chordBeamAnchorX` (`rendering/score/
/// beamtremololayout.cpp:1293-1342`) distinguishes `Start` and `End`:
/// `Start` is the stem's left edge (`stemPosX - stemWidth` for an up stem,
/// `stemPosX` for a down stem) and `End` its right edge (`stemPosX` for an
/// up stem, `stemPosX + stemWidth` for a down stem). A rest or stemless
/// chord adds no stem width (`:1298-1305`).
///
/// `end == false` is `ChordBeamAnchorType::Start`, `end == true` is `End`.
pub(crate) fn beam_anchor_x(x: i32, event: &Atom, up: bool, strokes: Strokes, end: bool) -> i32 {
    let left = beam_stem_x(x, event, up, strokes);
    let has_stem = event
        .chord
        .as_ref()
        .is_some_and(|chord| crate::atoms::has_stem(chord.duration));
    if end && has_stem {
        left + strokes.stem_width
    } else {
        left
    }
}

pub(crate) fn drawn_beams(events: &[(i32, &Atom)], syllabic_beams: bool) -> Vec<DrawnBeam> {
    let mut beams = Vec::new();
    let mut voices = Vec::new();
    for (_, event) in events {
        if !voices.contains(&event.voice) {
            voices.push(event.voice);
        }
    }
    for voice in voices {
        for group in beam_groups(events, voice, syllabic_beams) {
            if group.iter().all(|&index| events[index].1.beams == 0) {
                continue;
            }
            // Automatically grouped tuplets/beams still use the default
            // stems here: their slant is governed by the tuplet beam
            // grouping of `Groups::actualBeamMode`, which this page-local
            // pass does not yet reproduce. Only groups anchored by an
            // explicit `<Beam>` or `BeamMode` are ported (P3 debt).
            let anchored = group.first().is_some_and(|&index| {
                events[index].1.beam_start || !matches!(events[index].1.beam_mode, BeamMode::Auto)
            });
            if !anchored {
                continue;
            }
            let chords: Vec<usize> = group
                .iter()
                .copied()
                .filter(|&index| events[index].1.chord.is_some())
                .collect();
            if chords.len() < 2 {
                continue;
            }
            // // Port of `Beam::layout1` (`beamlayout.cpp:237-238`) calling
            // `Measure::hasVoices(staffIdx, tick, len)` (`measure.cpp:2360-2419`):
            // only the measure of the first element is scanned, only voices
            // 1-3 count (the group's own one included, voice 0 never), and
            // only while they sound under the group. Atom ticks are relative
            // to their measure; gap and invisible rests have no atom.
            let first_element = events[group[0]].1;
            let group_start = first_element.tick;
            let last_group = events[group[group.len() - 1]].1;
            // A beam crossing the barline covers the rest of its first measure.
            let group_end = if last_group.measure == first_element.measure {
                last_group.tick + last_group.ticks
            } else {
                i32::MAX
            };
            let multi_voice = events.iter().any(|(_, event)| {
                event.measure == first_element.measure
                    && event.voice != 0
                    && event.tick < group_end
                    && event.tick + event.ticks > group_start
            });
            let explicit = events[group[0]].1.beam_dir;
            let moved = crate::cross_staff::beam_up(events, &chords);
            // // Port of `Beam::layout1` (`beamlayout.cpp:230-270`): an
            // explicit `<Beam><StemDirection>` wins. Otherwise a multi-voice
            // measure forces track parity, and a single-voice group follows
            // `ChordLayout::computeAutoStemDirection` over the sorted note
            // positions of *all* its chords (`chordlayout.cpp:1626-1643`),
            // not the first chord's own direction: A4-D5-C5-B4 nets downward
            // even though A4 alone wants an up stem.
            let up = match explicit {
                Some(StemDirection::Up) => true,
                Some(StemDirection::Down) => false,
                _ if moved.is_some() => moved == Some(true),
                _ if multi_voice => voice.is_multiple_of(2),
                _ => {
                    // `findChordWithCustomStemDirection`: an explicit chord
                    // direction is visible as a stem that disagrees with the
                    // automatic rule for its own notes.
                    let custom = group.iter().find_map(|&index| {
                        let chord = events[index].1.chord.as_ref()?;
                        let lines: Vec<i32> = chord.notes.iter().map(|note| note.line).collect();
                        (chord.stem_up != crate::atoms::auto_stem_up(&lines))
                            .then_some(chord.stem_up)
                    });
                    match custom {
                        Some(up) => up,
                        None => {
                            // `std::set<NotePosition>` sorts and dedupes.
                            let mut positions: Vec<i32> = group
                                .iter()
                                .filter_map(|&index| events[index].1.chord.as_ref())
                                .flat_map(|chord| chord.notes.iter().map(|note| note.line))
                                .collect();
                            positions.sort_unstable();
                            positions.dedup();
                            crate::atoms::auto_stem_up(&positions)
                        }
                    }
                }
            };
            beams.push(DrawnBeam {
                group,
                chords,
                up,
                tremolo: false,
            });
        }
    }
    // // Port of `TremoloLayout::calcIsUp` (`tremololayout.cpp:200-222`): the
    // two chords of a tremolo share a direction.
    for first in 0..events.len() {
        let Some(second) = crate::tremolos::pair(events, first) else {
            continue;
        };
        let chords = alloc::vec![first, second];
        let (start, stop) = (events[first].1, events[second].1);
        let multi_voice = events.iter().any(|(_, event)| {
            event.measure == start.measure
                && event.voice != 0
                && event.tick < stop.tick + stop.ticks
                && event.tick + event.ticks > start.tick
        });
        let explicit = start.stem_dir.or(stop.stem_dir);
        let up = match explicit {
            Some(direction) => direction == StemDirection::Up,
            None if multi_voice => start.voice.is_multiple_of(2),
            None => {
                let mut positions: Vec<i32> = chords
                    .iter()
                    .filter_map(|&index| events[index].1.chord.as_ref())
                    .flat_map(|chord| chord.notes.iter().map(|note| note.line))
                    .collect();
                positions.sort_unstable();
                positions.dedup();
                crate::atoms::auto_stem_up(&positions)
            }
        };
        beams.push(DrawnBeam {
            group: chords.clone(),
            chords,
            up,
            tremolo: true,
        });
    }
    beams.extend(crate::grace_beams::drawn(events));
    beams
}

/// // Port of `BeamTremoloLayout::calculateAnchors`
/// (`beamtremololayout.cpp:591-770`) and `computeDesiredSlant` (`:1094-1156`):
/// the beam's two ends sit on the default stem tips of the first and last
/// chords, quantised to quarter spaces; the slant is limited both by the
/// note interval and by the beam's width in staff spaces. The inner stems
/// are then extended to the beam line (`beamlayout.cpp:1262-1307`).
fn plan_beams(
    events: &[(i32, &Atom)],
    system_y: i32,
    mag: i32,
    syllabic_beams: bool,
    strokes: Strokes,
) -> BeamPlan {
    let mut plan = BeamPlan {
        items: Vec::new(),
        stems: vec![None; events.len()],
        moved: Vec::new(),
        floors: Vec::new(),
        beam_ends: vec![None; events.len()],
        beam_axes: vec![None; events.len()],
    };
    for beam in drawn_beams(events, syllabic_beams) {
        let DrawnBeam {
            group,
            chords,
            up,
            tremolo,
        } = beam;
        // A tremolo's strokes count as beams (`strokeCount`).
        let stroke_count = |index: usize| {
            events[index].1.beams + crate::tremolos::strokes(events[index].1.tremolo)
        };
        let first = chords[0];
        let last = chords[chords.len() - 1];
        if !events[first].1.grace && crate::cross_staff::is_between(events, &chords) {
            for &index in &group {
                plan.beam_ends[index] = Some((index == group[0], index == group[group.len() - 1]));
            }
            let items_start = plan.items.len();
            plan.floors.extend(crate::cross_staff::plan_between(
                events,
                &group,
                &chords,
                up,
                system_y,
                mag,
                &mut plan.items,
                &mut plan.stems,
                strokes,
            ));
            plan.moved.push(crate::cross_staff::Moved {
                items: items_start..plan.items.len(),
                move_by: None,
            });
            continue;
        }
        // A beam whose chords all moved to one staff is laid out there.
        let system_y = system_y + events[first].1.dy;
        let items_start = plan.items.len();
        if events[first].1.grace {
            for &index in &group {
                plan.beam_ends[index] = Some((index == group[0], index == group[group.len() - 1]));
            }
            crate::grace_beams::plan(
                events,
                &group,
                up,
                system_y,
                mag,
                &mut plan.items,
                &mut plan.stems,
                &mut plan.beam_axes,
                strokes,
            );
            continue;
        }
        // Override every chord of the group with the beam direction
        // (`beamlayout.cpp:169-199`, `layout1`). `ChordLayout::layoutStem`
        // then recomputes each stem with that direction
        // (`chordlayout.cpp:1608-1622`), which `plan.stems` carries.
        for &index in &chords {
            if let Some(chord) = &events[index].1.chord {
                let lines: Vec<i32> = chord.notes.iter().map(|note| note.line).collect();
                let heads: Vec<&str> = chord.notes.iter().map(|note| note.head).collect();
                let length = crate::tremolos::stem_length(
                    events[index].1.tremolo,
                    &lines,
                    &heads,
                    up,
                    chord.duration,
                    events[index].1.beams,
                    true,
                );
                plan.stems[index] = Some((up, length));
            }
        }
        // // Port of `beamtremololayout.cpp:1368-1375`: the anchor's note
        // is `downNote()` for an up beam and `upNote()` for a down beam,
        // i.e. precisely the line `place_chord` starts the stem from.
        // The old `min`/`max` pairing shifted the far end of a multi-note
        // chord by the height of the chord.
        let anchor_line = |index: usize| {
            let chord = events[index].1.chord.as_ref().unwrap();
            let lines = chord.notes.iter().map(|note| note.line);
            if up {
                lines.max().unwrap_or(4)
            } else {
                lines.min().unwrap_or(4)
            }
        };
        let start_line = anchor_line(first);
        let end_line = anchor_line(last);
        // The anchor is the stem tip in the group's direction, before
        // the beam is attached (quarter-space grid). Using the chord's
        // own direction here made an explicit down beam anchor above
        // its notes: `Beam::layout1` applies one direction to the whole
        // group (`beamlayout.cpp:169-199`).
        let anchor = |index: usize| {
            let chord = events[index].1.chord.as_ref().unwrap();
            let note_y = anchor_line(index) * HALF_SP;
            let stem_len = plan.stems[index].map_or(chord.stem_len, |(_, length)| length);
            let tip = if up {
                note_y - stem_len
            } else {
                note_y + stem_len
            };
            // The anchor of a two-chord tremolo is the middle of its
            // stroke, half a beam inside the stem tip
            // (`chordBeamAnchorY`, `beamtremololayout.cpp:1343-1366`).
            let inset = match (tremolo, up) {
                (false, _) => 0,
                (true, true) => strokes.beam_width / 2,
                (true, false) => -strokes.beam_width / 2,
            };
            round_quarter(tip + inset)
        };
        let start_y = anchor(first);
        let end_y = anchor(last);
        // // Port of `chordBeamAnchorX` (`beamtremololayout.cpp:1293-1328`):
        // a beam runs from the stem of its first chord to the stem of its
        // last one, not from their notehead origins. The old notehead x
        // left both ends one notehead width (~1.25 sp) short of the stems.
        let stem_x = |index: usize| beam_stem_x(events[index].0, events[index].1, up, strokes);
        let end_x = |index: usize, start: bool| {
            if tremolo {
                events[index].0 + crate::tremolos::anchor_x(events[index].1, up, start, strokes)
            } else {
                beam_anchor_x(events[index].0, events[index].1, up, strokes, !start)
            }
        };
        let x1 = end_x(first, true);
        let x2 = end_x(last, false);
        if x2 <= x1 {
            continue;
        }
        // The beam is drawn: its first and last elements are the outer
        // limits a slur anchor must clear (`SlurTieLayout::slurPos`,
        // `slurtielayout.cpp:459-462, 1400-1426`).
        // The chords of a tremolo are not beamed.
        for &index in group.iter().filter(|_| !tremolo) {
            plan.beam_ends[index] = Some((index == group[0], index == group[group.len() - 1]));
        }
        let width_sp = (x2 - x1) / SP;
        let max_slope = max_beam_slope(width_sp);
        let interval = (start_line - end_line).abs().min(7) as usize;
        // // Port of `getSlopeConstraint` (`beamtremololayout.cpp:1157-1178`):
        // an inner note more extreme than both ends forces a flat beam.
        // `Beam-CrossM1`'s second group (lines 5,3,4,6) is flat in 4.7.4;
        // the old heuristic slanted it by 0.25 sp per stem.
        let all_lines: alloc::vec::Vec<i32> = group
            .iter()
            .filter_map(|&index| events[index].1.chord.as_ref())
            .flat_map(|chord| chord.notes.iter().map(|note| note.line))
            .collect();
        let flat = all_lines.iter().copied().min().is_some_and(|line| {
            if up {
                line < start_line.min(end_line)
            } else {
                line > start_line.max(end_line)
            }
        }) || all_lines.iter().copied().max().is_some_and(|line| {
            if up {
                line > start_line.max(end_line)
            } else {
                line < start_line.min(end_line)
            }
        });
        let slant = if flat {
            0
        } else {
            max_slope.min(MAX_SLOPES[interval]) * if up { 1 } else { -1 }
        };
        let start_dictator = if up {
            start_line < end_line
        } else {
            start_line > end_line
        };
        let mut dictator = if start_dictator { start_y } else { end_y };
        let mut pointer = if start_dictator { end_y } else { start_y };
        let dictator_is_start = start_dictator;
        let ascending = start_line > end_line;
        let backwards = (dictator > pointer)
            != if dictator_is_start {
                ascending
            } else {
                !ascending
            };
        if backwards {
            dictator = pointer - slant * 256;
        } else {
            pointer = dictator + slant * 256;
        }
        // // Port of `offsetBeamWithAnchorShortening`
        // (`beamtremololayout.cpp:213-286`): the anchors of a flat beam
        // are moved one beam width toward the beam when the shortening
        // rule cannot be satisfied. Measured on `Beam-CrossM1`'s second
        // group (lines 5,3,4,6): 4.7.4 puts the beam 1.25 sp above the
        // staff and gives stems 3.5/2.5/3/4 sp; without this step both
        // were half a beam width short. Applying it to the anchors
        // themselves keeps the beam and the stems on the same line.
        if flat {
            let offset = if up {
                -strokes.beam_width
            } else {
                strokes.beam_width
            };
            dictator += offset;
            pointer += offset;
        }
        // // Port of `BeamTremoloLayout::offsetBeamToRemoveCollisions`
        // (`beamtremololayout.cpp:102-212`): the beam is anchored on the
        // first and last chords, so an inner note beyond both of them can
        // end up *above* an up beam (or below a down beam). Walk the inner
        // chords and move the beam away until it clears each stem anchor
        // and that stem reaches `minStemLength`. A flat beam moves both
        // ends together; a slanted one moves its shorter end first.
        // Without this pass the stem of the extreme inner note is drawn
        // backwards, which serialises as a `<rect height="-240">`.
        let tolerance = if up {
            -strokes.beam_width / 4
        } else {
            strokes.beam_width / 4
        };
        for (position, &index) in group.iter().enumerate() {
            if position == 0 || position + 1 == group.len() {
                continue;
            }
            let Some(chord) = events[index].1.chord.as_ref() else {
                continue;
            };
            let head = if up {
                chord.notes.first()
            } else {
                chord.notes.last()
            }
            .map_or("noteheadBlack", |note| note.head);
            let anchor = anchor_line(index) * HALF_SP + stem_anchor_offset(head, up);
            let anchor_x = stem_x(index);
            // `sameLineException` (`beamtremololayout.cpp:128-149`): an
            // inner chord on the same line as its outer neighbour needs
            // one quarter space less.
            let pitch_extreme = |index: usize| {
                let lines = events[group[index]]
                    .1
                    .chord
                    .as_ref()
                    .map(|chord| chord.notes.iter().map(|note| note.line))
                    .into_iter()
                    .flatten();
                if up {
                    lines.min().unwrap_or(4)
                } else {
                    lines.max().unwrap_or(4)
                }
            };
            let same_line = (position == 1 || position + 2 == group.len())
                && [0, group.len() - 1]
                    .iter()
                    .any(|&outer| pitch_extreme(position) == pitch_extreme(outer));
            let min_len = MIN_STEM_LENGTHS[usize::from(events[index].1.beams)
                .saturating_sub(1)
                .min(MIN_STEM_LENGTHS.len() - 1)]
                - i32::from(same_line);
            loop {
                let start = (if start_dictator { dictator } else { pointer }) + tolerance;
                let end = (if start_dictator { pointer } else { dictator }) + tolerance;
                let desired = start
                    + ((i64::from(end - start) * i64::from(anchor_x - x1) / i64::from(x2 - x1))
                        as i32);
                let slope = (dictator - pointer).abs() / 256;
                let reduction = if flat {
                    0
                } else if slope <= 3 {
                    256
                } else if slope <= 6 {
                    512
                } else {
                    768
                };
                let clears = if up {
                    desired <= anchor + reduction
                } else {
                    desired >= anchor - reduction
                };
                let min_stem = (desired - anchor).abs() / 256 + 1;
                if clears && min_stem >= min_len {
                    break;
                }
                let step = if up { -256 } else { 256 };
                if flat || (dictator - pointer).abs() == 256 {
                    dictator += step;
                    pointer += step;
                } else {
                    pointer += step;
                }
            }
        }
        // // Port of `setValidBeamPositions` (`beamtremololayout.cpp:446-510`):
        // snap each beam end to a valid position (line, sitting or hanging)
        // inside the staff so no end leaves a narrow white wedge against a
        // staff line. Quantisation operates in quarter spaces, hence the
        // /256 scaling; the outer staff has 5 lines.
        let beam_count_d = if start_dictator {
            i32::from(stroke_count(first))
        } else {
            i32::from(stroke_count(last))
        };
        let beam_count_p = if start_dictator {
            i32::from(stroke_count(last))
        } else {
            i32::from(stroke_count(first))
        };
        let mut d_q = dictator / 256;
        let mut p_q = pointer / 256;
        set_valid_beam_positions(
            up,
            slant == 0,
            ascending,
            start_dictator,
            &mut d_q,
            &mut p_q,
            beam_count_d.max(1),
            beam_count_p.max(1),
            5,
            3,
        );
        dictator = d_q * 256;
        pointer = p_q * 256;
        let y1 = if start_dictator { dictator } else { pointer };
        let y2 = if start_dictator { pointer } else { dictator };
        let beam_y =
            |x: i32| y1 + (i64::from(y2 - y1) * i64::from(x - x1) / i64::from(x2 - x1)) as i32;
        if !tremolo {
            let ax1 = staff_x(events[first].0, x1, mag);
            let ax2 = staff_x(events[last].0, x2, mag);
            let ay1 = system_y + staff_len(y1, mag);
            let ay2 = system_y + staff_len(y2, mag);
            for &index in &group {
                plan.beam_axes[index] = Some(((ax1, ay1), (ax2, ay2)));
            }
        }
        let max_beams = group
            .iter()
            .map(|&index| usize::from(events[index].1.beams))
            .max()
            .unwrap_or(0);
        if tremolo {
            for &index in &chords {
                let note_y = anchor_line(index) * HALF_SP;
                // `extendStem` takes the stem to the outer edge of the
                // stroke.
                let length = (beam_y(stem_x(index)) - note_y).abs() + strokes.beam_width / 2;
                plan.stems[index] = Some((up, length));
            }
            for stroke in
                crate::tremolos::pair_strokes(x1, y1, x2, y2, up, stroke_count(first), strokes)
            {
                plan.items.push(DisplayItem::beam(
                    ItemKind::TremoloTwoChord,
                    staff_x(events[first].0, stroke.x1, mag),
                    system_y + stroke.y1 - stroke.width / 2,
                    staff_x(events[last].0, stroke.x2, mag),
                    system_y + stroke.y2 - stroke.width / 2,
                    stroke.width,
                ));
            }
            continue;
        }
        for level in 0..max_beams {
            // One beam segment per maximal run of chords carrying this
            // level; a run of one chord becomes a beamlet
            // (`createBeamSegments`, beamlayout.cpp:947-1057).
            // Each run holds (group position, event index).
            let mut run: Vec<(usize, usize)> = Vec::new();
            // // Port of `beamlayout.cpp:1218-1248`: level 0 stays on the
            // stem tips, higher levels move *toward the noteheads* by
            // `beamDist * level`. Upstream computes
            // `upValue = up ? -1 : 1` and subtracts
            // `verticalOffset = beamDist * (level - adjust) * upValue`
            // from startY/endY; page y grows downward in both engines,
            // hence `+` for up stems and `-` for down stems.
            let offset = if up {
                (level as i32) * BEAM_DIST
            } else {
                -(level as i32) * BEAM_DIST
            };
            let flush = |run: &mut Vec<(usize, usize)>, plan: &mut BeamPlan| {
                if run.is_empty() {
                    return;
                }
                if run.len() == 1 {
                    // A lone chord at this level gets a beamlet of
                    // `beamMinLen` (`createBeamletSegment`,
                    // beamlayout.cpp:1316-1325): it starts at the stem
                    // and extends backward or forward along the beam's
                    // slope, on the notehead side of the primary beam.
                    // `extraBeamAdjust` counts overlapping higher-level
                    // segments upstream; none exist for level 1 here.
                    let (position, index) = run[0];
                    if events[index].1.chord.is_none() {
                        run.clear();
                        return;
                    }
                    let before = is_beamlet_before(events, &group, position, level as i32);
                    // `createBeamletSegment` (`beamlayout.cpp:1316-1325`):
                    // a backward hook starts at `End`, a forward one at
                    // `Start`; then extends by `beamMinLen`.
                    let origin =
                        beam_anchor_x(events[index].0, events[index].1, up, strokes, before);
                    let (x1, x2) = if before {
                        (origin - strokes.beam_min_len, origin)
                    } else {
                        (origin, origin + strokes.beam_min_len)
                    };
                    plan.items.push(DisplayItem::beam(
                        ItemKind::Beam,
                        staff_x(events[index].0, x1, mag),
                        system_y + beam_y(x1) + offset - strokes.beam_width / 2,
                        staff_x(events[index].0, x2, mag),
                        system_y + beam_y(x2) + offset - strokes.beam_width / 2,
                        strokes.beam_width,
                    ));
                    run.clear();
                    return;
                }
                let start_index = run[0].1;
                let end_index = run.last().unwrap().1;
                let sx = beam_anchor_x(
                    events[start_index].0,
                    events[start_index].1,
                    up,
                    strokes,
                    false,
                );
                let ex = beam_anchor_x(events[end_index].0, events[end_index].1, up, strokes, true);
                // // Port of `BeamLayout::createBeamSegment`
                // (`beamlayout.cpp:1165-1314`): one slab from the first
                // to the last chord of the run, at the level's offset
                // computed above.
                plan.items.push(DisplayItem::beam(
                    ItemKind::Beam,
                    staff_x(events[run[0].1].0, sx, mag),
                    system_y + beam_y(sx) + offset - strokes.beam_width / 2,
                    staff_x(events[run.last().unwrap().1].0, ex, mag),
                    system_y + beam_y(ex) + offset - strokes.beam_width / 2,
                    strokes.beam_width,
                ));
                // // Port of `beamlayout.cpp:1262-1307`: level 0 calls
                // `extendStem(chord, 0.0)`, so every stem stops on the
                // primary beam. For level > 0 with `frenchStyleBeams`
                // off, `computeStemLengthAdjustmentSteps` returns 0:
                // the inner 16th beam must *not* lengthen or shorten the
                // stem (the old code overwrote it at every level).
                if level == 0 {
                    for &(_, index) in run.iter() {
                        if events[index].1.chord.is_some() {
                            // `place_chord` measures the stem from the same
                            // anchor line used here; its far end is the
                            // beam's centre line at the stem's x
                            // (`tdraw.cpp:920-936` draws the thickness
                            // symmetrically around it).
                            let note_y = anchor_line(index) * HALF_SP;
                            let far_end = beam_y(stem_x(index));
                            let length = if up {
                                (note_y - far_end).max(0)
                            } else {
                                (far_end - note_y).max(0)
                            };
                            plan.stems[index] = Some((up, length));
                        }
                    }
                }
                run.clear();
            };
            for (position, &index) in group.iter().enumerate() {
                let event = events[index].1;
                let (broken16, broken32) = calc_beam_breaks(event, level as i32);
                if event.beams as usize > level && !(broken16 || broken32) {
                    run.push((position, index));
                } else {
                    flush(&mut run, &mut plan);
                    if event.beams as usize > level && (broken16 || broken32) {
                        // `createBeamSegments` restarts the run on the
                        // breaking chord (`beamlayout.cpp:1034-1036`).
                        run.push((position, index));
                    }
                }
            }
            flush(&mut run, &mut plan);
        }
        if events[first].1.staff_move != 0 {
            plan.moved.push(crate::cross_staff::Moved {
                items: items_start..plan.items.len(),
                move_by: Some(events[first].1.staff_move),
            });
        }
    }
    plan
}

/// Absolute x of every event of a system, in the same order as
/// `place_measure`. Shared by beam layout and drawing so both agree after
/// justification; a tick has one x for all staves.
fn system_events<'a>(
    atoms: &'a [MeasureAtom],
    system: &crate::breaking::SystemPlan,
    left: i32,
    grids: &[SharedMeasure],
) -> Vec<(i32, &'a Atom)> {
    let mut events = Vec::new();
    let mut measure_x = left;
    for (measure, atom) in atoms[system.first..system.first + system.count]
        .iter()
        .enumerate()
    {
        let grid = &grids[measure];
        measure_x += grid.lead;
        for event in &atom.events {
            events.push((shared_event_x(event, grid, measure_x), event));
        }
        measure_x += grid.end();
    }
    events
}

/// Unstretched advance of one segment. `HorizontalSpacing` assigns one x per
/// segment (`horizontalspacing.cpp:263-327`): several voices in that segment
/// share it, so only the segment's last chord/rest advances the cursor. The
/// former code advanced once per voice and stretched a two-voice system to
/// twice the printable width.
fn segment_span(atom: &MeasureAtom, index: usize) -> i32 {
    let event = &atom.events[index];
    if index + 1 < atom.events.len() {
        let next = &atom.events[index + 1];
        if !atom.segment_bases.is_empty()
            && next.segment == event.segment
            && matches!(
                event.kind,
                AtomKind::Chord | AtomKind::Rest { .. } | AtomKind::MeasureRepeat
            )
            && !event.grace
            && !next.grace
        {
            return 0;
        }
        next.x - event.x
    } else {
        atom.width - event.x
    }
}

/// Width budget of a measure: `(fixed, minimum, spring)`. Fixed segments
/// (headers, grace notes) and the incompressible demand of every chord/rest
/// span (`MeasureAtom::segment_minima`: note collisions and lyrics) never
/// move; only the rest of a chord/rest span is duration spring that
/// justification may stretch or a squeezed system may compress. // Port of
/// `HorizontalSpacing::justifySystem` (`horizontalspacing.cpp:198-212`):
/// only chord/rest springs are stretched; their width and `1 / stretch`
/// determine the force. Using the actual segment widths here (instead of
/// `3.5 sp * spring`) accounts for the minimum widths of short notes and
/// dotted heads, which can otherwise push the system past the right margin.
pub(crate) fn stretch_budget(atom: &MeasureAtom) -> (i32, i32, i32) {
    // Walk the *segment table*, not the event list: a staff can omit an event
    // at a segment that another staff of the same system occupies, and
    // `shared_measures` still advances the common grid there. Counting only
    // the events undercounted the stretchable width by exactly the amount a
    // system's final bar line then spent past the staff lines.
    let bases = &atom.segment_bases;
    if bases.is_empty() {
        let mut fixed = atom.events.first().map_or(0, |event| event.x);
        let mut stretch = 0;
        for index in 0..atom.events.len() {
            let width = segment_span(atom, index);
            if !atom.events[index].grace
                && matches!(
                    atom.events[index].kind,
                    AtomKind::Chord | AtomKind::Rest { .. } | AtomKind::MeasureRepeat
                )
            {
                stretch += width;
            } else {
                fixed += width;
            }
        }
        return (fixed, 0, stretch);
    }
    let mut fixed = bases[0];
    let mut minimum = 0;
    let mut spring = 0;
    for (segment, &base) in bases.iter().enumerate() {
        let next = bases.get(segment + 1).copied().unwrap_or(atom.width);
        let span = next - base;
        let is_spring = crate::timetick::is_spring(atom, segment);
        if is_spring {
            // The lyric and note demands are already part of this span
            // (`max(note width, lyric demand)`, `horizontalspacing.cpp:
            // 1216-1266`): keep them incompressible, so a squeezed system
            // can never put two syllables on top of each other. What is left
            // is duration spring.
            let min = atom
                .segment_minima
                .get(segment)
                .copied()
                .unwrap_or(0)
                .clamp(0, span);
            minimum += min;
            spring += span - min;
        } else {
            fixed += span;
        }
    }
    (fixed, minimum, spring)
}

/// One system-wide horizontal grid for a measure. MuseScore lays out a
/// `Segment` once for every staff of a system (`horizontalspacing.cpp:47-89`,
/// `:262-327`): its x is the same on all staves and its minimum width is the
/// largest per-staff shape. Header segments keep their own style x; only
/// chord/rest segments share these positions.
pub struct SharedMeasure {
    /// Unstretched x of every source segment, aligned across staves.
    pub bases: Vec<i32>,
    /// Justified x of every segment, plus the shared bar line's left edge at
    /// the end.
    pub xs: Vec<i32>,
    /// Width of the end bar line: rigid, after the justified springs.
    pub bar: i32,
    /// Room of the horizontal frames before the measure, not part of
    /// [`Self::end`]: a measure starts `lead` after the previous one ends.
    pub lead: i32,
}

impl SharedMeasure {
    pub(crate) fn end(&self) -> i32 {
        self.xs.last().copied().unwrap_or(0) + self.bar
    }
}

/// Builds the shared grid of every measure of a system. // Port of
/// `HorizontalSpacing::computeMinWidth` / `collectSegments`
/// (`horizontalspacing.cpp:47-89, 262-327`) and `stretchSegmentsToWidth`
/// (`:1087-1111`): one x per segment, the largest demand over all staves, and
/// one spring force per system. `atoms::compute` has already aligned the
/// segment bases across staves; the last segment ends at the widest staff's
/// bar line so a shifted head cannot pass it.
pub fn shared_measures(
    atoms: &[Vec<MeasureAtom>],
    system: &crate::breaking::SystemPlan,
) -> Vec<SharedMeasure> {
    let mut springs = Vec::new();
    let mut grids: Vec<SharedMeasure> = (system.first..system.first + system.count)
        .map(|measure| {
            let staves: Vec<&MeasureAtom> = atoms.iter().map(|all| &all[measure]).collect();
            let count = staves
                .iter()
                .map(|atom| atom.segment_bases.len())
                .max()
                .unwrap_or(0);
            let mut bases = if count == 0 {
                // Test atoms and callers that already collapsed the staves
                // carry no segment table: recover one from their events.
                let mut derived = Vec::new();
                for event in &staves[0].events {
                    let segment = usize::from(event.segment);
                    if segment == usize::from(u16::MAX) {
                        continue;
                    }
                    if derived.len() <= segment {
                        derived.resize(segment + 1, event.x);
                    }
                }
                if derived.is_empty() {
                    derived.push(staves[0].events.first().map_or(0, |event| event.x));
                }
                derived
            } else {
                (0..count)
                    .map(|segment| {
                        staves
                            .iter()
                            .filter_map(|atom| atom.segment_bases.get(segment).copied())
                            .max()
                            .unwrap_or(0)
                    })
                    .collect()
            };
            if bases.is_empty() {
                bases.push(0);
            }
            let width = staves.iter().map(|atom| atom.width).max().unwrap_or(0);
            let mut xs = Vec::with_capacity(bases.len() + 1);
            xs.push(bases[0]);
            for (segment, &base) in bases.iter().enumerate() {
                let next = bases.get(segment + 1).copied().unwrap_or(width);
                // One width for each gap. A stretched system scales the whole
                // span, as before. A squeezed one (`scale < 1024`, last
                // measure joined by compression) keeps every span's
                // incompressible demand, the largest over the staves, and
                // scales only the duration spring beyond it: the syllables'
                // minimum distance is never reduced.
                let span = next - base;
                let spring = staves
                    .iter()
                    .any(|atom| crate::timetick::is_spring(atom, segment));
                if spring {
                    // The spring of this segment (`crate::justify`).
                    let largest = |table: fn(&MeasureAtom) -> &Vec<i32>| {
                        staves
                            .iter()
                            .filter_map(|atom| table(atom).get(segment))
                            .copied()
                            .max()
                            .unwrap_or(0)
                    };
                    let stretch = largest(|atom| &atom.segment_stretch);
                    // Without a stretch table, only a squeezed span has a
                    // minimum to keep.
                    let minimum = if stretch > 0 || system.scale < 1024 {
                        largest(|atom| &atom.segment_minima).clamp(0, span)
                    } else {
                        0
                    };
                    springs.push(crate::justify::Spring {
                        measure: measure - system.first,
                        segment,
                        natural: span,
                        minimum,
                        stretch,
                        inside: if stretch > 0 {
                            crate::justify::right_aligned_width(&staves, segment, &bases, width)
                        } else {
                            0
                        },
                    });
                }
                let advance = if !spring {
                    span
                } else if system.min_scale < 1024 {
                    // `squeezeSystemToFit`'s second loop
                    // (`horizontalspacing.cpp:160-182`): the chord/rest
                    // segment itself is shrunk, so even its incompressible
                    // minimum scales, with no duration spring left. The note
                    // demand gives first: lyric and chord-symbol distances
                    // (`segment_text_minima`) never shrink, and the system
                    // overflows instead when even they no longer fit the page.
                    let minimum = staves
                        .iter()
                        .filter_map(|atom| atom.segment_minima.get(segment))
                        .copied()
                        .max()
                        .unwrap_or(0)
                        .clamp(0, span);
                    let text = staves
                        .iter()
                        .filter_map(|atom| atom.segment_text_minima.get(segment))
                        .copied()
                        .max()
                        .unwrap_or(0)
                        .clamp(0, span);
                    (minimum * system.min_scale / 1024).max(text)
                        + (span - minimum) * system.scale / 1024
                } else if system.scale < 1024 {
                    let minimum = staves
                        .iter()
                        .filter_map(|atom| atom.segment_minima.get(segment))
                        .copied()
                        .max()
                        .unwrap_or(0)
                        .clamp(0, span);
                    minimum + (span - minimum) * system.scale / 1024
                } else {
                    span * system.scale / 1024
                };
                xs.push(xs[segment] + advance);
            }
            let next_start = atoms
                .iter()
                .filter_map(|all| all.get(measure + 1))
                .filter(|_| measure + 1 < system.first + system.count)
                // No shared bar line across a frame.
                .filter(|atom| atom.frame_lead == 0)
                .map(|atom| atom.start_bar.0)
                .max()
                .unwrap_or(0);
            let end_bar = staves.iter().map(|atom| atom.end_bar.0).max().unwrap_or(0);
            // Courtesy signs stand after the bar line, inside the measure.
            let bar = crate::barline_width::end_width(
                crate::atoms::BarCode(end_bar),
                crate::atoms::BarCode(next_start),
                &staves
                    .first()
                    .map(|atom| atom.bar_style)
                    .unwrap_or_default(),
            ) + trailer_width(&staves);
            let lead = staves.iter().map(|atom| atom.frame_lead).max().unwrap_or(0);
            SharedMeasure {
                bases,
                xs,
                bar,
                lead,
            }
        })
        .collect();
    if let Some(target) = system.justify_to {
        crate::justify::fill(&mut grids, &springs, target);
    }
    grids
}

/// Absolute x of one event on a shared system grid. Headers and grace notes
/// keep their own fixed x; a voice pushed by a collision keeps its offset
/// from the segment it belongs to (`chordlayout.cpp:1887-2130`).
pub fn shared_event_x(event: &Atom, grid: &SharedMeasure, left: i32) -> i32 {
    if event.segment == u16::MAX
        || !matches!(
            event.kind,
            AtomKind::Chord
                | AtomKind::Rest { .. }
                | AtomKind::MeasureRepeat
                | AtomKind::Clef { .. }
        )
    {
        return left + event.x;
    }
    shared_segment_x(event.x, event.segment, grid, left)
}

/// Absolute x of any item anchored to a source segment. Directions are not
/// chord/rest events, but their annotation belongs to the same `Segment*`
/// (`engraving/dom/segment.h`), so they follow the same justified grid.
pub fn shared_segment_x(x: i32, segment: u16, grid: &SharedMeasure, left: i32) -> i32 {
    let index = usize::from(segment);
    let base = grid.bases.get(index).copied().unwrap_or(x);
    left + grid.xs.get(index).copied().unwrap_or(x) + x - base
}

/// Right edge of a measure's clef/key/time header, in absolute page x.
/// // Port of `MeasureLayout::getMeasureStartEndPos`
/// (`measurelayout.cpp:1396-1443`): `x1` is the largest `s1->x() + s1->minRight()`
/// of the visible segments *before* the first chord/rest segment. A measure
/// without a header starts at `left`. A full-measure rest is centred between
/// this edge and the measure end, not between its own segment x and the next
/// segment (`measurelayout.cpp:1479-1482, :1501-1514`).
pub(crate) fn measure_header_end(
    atom: &MeasureAtom,
    events: &[(i32, &Atom)],
    offset: usize,
    left: i32,
    style: &HeaderStyle,
) -> i32 {
    let mut end = left;
    for (index, event) in atom.events.iter().enumerate() {
        if matches!(
            event.kind,
            AtomKind::Chord | AtomKind::Rest { .. } | AtomKind::MeasureRepeat
        ) {
            break;
        }
        let x = events
            .get(offset + index)
            .map_or(left + event.x, |item| item.0);
        end = end.max(x + crate::header_layout::element_width(event, style));
    }
    end
}

/// Place one measure's events at `left` on the system at `system_y`.
///
/// // Port of `horizontalspacing.cpp:214-219, 1087-1111`: chord/rest segments
/// take their justified x from the system-wide grid, while the header
/// segments keep their style-derived x. Every staff of the system therefore
/// draws its bar line at the same x.
#[allow(clippy::too_many_arguments)] // page-local helper: list, grid, events, style
fn place_measure(
    out: &mut DisplayList,
    atom: &MeasureAtom,
    left: i32,
    system_y: i32,
    events: &[(i32, &Atom)],
    event_offset: usize,
    plan: &BeamPlan,
    bar_height: i32,
    // `true` on the first staff of a bar-line group: that staff draws the
    // strokes spanning the group. Every staff draws its own repeat dots.
    draw_bar_strokes: bool,
    lines: u8,
    lyrics_em: i32,
    spec: &PageSpec,
    grid: &SharedMeasure,
    offset_voices: &[bool],
    rest_offsets: &[i32],
    skip_rests: &[bool],
    mag: i32,
    next_start_bar: crate::atoms::BarCode,
    next_start_span: crate::barline_types::BarSpan,
    multi_staff: bool,
    mm_rest_number: MmRestNumber,
) -> i32 {
    let header_style = HeaderStyle::from_page(spec);
    for (index, event) in atom.events.iter().enumerate() {
        // A zero-line carrier (LilyPond `ChordNames` without a `Staff`) keeps
        // its segment x positions, so the harmonies stay on their grid, but
        // the clef, key and time signature are not engraved on it.
        if lines == 0
            && matches!(
                event.kind,
                AtomKind::Clef { .. } | AtomKind::KeySig { .. } | AtomKind::TimeSig { .. }
            )
        {
            continue;
        }
        let absolute_x = events
            .get(event_offset + index)
            .map_or(left + event.x, |item| item.0);
        // `getMeasureStartEndPos` (`measurelayout.cpp:1410-1413, 1433`)
        // stops an MMRest bar at the next segment carrying an element for
        // *this* staff. The shared grid also holds a trailing clef segment
        // added by another staff, so a staff whose own segment table ends
        // here keeps the full measure end.
        let right = if usize::from(event.segment) + 1 < atom.segment_bases.len() {
            left + grid
                .xs
                .get(usize::from(event.segment) + 1)
                .copied()
                .unwrap_or_else(|| grid.end())
        } else {
            left + grid.end() - grid.bar
        };
        // C and cut C need the staff's line count; digits go to `place_event`.
        if let AtomKind::TimeSig {
            numerator,
            denominator,
            time_type,
        } = event.kind
        {
            let left = crate::header_layout::time_sig_left(time_type, numerator, denominator);
            if crate::timesig::place_symbol(out, time_type, lines, absolute_x - left, system_y) {
                continue;
            }
        }
        place_event(
            out,
            event,
            absolute_x,
            right,
            measure_header_end(atom, events, event_offset, left, &header_style),
            left + grid.end() - grid.bar,
            system_y,
            atom.mm_rest_count,
            atom.mm_rest_one,
            atom.numbering,
            mm_rest_number,
            plan.stems.get(event_offset + index).copied().flatten(),
            plan.beam_axes.get(event_offset + index).copied().flatten(),
            plan.beam_ends
                .get(event_offset + index)
                .copied()
                .flatten()
                .is_none_or(|(first, _)| first),
            lyrics_em,
            spec,
            offset_voices
                .get(event_offset + index)
                .copied()
                .unwrap_or(false),
            rest_offsets.get(event_offset + index).copied().unwrap_or(0),
            skip_rests
                .get(event_offset + index)
                .copied()
                .unwrap_or(false),
            mag,
        );
    }
    // // Port of `MeasureLayout::barLinesSetSpan` and `TDraw::draw(BarLine*)`
    // (`measurelayout.cpp:1552-1583`, `tdraw.cpp:706-900`): a BarLine segment
    // inside the measure is drawn at its justified x, once per bar-line group
    // with the group's span, like the measure-end bar line.
    // A text-only carrier has no bar lines: LilyPond engraves just the
    // chord-name line (`ly/engraver-init.ly:705-721`).
    if lines > 0 {
        for &(segment, code, span) in &atom.mid_bars {
            let x = left + grid.xs.get(usize::from(segment)).copied().unwrap_or(0);
            let right = x + crate::barline_width::width(code, &atom.bar_style);
            crate::barline_types::place_barline(
                out,
                code,
                right,
                system_y,
                bar_height,
                draw_bar_strokes,
                span,
                multi_staff,
                &atom.bar_style,
            );
        }
    }
    // // Port of `tdraw.cpp` bar-line drawing: thin lines use the style width,
    // double lines are separated by `barlineSeparation` (SMuFL).
    // // Port of `horizontalspacing.cpp:1148-1152`: a measure ends at the
    // last segment's right edge, shared by all staves of the system.
    let trailer_width = atom.trailer.map_or(0, |trailer| trailer.width);
    let bar_x = left + grid.end() - trailer_width;
    if lines > 0 {
        place_trailer(
            out,
            atom,
            lines,
            bar_x,
            system_y,
            &HeaderStyle::from_page(spec),
        );
        // A start-repeat on the next measure is the same bar line as this
        // measure's end: draw its dots and heavy stroke here instead of a
        // plain thin stroke, as `TDraw::draw(BarLine*)` does at that x.
        let (end_bar, span, right) = if atom.end_bar.0 == 1 && next_start_bar.0 == 4 {
            let width = crate::barline_width::width(next_start_bar, &atom.bar_style);
            (next_start_bar, next_start_span, bar_x + width)
        } else {
            (atom.end_bar, atom.end_bar_span, bar_x)
        };
        crate::barline_types::place_barline(
            out,
            end_bar,
            right,
            system_y,
            bar_height,
            draw_bar_strokes,
            span,
            multi_staff,
            &atom.bar_style,
        );
    }
    grid.end()
}

/// Draws a key signature from the shared [`crate::key_layout::layout`].
#[allow(clippy::too_many_arguments)] // page-local helper: run, origin and style
fn place_key_sig(
    out: &mut DisplayList,
    fifths: i8,
    prev_fifths: i8,
    naturals: crate::key_naturals::KeyNaturals,
    clef: ClefType,
    x: i32,
    y: i32,
    style: &HeaderStyle,
) {
    let run = style.key_layout(fifths, prev_fifths, naturals, clef);
    for sign in run.symbols {
        out.glyph(
            ItemKind::Accidental,
            sign.glyph,
            x + sign.x,
            y + sign.line * HALF_SP,
        );
    }
}

/// SMuFL name of one decimal digit (`timeSigSymIdsFromString`,
/// `engraving/dom/utils.cpp:954-970`).
fn time_sig_digit(value: u8) -> &'static str {
    match value {
        0 => "timeSig0",
        1 => "timeSig1",
        2 => "timeSig2",
        3 => "timeSig3",
        4 => "timeSig4",
        5 => "timeSig5",
        6 => "timeSig6",
        7 => "timeSig7",
        8 => "timeSig8",
        _ => "timeSig9",
    }
}

fn decimal_digits(mut value: u32) -> alloc::vec::Vec<u8> {
    if value == 0 {
        return alloc::vec![0];
    }
    let mut digits = alloc::vec::Vec::new();
    while value > 0 {
        digits.push((value % 10) as u8);
        value /= 10;
    }
    digits.reverse();
    digits
}

/// Advance of a glyph in fixed staff spaces (the font's `hmtx` advance).
fn glyph_advance(name: &str) -> i32 {
    glyph(name)
        .map(|item| units_to_fixed(item.advance))
        .unwrap_or(SP)
}

/// Width and height of a run of time-signature digits, as MuseScore's
/// `font->bbox(SymIdList, mag)` does (`tlayout.cpp:6154-6172`): the run's
/// width is the advances of all but the last glyph plus that glyph's own ink
/// width; its height is the tallest digit's ink height.
pub(crate) fn time_sig_rect(value: u32) -> (i32, i32) {
    let digits = decimal_digits(value);
    let mut width = 0;
    let mut height = 0;
    for (index, digit) in digits.iter().enumerate() {
        let name = time_sig_digit(*digit);
        let Some(item) = glyph(name) else {
            continue;
        };
        width += if index + 1 < digits.len() {
            units_to_fixed(item.advance)
        } else {
            units_to_fixed(item.bbox[2] - item.bbox[0])
        };
        height = height.max(units_to_fixed(item.bbox[3] - item.bbox[1]));
    }
    (width, height)
}

/// Room the courtesy signs of a measure take, on any staff.
fn trailer_width(staves: &[&MeasureAtom]) -> i32 {
    staves
        .iter()
        .filter_map(|atom| atom.trailer.map(|trailer| trailer.width))
        .max()
        .unwrap_or(0)
}

/// Ink width of a time signature, symbol or digits.
pub(crate) fn time_sig_ink_width(time: crate::courtesy::StartTime) -> i32 {
    crate::timesig::symbol_width(time.time_type).unwrap_or_else(|| {
        time_sig_rect(u32::from(time.numerator))
            .0
            .max(time_sig_rect(u32::from(time.denominator)).0)
    })
}

/// Courtesy key and time signatures, `left` being the right edge of the bar
/// line (see `courtesy`).
fn place_trailer(
    out: &mut DisplayList,
    atom: &MeasureAtom,
    lines: u8,
    left: i32,
    y: i32,
    style: &HeaderStyle,
) {
    let Some(trailer) = atom.trailer else {
        return;
    };
    out.set_note(None);
    if let Some(key) = trailer.key {
        // Courtesy key naturals follow the same rule as any other key
        // (`keySigNaturals`, `tlayout.cpp:3503-3606`, `layoutKeySig`).
        place_key_sig(
            out,
            key.fifths,
            key.prev_fifths,
            key.naturals,
            key.clef,
            left + style.keysig_left_margin,
            y,
            style,
        );
    }
    if let Some(time) = trailer.time {
        let x = left + trailer.time_x;
        let left_bearing =
            crate::header_layout::time_sig_left(time.time_type, time.numerator, time.denominator);
        if !crate::timesig::place_symbol(out, time.time_type, lines, x - left_bearing, y) {
            place_time_sig(out, time.numerator, time.denominator, x, y);
        }
    }
}

/// // Port of `TLayout::layoutTimeSig` (`tlayout.cpp:6044-6185`) and
/// `TDraw::draw(const TimeSig*)` (`tdraw.cpp:3137-3153`): every decimal digit
/// becomes its own SMuFL symbol, the two runs are centred on one another, and
/// their origins sit symmetrically around the middle staff line. `numDist`
/// (`timeSigNormalNumDist`) is zero by default (`styledef.cpp:203`).
/// The old code skipped values above 9, leaving a lone "8" for 12/8.
fn place_time_sig(out: &mut DisplayList, numerator: u8, denominator: u8, x: i32, y: i32) {
    let x = x - crate::header_layout::time_sig_left(
        scoretk_core::model::TimeSigType::Normal,
        numerator,
        denominator,
    );
    let (num_width, num_height) = time_sig_rect(u32::from(numerator));
    let (den_width, den_height) = time_sig_rect(u32::from(denominator));
    let middle = 2 * SP; // five lines, line distance 1 (`tlayout.cpp:6097`)
    let (num_x, den_x) = if num_width >= den_width {
        (0, (num_width - den_width) / 2)
    } else {
        ((den_width - num_width) / 2, 0)
    };
    let num_y = middle - num_height / 2;
    let den_y = middle + den_height / 2;
    for (value, offset, origin_y) in [(numerator, num_x, num_y), (denominator, den_x, den_y)] {
        let mut pen = x + offset;
        for digit in decimal_digits(u32::from(value)) {
            let name = time_sig_digit(digit);
            out.glyph(ItemKind::TimeSig, name, pen, y + origin_y);
            pen += glyph_advance(name);
        }
    }
}

/// Where the count number of a multi-measure rest goes.
///
/// // Port of `MMRest::shouldShowNumberByDefault` (`dom/mmrest.cpp:49-60`)
/// and `SystemLayout::centerMMRestBetweenStaves`
/// (`systemlayout.cpp:3269-3290`): with `mmRestBetweenStaves`, the number of
/// a multi-staff part is hidden above its first staff and centred between
/// the staves on the following ones.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MmRestNumber {
    /// Default position, `mmRestNumberPos` above the staff.
    #[default]
    Above,
    /// Hidden on the first staff of a multi-staff part.
    Hidden,
    /// Ink centre in page coordinates, between the staves of the part.
    Centered(i32),
}

/// Chooses the MMRest number placement of one visible staff.
///
/// // Port of `MMRest::shouldShowNumberByDefault` (`dom/mmrest.cpp:49-60`):
/// the first staff of a multi-staff part hides the number when another
/// visible staff follows and `mmRestBetweenStaves` is set.
/// // Port of `SystemLayout::centerMMRestBetweenStaves`
/// (`systemlayout.cpp:3269-3290`): the next staff of the same part centres
/// it in the gap between the two staves.
fn mm_rest_number_placement(
    spec: &PageSpec,
    staffs: &[StaffInfo],
    visible: &[usize],
    offsets: &[i32],
    system_y: i32,
    position: usize,
) -> MmRestNumber {
    if !spec.mm_rest_between_staves {
        return MmRestNumber::Above;
    }
    let Some(info) = visible.get(position).and_then(|&index| staffs.get(index)) else {
        return MmRestNumber::Above;
    };
    let part_staves = staffs
        .iter()
        .filter(|staff| staff.part == info.part)
        .count();
    let first_of_part = staffs
        .iter()
        .find(|staff| staff.part == info.part)
        .map(|staff| staff.index);
    if part_staves > 1 && first_of_part == Some(info.index) && visible.get(position + 1).is_some() {
        return MmRestNumber::Hidden;
    }
    if let Some(prev_position) = position.checked_sub(1) {
        if let Some(prev) = visible
            .get(prev_position)
            .and_then(|&index| staffs.get(index))
        {
            if prev.part == info.part {
                let this_top = system_y + offsets.get(position).copied().unwrap_or(0);
                let prev_top = system_y + offsets.get(prev_position).copied().unwrap_or(0);
                return MmRestNumber::Centered((prev_top + prev.height() + this_top) / 2);
            }
        }
    }
    MmRestNumber::Above
}

/// Inked box of a run of MMRest number digits, and the pen origin that
/// centres it on the bar.
///
/// // Port of `TLayout::layoutMMRest` (`tlayout.cpp:3981-3988`) and
/// `MMRest::numberPos`/`numberRect`/`yNumberPos`
/// (`src/engraving/dom/mmrest.cpp:82-98`):
/// `x = (restWidth - numberWidth) / 2` and
/// `y = -pos().y() + yNumberPos - numberHeight / 2`, where `pos().y()` is the
/// rest's middle-line origin (2 sp on a five-line staff, `tlayout.cpp:4022-
/// 4028`). The number uses the same SMuFL `timeSig0..9` digits as a time
/// signature (`utils.cpp:954-970`) and is centred on the bar, not on the
/// measure. Those digits are SMuFL glyphs at the staff-space scale (`mag` 1),
/// so no point-size em or `…FontSpatiumDependent` flag applies to them.
fn mmrest_number_box(
    width: u32,
    bar_left: i32,
    bar_width: i32,
    middle: i32,
    spec: &PageSpec,
    placement: MmRestNumber,
) -> (i32, i32, i32, i32) {
    let (number_width, number_height) = time_sig_rect(width);
    let x = bar_left + (bar_width - number_width) / 2;
    let y = match placement {
        // The digit glyphs are vertically symmetric around their origin
        // (`timeSig3` bbox -244..244), so the origin is the ink centre.
        MmRestNumber::Centered(centre) => centre,
        _ => middle - 2 * SP + spec.mm_rest_number_pos - number_height / 2,
    };
    (x, y, number_width, number_height)
}

/// Emits the SMuFL digits of a multi-measure rest's number. Returns its
/// display-space bounding box so the horizontal bar can be interrupted when
/// the number is drawn over it (`tdraw.cpp:2288-2296`).
fn place_mmrest_number(
    out: &mut DisplayList,
    count: u16,
    bar_left: i32,
    bar_width: i32,
    middle: i32,
    spec: &PageSpec,
    placement: MmRestNumber,
) -> Option<(i32, i32, i32, i32, i32)> {
    if count == 0 || placement == MmRestNumber::Hidden {
        return None;
    }
    let (x, y, width, height) = mmrest_number_box(
        u32::from(count),
        bar_left,
        bar_width,
        middle,
        spec,
        placement,
    );
    let mut pen = x;
    for digit in decimal_digits(u32::from(count)) {
        let name = time_sig_digit(digit);
        out.glyph(ItemKind::TimeSig, name, pen, y);
        pen += glyph_advance(name);
    }
    Some((x, y - height / 2, x + width, y + height / 2, width))
}

/// Font em in fixed staff spaces of a point-sized text style.
///
/// `spatium_dependent` is the style's `…FontSpatiumDependent`: MuseScore
/// scales such a point size by `spatium / defaultSpatium`
/// (`TextFragment::calculatedFontSize`, `dom/textbase.cpp:935-947`), so the
/// em keeps its ratio to the staff; an independent style keeps its physical
/// point size and is divided by the page's own spatium. Notation text is
/// dependent (`styledef.cpp`: rehearsal mark, tempo, expression, dynamics,
/// staff and system text, lyrics, harmony, volta, repeats, instrument names),
/// frame text is not, and measure numbers follow
/// `measureNumberFontSpatiumDependent` (`:1212`). `text_scale` is the caller
/// multiplier of the "Taille du texte" setting.
pub(crate) fn text_em(
    font_size: f64,
    spatium_mm: f64,
    spatium_dependent: bool,
    text_scale: f64,
) -> i32 {
    let spatium = if spatium_dependent {
        DEFAULT_SPATIUM_MM
    } else {
        spatium_mm.max(0.1)
    };
    let em = ((font_size * 25.4 / 72.0) / spatium * SP as f64) as i32;
    (em as f64 * text_scale.max(0.1)) as i32
}

/// Lyric font em: the Verovio MEI override when present, else the MuseScore
/// lyric style converted from points by [`text_em`]. // Port of
/// `Doc::GetDrawingLyricFont` (`doc.cpp:1952-1955`), which takes the same em
/// for every staff size.
pub fn lyric_em(spec: &PageSpec) -> i32 {
    spec.lyric_em_override.unwrap_or_else(|| {
        let em = text_em(
            spec.lyric_font_size,
            spec.spatium_mm,
            spec.lyric_font_spatium_dependent,
            spec.user_text_scale,
        );
        // A spatium-independent lyric style keeps its physical size already:
        // only a style that follows the staff needs the viewer's zoom
        // compensation.
        if spec.lyric_font_spatium_dependent {
            notation_text_em(spec, em)
        } else {
            em
        }
    })
}

/// Applies the screen viewer's staff-zoom compensation to notation text
/// (`PageSpec::notation_text_scale`). A no-op at 1.0, i.e. on the print path.
pub(crate) fn notation_text_em(spec: &PageSpec, em: i32) -> i32 {
    (em as f64 * spec.notation_text_scale) as i32
}

/// Font em of **every** engraved text indication, in fixed staff spaces.
///
/// This is the single scaling point of the "Taille du texte" setting of
/// cantus (`lyricSize` in Verovio's MEI unit, one unit = half a staff space,
/// default 4.5). When that option is given, all written indications drawn in
/// an Edwin text font (directions, markers/jumps, measure numbers, voltas,
/// instrument names, stanza labels, chord symbols) keep the MuseScore style
/// ratio `style_size / lyricsOddFontSize` against the *effective* lyric em.
/// Tempo texts and rehearsal marks do not go through this ratio: they are
/// drawn at the lyric em itself (deliberate departure, see `place_directions`).
/// The style sizes are frozen in `style.rs`:
/// 10 pt (`LYRIC_FONT_SIZE`, `styledef.cpp:104`), 12 pt (`HARMONY_FONT_SIZE`,
/// `style.rs:136`), 8 pt (`MEASURE_NUMBER_FONT_SIZE`, `:1210`) and 11 pt
/// (`VOLTA_FONT_SIZE`, `:620`). Deriving an em from
/// `lyricSize / 4.5` instead scaled the point style at the page's spatium,
/// which on a Verovio page made the text more than twice as tall as the
/// syllables at the default. Without the option (print / MuseScore) the
/// style's point size is converted by [`text_em`]: against MuseScore's
/// default spatium for a dependent style, against the page's for a frame text.
///
/// The override flag is used rather than the MEI value alone because a
/// page-local caller can set the em directly (`PageSpec::lyric_em_override`,
/// as the engraver's own tests do); both fields are set together by
/// `PageSpec::from_score_with_options`.
///
/// `spatium_dependent` is the style's own `…FontSpatiumDependent`, forwarded
/// to [`text_em`] on the print path; the ratio path ignores it because every
/// written indication follows the effective lyric em.
pub fn text_font_em(spec: &PageSpec, style_size: f64, spatium_dependent: bool) -> i32 {
    if spec.lyric_em_override.is_some() || spec.lyric_size_mei.is_some() {
        (f64::from(lyric_em(spec)) * style_size / LYRIC_FONT_SIZE).round() as i32
    } else {
        let em = text_em(
            style_size,
            spec.spatium_mm,
            spatium_dependent,
            spec.user_text_scale,
        );
        if spatium_dependent {
            notation_text_em(spec, em)
        } else {
            em
        }
    }
}

/// Chord-symbol font em (`Annotation::Harmony`, drawn above the staff):
/// the 12/10 ratio to the lyricist style, see [`text_font_em`].
pub fn harmony_em(spec: &PageSpec) -> i32 {
    text_font_em(spec, HARMONY_FONT_SIZE, true)
}

/// Font em of a notation symbol whose size belongs to the engraving, not to a
/// written text indication (the n-olet number today).
///
/// The style's point size is converted exactly like a spatium-dependent text
/// style ([`text_em`]), but the result is **not** multiplied by the "Taille du
/// texte" setting (`PageSpec::user_text_scale`, nor the `lyricSize` override
/// of `PageSpec::lyric_em_override`) and not by the screen viewer's staff-zoom
/// compensation (`PageSpec::notation_text_scale`). In MuseScore the n-olet
/// number is a `Text` child of the `Tuplet` at `tupletFontSize` (9 pt,
/// `styledef.cpp:727`); only `Staff::staffMag` scales it with its own staff,
/// like the glyphs around it (`TupletLayout::createNumber`,
/// `tupletlayout.cpp:151-211`). The staff magnitude is applied once by the
/// caller (`DisplayItem::scale_staff`), never here.
pub fn notation_symbol_em(spec: &PageSpec, style_size: f64) -> i32 {
    text_em(style_size, spec.spatium_mm, true, 1.0)
}

/// Width of a text run with real Edwin advances (`horizontalspacing.cpp` uses
/// the same item widths to size its segments).
pub(crate) fn text_run_width(text: &str, em: i32, bold: bool, italic: bool) -> i32 {
    text.chars()
        .filter_map(|character| u16::try_from(character).ok())
        .map(|codepoint| text_advance(codepoint, em, bold, italic))
        .sum()
}

/// Ink bounds of a text run relative to its pen, in fixed staff spaces.
/// // Port of `Lyrics::shape()` used by `LyricsLayout::lyricsLineStartX`
/// (`lyricslayout.cpp:768-770`): a dash starts at the syllable's *shape*
/// right edge, which includes the Edwin glyph's side bearings. Using the
/// advance width instead put the hyphen of "No-ël" on top of the "o".
pub fn text_ink_bounds(text: &str, em: i32, bold: bool, italic: bool) -> (i32, i32) {
    let mut pen = 0;
    let mut left = i32::MAX;
    let mut right = 0;
    for character in text.chars() {
        let Some(codepoint) = u16::try_from(character).ok() else {
            continue;
        };
        if let Some(item) = text_glyph(codepoint, bold, italic) {
            // The Edwin table uses 250 font units per staff space, i.e.
            // 1000 units = 4 sp; `em` is in 1/1024 sp.
            left = left.min(pen + units_to_fixed(item.bbox[0]) * em / (4 * SP));
            right = right.max(pen + units_to_fixed(item.bbox[2]) * em / (4 * SP));
        }
        pen += text_advance(codepoint, em, bold, italic);
    }
    (if left == i32::MAX { 0 } else { left }, right)
}

/// Baseline offset from the top of a text run (Edwin cap height is about
/// 736 font units; measured on the 4.7.4 title SVG).
///
/// Always read on the upright face, italic runs included: this only converts
/// a top anchor to a baseline, and MuseScore's baseline does not depend on the
/// ink of the glyphs drawn (italic digits are a few units taller than others,
/// which would give neighbouring numbers different baselines).
pub(crate) fn text_cap_height(text: &str, em: i32, bold: bool) -> i32 {
    text.chars()
        .filter_map(|character| u16::try_from(character).ok())
        .filter_map(|codepoint| text_glyph(codepoint, bold, false))
        .map(|glyph| i32::from(glyph.bbox[3]) * em / i32::from(UPEM))
        .max()
        .unwrap_or(em * 3 / 4)
}

/// Depth of the lowest ink of a text run under its baseline.
pub(crate) fn text_descent(text: &str, em: i32, italic: bool) -> i32 {
    text.chars()
        .filter_map(|character| u16::try_from(character).ok())
        .filter_map(|codepoint| text_glyph(codepoint, false, italic))
        .map(|glyph| -i32::from(glyph.bbox[1]) * em / i32::from(UPEM))
        .max()
        .unwrap_or(0)
        .max(0)
}

/// Vertical distance between two lyric verses. MuseScore's
/// `TextBase::lineSpacing()` is the font metric's line spacing in staff
/// spaces, not one spatium: `LyricsLayout::setDefaultPositions` multiplies it
/// by `lyricsLineHeight` (`lyricslayout.cpp:602-613`). Edwin's cap height
/// (M, 722 units) plus its descender (comma, 184) gives 906/1000 em.
pub(crate) fn text_line_height(em: i32) -> i32 {
    em * 906 / 1000
}

/// Offset of one lyric verse below the first line.
fn lyric_line_offset(verse: usize, em: i32, spec: &PageSpec) -> i32 {
    verse as i32 * spec.lyrics_line_height * text_line_height(em) / 1024
}

/// Predefined XML entities are kept escaped in the pivot model so that a
/// `.mscx` round trip stays byte-identical (`RichText`), but the engraver
/// must draw the characters: MuseScore 4.7.4's own MusicXML reference for
/// `moonlight.mscx` holds a real `"` in `<credit-words>` (`&quot;` in the
/// XML source). Decoding here leaves the model and every writer untouched.
pub(crate) fn display_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(index) = rest.find('&') {
        out.push_str(&rest[..index]);
        let after = &rest[index + 1..];
        let decoded = after.find(';').and_then(|end| {
            match &after[..end] {
                "quot" => Some('"'),
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "apos" => Some('\''),
                _ => None,
            }
            .map(|character| (character, end + 1))
        });
        if let Some((character, end)) = decoded {
            out.push(character);
            rest = &after[end..];
        } else {
            out.push('&');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

/// Emits one Edwin glyph per character. `align` is 0 (left), 1 (centre) or
/// 2 (right); the pen starts at `x` with a top at `y` (not the baseline).
#[allow(clippy::too_many_arguments)] // page-local helper: list, run, style and staff magnitude
#[allow(dead_code)] // kept as the byte-exact plain-text helper used by tests
pub(crate) fn place_text(
    out: &mut DisplayList,
    text: &str,
    x: i32,
    y: i32,
    em: i32,
    bold: bool,
    align: u8,
    mag: i32,
) {
    place_text_kind(out, ItemKind::Text, text, x, y, em, bold, align, mag);
}

/// Same as [`place_text`], with an explicit display-list class (used by
/// instrument names and lyrics).
#[allow(clippy::too_many_arguments)] // page-local helper: list, style and text run
pub(crate) fn place_text_kind(
    out: &mut DisplayList,
    kind: ItemKind,
    text: &str,
    x: i32,
    y: i32,
    em: i32,
    bold: bool,
    align: u8,
    mag: i32,
) {
    place_text_kind_styled(out, kind, text, x, y, em, bold, false, align, mag);
}

/// [`place_text_kind`] with an explicit italic flag: the multi-measure rest
/// range follows `mmRestRangeFontStyle` (`FontStyle::Italic` by default,
/// `styledef.cpp:1256`).
#[allow(clippy::too_many_arguments)] // page-local helper: list, style and text run
pub(crate) fn place_text_kind_styled(
    out: &mut DisplayList,
    kind: ItemKind,
    text: &str,
    x: i32,
    y: i32,
    em: i32,
    bold: bool,
    italic: bool,
    align: u8,
    mag: i32,
) {
    let text = display_text(text);
    let text = text.as_str();
    // MuseScore reduces a staff's font (`TextFragment::calculatedFontSize`,
    // `dom/textbase.cpp:935-947`) *and* its advances: Edwin advances are
    // measured in the same em as the outline. `em` stays the page em so
    // `DisplayItem::scale_staff` can scale the outline once; only the pen
    // positions are scaled here, around the run's alignment point.
    let advance_em = staff_len(em, mag);
    // Lyrics are centred on their *ink* bbox, not on the advance width: the
    // Edwin side bearings would otherwise leave the syllable off centre and
    // break the spacing reserved from the same ink bounds.
    let (ink_left, ink_right) = if kind == ItemKind::Lyrics {
        crate::layout::text_ink_bounds(text, advance_em, bold, italic)
    } else {
        (0, text_run_width(text, advance_em, bold, italic))
    };
    let width = ink_right - ink_left;
    let mut pen = match align {
        1 => x - (ink_left + ink_right) / 2,
        2 => x - width,
        _ => x - ink_left,
    };
    // // Port of `LyricsLayout::setDefaultPositions` (`lyricslayout.cpp:
    // 602-613`): one verse gets ONE y for every syllable. MuseScore moves the
    // whole `LyricsVerse` (`moveThisVerseAndOuterOnes`, `:679-702`), so using
    // each string's tallest glyph here put "Minuit"'s capital M on a different
    // baseline from "nuit". A font-wide cap height keeps every syllable of a
    // verse aligned.
    let cap = if kind == ItemKind::Lyrics {
        text_cap_height("M", em, false)
    } else {
        text_cap_height(text, em, bold)
    };
    let baseline = y + cap;
    let mut first = true;
    for character in text.chars() {
        let Some(codepoint) = u16::try_from(character).ok() else {
            continue;
        };
        if text_glyph(codepoint, bold, italic).is_some() {
            let mut item =
                DisplayItem::text_styled(kind, codepoint, pen, baseline, em, bold, italic);
            if first {
                item.text_fragment_start = true;
                first = false;
            }
            out.push(item);
        }
        pen += text_advance(codepoint, advance_em, bold, italic);
    }
}

/// Emits a text run whose **baseline** is `baseline`, as MuseScore's
/// `AlignV::BASELINE` styles place repeat text (`repeatLeftAlign`/
/// `repeatRightAlign`, `style/styledef.cpp:1406,1422`). `place_text` takes
/// the top of the run instead.
#[allow(clippy::too_many_arguments)] // page-local helper: list, text run, style
pub(crate) fn place_text_baseline(
    out: &mut DisplayList,
    kind: ItemKind,
    text: &str,
    x: i32,
    baseline: i32,
    em: i32,
    bold: bool,
    italic: bool,
    align: u8,
    mag: i32,
) {
    let top = baseline - text_cap_height(text, em, bold);
    place_text_kind_styled(out, kind, text, x, top, em, bold, italic, align, mag);
}

/// Lyrics below their staff, as Edwin text in their own display-list class.
/// // Port of `LyricsLayout::setDefaultPositions` (`lyricslayout.cpp:581-614`):
/// `y = staffHeight + verse * lineSpacing * lyricsLineHeight`, to which the
/// style's `lyricsPosBelow` offset is applied (`:849`). The south skyline of
/// these glyphs is padded with `lyricsMinBottomDistance -
/// minVerticalDistance` (`:704-742`), so they push the next staff; lyric
/// autoplace against the staff's own outline happens in `build_page`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn place_lyrics(
    out: &mut DisplayList,
    lyrics: &[LyricAtom],
    x: i32,
    staff_y: i32,
    em: i32,
    spec: &PageSpec,
    below_offsets: &[i32],
    above_offsets: &[i32],
    max_verse_above: usize,
    mag: i32,
) {
    for lyric in lyrics {
        let text = &lyric.text;
        if text.is_empty() {
            continue;
        }
        let line = if lyric.placement == Placement::Above {
            // MuseScore `setDefaultPositions` : la ligne la plus proche de
            // la portée est celle du couplet le plus élevé ; les autres se
            // superposent vers le haut (`lyricslayout.cpp:581-614`,
            // `-(maxVerseAbove - verse)`).
            lyric_line_offset(max_verse_above.saturating_sub(lyric.verse), em, spec)
        } else {
            lyric_line_offset(lyric.verse, em, spec)
        };
        let cap = text_cap_height("M", em, false);
        // `setDefaultPositions` (`lyricslayout.cpp:581-614`) sets the
        // *baseline* of the lyric (the text position) to
        // `staffHeight + verse * lineSpacing`; `lyricsPosBelow` is a style
        // offset applied at draw time. `place_text_kind` takes the top of
        // the run and adds the cap height, so subtract it here to keep the
        // drawn baseline at the style position. (Above, the old formula
        // already cancelled the cap; keep that baseline.)
        let top = if lyric.placement == Placement::Above {
            // Paroles au-dessus de la portée : empilement vers le haut.
            // L'auto-positionnement nord (voir `lyric_verse_moves` avec
            // `above = true`) s'ajoute pour dégager l'encombrement.
            staff_y - spec.lyrics_pos_below - line - cap
                + above_offsets.get(lyric.verse).copied().unwrap_or(0)
        } else {
            staff_y
                + STAFF_HEIGHT
                + spec.lyrics_pos_below
                + line
                + below_offsets.get(lyric.verse).copied().unwrap_or(0)
                - cap
        };
        // The 4.7.4 style centres syllables under the notehead
        // (`lyricsEvenAlign`/`lyricsOddAlign`, `styledef.cpp:109,124`).
        // A melisma-only syllable with no text of its own would be left
        // aligned (`lyricsMelismaAlign`), which this plain-text subset does
        // not emit separately.
        place_text_kind(
            out,
            ItemKind::Lyrics,
            text,
            x + SP / 2,
            top,
            em,
            false,
            1,
            mag,
        );
    }
}

/// Stanza label of one verse line. LilyPond's `\set stanza = "3."` is kept
/// in the pivot model as `Lyrics::stanza` (the reader parses the real label,
/// including `"R."`, instead of deducing it from `verse`). MuseScore has no
/// stanza-number object, so the label uses the lyric text style
/// (`lyric_font_size`, `LyricsLayout::setDefaultPositions`,
/// `lyricslayout.cpp:602-613`) and is right-aligned one word space before
/// the first syllable of the line.
#[allow(clippy::too_many_arguments)] // page-local helper: list, line geometry, style and placement
fn place_stanza(
    out: &mut DisplayList,
    lyric: &LyricAtom,
    event_x: i32,
    staff_y: i32,
    em: i32,
    spec: &PageSpec,
    below_offsets: &[i32],
    above_offsets: &[i32],
    max_verse_above: usize,
    mag: i32,
) {
    let line = if lyric.placement == Placement::Above {
        lyric_line_offset(max_verse_above.saturating_sub(lyric.verse), em, spec)
    } else {
        lyric_line_offset(lyric.verse, em, spec)
    };
    // The label shares the verse's text baseline (`place_lyrics`): the
    // position is the baseline, not the top of the ink.
    let baseline = if lyric.placement == Placement::Above {
        staff_y - spec.lyrics_pos_below - line
            + above_offsets.get(lyric.verse).copied().unwrap_or(0)
    } else {
        staff_y
            + STAFF_HEIGHT
            + spec.lyrics_pos_below
            + line
            + below_offsets.get(lyric.verse).copied().unwrap_or(0)
    };
    // `place_lyrics` centres the syllable's ink on `event_x + SP / 2`.
    let (ink_left, ink_right) = text_ink_bounds(&lyric.text, staff_len(em, mag), false, false);
    let syllable_left = event_x + SP / 2 - (ink_right - ink_left) / 2;
    let Some(label) = lyric.stanza.as_deref() else {
        return;
    };
    place_text_baseline(
        out,
        ItemKind::Stanza,
        label,
        syllable_left - staff_len(LYRIC_WORD_SPACE, mag),
        baseline,
        em,
        false,
        false,
        2,
        mag,
    );
}

/// Right edge of the glyph a melisma line ends on.
///
/// // Port of `LyricsLayout::lyricsLineEndX` (`lyricslayout.cpp:822-829`):
/// for the last chord of the melisma, MuseScore takes `downNote()` when the
/// stem is up and `upNote()` otherwise; a rest ends on its own right edge.
fn melisma_end_right(event: &Atom, x: i32, mag: i32, strokes: Strokes) -> i32 {
    if let Some(chord) = &event.chord {
        // `ChordAtom::notes` is sorted by line, so the down note is the last
        // one and the up note the first.
        let index = if chord.stem_up {
            chord.notes.len().saturating_sub(1)
        } else {
            0
        };
        let Some(note) = chord.notes.get(index) else {
            return x;
        };
        let Some(head) = glyph(note.head) else {
            return x;
        };
        // `place_chord` follows the beam's direction; only the chord's own
        // direction is known here.
        let head_x =
            x + crate::seconds::head_shifts(&chord.notes, chord.stem_up, mag, strokes)[index];
        return head_x + staff_len(units_to_fixed(head.bbox[2]), mag);
    }
    match event.kind {
        AtomKind::Rest { duration, .. } => {
            let width = glyph(rest_name(duration))
                .map(|glyph| units_to_fixed(glyph.bbox[2] - glyph.bbox[0]))
                .unwrap_or(SP);
            x + staff_len(width, mag)
        }
        _ => x,
    }
}

/// Hyphens and melisma extender lines of one system.
///
/// `LyricsLayout::createOrRemoveLyricsLine` (`lyricslayout.cpp:383-504`)
/// creates **one** `LyricsLine` per syllable when the syllable has melisma
/// ticks or is `Begin`/`Middle`. `LyricsLine::isEndMelisma()` is
/// `lyrics()->ticks().isNotZero()` (`dom/lyricsline.h:144`): a syllable with
/// `<ticks>`/`<ticks_f>` gets the continuous extender of `layoutMelismaLine`
/// (`lyricslayout.cpp:228-259`); a plain hyphen gets the short dashes of
/// `layoutDashes` (`:261-360`). The reader keeps both the syllabic type and
/// the melisma duration (`read4xx::read_lyrics`), so the two never get
/// confused here. A dash-only syllable with no following syllable in this
/// system emits no line (`:283-285`).
///
/// `LyricsLineSegment::baseLineShift` (`dom/lyricsline.cpp:181-191`) puts a
/// dash `lyricsDashYposRatio * xHeight` above the verse baseline, which here
/// is `top + cap("M")`, not above the text's top. // Port of
/// `lyricsLineStartX`/`lyricsLineEndX` (`:745-830`): a line runs from the
/// start syllable's right edge plus one pad to the next syllable's left edge
/// minus one pad.
/// Centred lyric dashes from `start` to `end`, clamped to `[lower_bound,
/// upper_bound]`. // Port of `lyricslayout.cpp:315-359` (count/force
/// `:315-320`; shortfall clamped to syllable ink `:326-339`; centred dashes
/// with half end gaps `:341-359`; `styledef.cpp:82` `lyricsDashMaxDistance`).
#[allow(clippy::too_many_arguments)] // page-local: style and source context
fn draw_lyric_dashes(
    out: &mut DisplayList,
    start: i32,
    end: i32,
    y: i32,
    mag: i32,
    spec: &PageSpec,
    part: usize,
    event: &Atom,
) {
    const DASH_MAX_DISTANCE: i32 = 16 * SP; // `styledef.cpp:82` (16 sp)
    let gap = end - start;
    if gap <= 0 {
        return;
    }
    let max_distance = staff_len(DASH_MAX_DISTANCE, mag).max(1);
    let mut count = if gap > max_distance {
        (gap + max_distance - 1) / max_distance
    } else {
        gap / max_distance
    };
    if spec.lyrics_dash_force || gap > staff_len(spec.lyrics_dash_min, mag) {
        count = count.max(1);
    } else {
        // No room for the minimum dash and not forced: draw nothing
        // (`lyricslayout.cpp:315-320`).
        count = 0;
    }
    if count == 0 {
        return;
    }
    // Never borrow the syllable padding to reach `lyricsDashMinLength`:
    // the dash stays inside the padded gap (`lyricslayout.cpp` reserves
    // `dashMinLength + 2*pad` in horizontal spacing; when spacing is
    // tighter than that, drawing must keep the pad clear of the ink).
    let left = start;
    let length = gap;
    if length <= 0 {
        return;
    }
    let dash_width = length.min(spec.lyrics_dash_max).max(1);
    let step = length / count;
    out.set_measure(event.id.measure as usize, part);
    out.set_note(Some(event.id));
    let mut x_dash = 0;
    for dash in 0..count {
        x_dash += if dash == 0 { step / 2 } else { step };
        out.push(DisplayItem::rect(
            ItemKind::Lyrics,
            left + x_dash - dash_width / 2,
            y,
            dash_width,
            spec.lyrics_dash_width,
        ));
    }
    out.set_note(None);
}

/// `(voice, verse)` pairs whose hyphen `LyricsLine` is still open before
/// `end`: the last syllable of that verse/track was `Begin`/`Middle`.
///
/// `LyricsLayout::createOrRemoveLyricsLine` (`lyricslayout.cpp:383-504`)
/// creates a line from a `Begin`/`Middle` syllable (a melisma has its own
/// continuous line, planned from its starting syllable), and
/// `LyricsLine::findNextLyrics` (`:365-379`) extends it to the next syllable
/// of the same verse and track. A lone `End`/`Middle` syllable with no such
/// start anywhere before it has no line at all, hence no segment at the
/// system start either.
fn open_lyric_lines_before(atoms: &[MeasureAtom], end: usize) -> Vec<(u32, usize)> {
    let mut last: Vec<((u32, usize), LyricsSyllabic)> = Vec::new();
    for event in atoms[..end].iter().flat_map(|measure| &measure.events) {
        for lyric in &event.lyrics {
            if lyric.text.is_empty() {
                continue;
            }
            let key = (event.voice, lyric.verse);
            match last.iter_mut().find(|(seen, _)| *seen == key) {
                Some((_, syllabic)) => *syllabic = lyric.syllabic,
                None => last.push((key, lyric.syllabic)),
            }
        }
    }
    last.into_iter()
        .filter(|(_, syllabic)| matches!(syllabic, LyricsSyllabic::Begin | LyricsSyllabic::Middle))
        .map(|(key, _)| key)
        .collect()
}

/// Hyphen and melisma lines: // Port of `lyricslayout.cpp:282-363, 243-251`.
#[allow(clippy::too_many_arguments)] // page-local helper: list, line geometry, style and placement
fn plan_lyric_lines(
    out: &mut DisplayList,
    events: &[(i32, &Atom)],
    staff_y: i32,
    left_edge: i32,
    right: i32,
    em: i32,
    spec: &PageSpec,
    below_offsets: &[i32],
    above_offsets: &[i32],
    max_verse_above: usize,
    part: usize,
    mag: i32,
    open_before: &[(u32, usize)],
) {
    let first_line = staff_y + STAFF_HEIGHT + spec.lyrics_pos_below;
    let advance_em = staff_len(em, mag);
    for (index, (x, event)) in events.iter().enumerate() {
        for lyric in &event.lyrics {
            if lyric.text.is_empty() {
                continue;
            }
            let (ink_left, ink_right) = text_ink_bounds(&lyric.text, advance_em, false, false);
            // `place_text_kind` centres lyrics on the ink bbox (not the advance
            // width): `origin - (ink_left + ink_right) / 2 + ink`.
            let ink_center = (ink_left + ink_right) / 2;
            let text_left = *x + staff_len(SP / 2, mag) - ink_center + ink_left;
            let line = if lyric.placement == Placement::Above {
                lyric_line_offset(max_verse_above.saturating_sub(lyric.verse), em, spec)
            } else {
                lyric_line_offset(lyric.verse, em, spec)
            };
            // The text baseline, shared with `place_lyrics`: below the
            // staff it is the line position itself, above it the line
            // position is a top and the cap height brings it to the baseline.
            let text_baseline = if lyric.placement == Placement::Above {
                staff_y - spec.lyrics_pos_below - line
                    + above_offsets.get(lyric.verse).copied().unwrap_or(0)
            } else {
                first_line + line + below_offsets.get(lyric.verse).copied().unwrap_or(0)
            };
            let x_height = text_glyph(u16::from(b'x'), false, false)
                .map_or(em / 2, |g| i32::from(g.bbox[3]) * em / i32::from(UPEM));
            let y = text_baseline
                - (spec.lyrics_dash_y_pos_ratio * x_height as f64) as i32
                - spec.lyrics_dash_width / 2;
            let text_right = *x + staff_len(SP / 2, mag) - ink_center + ink_right;

            // `lyricsline.cpp` / `lyricslayout.cpp`: a `LyricsLine` that
            // crosses a system break is drawn as two segments — one to the
            // system end, one from the system start. A Middle/End syllable
            // with no previous syllable of the same verse/voice in this
            // system is the continuation that opens at the system start,
            // but only if a line was actually opened before it: a lone
            // Middle/End syllable (no Begin/Middle anywhere earlier) has no
            // `LyricsLine` and draws nothing (`lyricslayout.cpp:283-285`).
            if !lyric.melisma
                && matches!(lyric.syllabic, LyricsSyllabic::Middle | LyricsSyllabic::End)
                && !lyric.text.starts_with('-')
                && !events[..index].iter().any(|(_, prev)| {
                    prev.voice == event.voice
                        && prev
                            .lyrics
                            .iter()
                            .any(|l| l.verse == lyric.verse && !l.text.is_empty())
                })
                && open_before
                    .iter()
                    .any(|&(voice, verse)| voice == event.voice && verse == lyric.verse)
            {
                // Marge proportionnelle à la taille du texte (~1/4 em, approche
                // d'une espace) pour garder un blanc visible autour du tiret.
                let dash_pad = advance_em / 4;
                let sys_left = events
                    .first()
                    .map(|(first_x, _)| *first_x)
                    .unwrap_or(left_edge);
                draw_lyric_dashes(
                    out,
                    sys_left + dash_pad,
                    text_left - dash_pad,
                    y,
                    mag,
                    spec,
                    part,
                    event,
                );
            }

            if lyric.melisma {
                // `LyricsLine::doComputeEndElement` (`dom/lyricsline.cpp:
                // 147-156`) ends the line on the last chord/rest it spans,
                // and `lyricsLineEndX` (`lyricslayout.cpp:822-829`) takes the
                // right edge of that chord's notehead. A line continuing on
                // the next system reaches the system's right edge.
                let end = match lyric.melisma_end {
                    Some(MelismaEnd::Segment(measure, segment))
                    | Some(MelismaEnd::Temp(measure, segment)) => events
                        .iter()
                        .find(|(_, later)| {
                            later.measure == measure
                                && later.segment == segment
                                && later.voice == event.voice
                        })
                        .map_or(right, |(x, later)| {
                            melisma_end_right(later, *x, mag, spec.strokes)
                        }),
                    None => right,
                };
                let pad = staff_len(spec.lyrics_melisma_pad, mag);
                let start = text_right + pad;
                // `layoutMelismaLine` (`lyricslayout.cpp:243-251`): a line
                // shorter than `lyricsMelismaMinLength` is dropped, unless it
                // is a one-chord TEMP melisma, forced to that length
                // (`lyricsMelismaForce` is false in 4.7.4, `styledef.cpp:95`).
                let min = staff_len(LYRIC_MELISMA_MIN, mag);
                let end = if end - start < min - staff_len(LYRIC_MELISMA_TOLERANCE, mag) {
                    if matches!(lyric.melisma_end, Some(MelismaEnd::Temp(..))) {
                        start + min
                    } else {
                        continue;
                    }
                } else {
                    end
                };
                // `layoutMelismaLine` adds one continuous LineF. A melisma
                // overrides the hyphen of a `Begin`/`Middle` syllable: there
                // is only one separator per syllable. The line is drawn for
                // the starting syllable: it inherits that syllable's note
                // identity, not the last measure visited on this staff.
                // // Port of `LyricsLineSegment` (lyricslayout.cpp /
                // lyricsline.cpp): the extender is drawn on the lyrics
                // baseline, not raised to the hyphen's mid-x-height.
                let melisma_y = text_baseline - LYRIC_LINE_WIDTH / 2;
                out.set_measure(event.id.measure as usize, part);
                out.set_note(Some(event.id));
                out.push(DisplayItem::rect(
                    ItemKind::Lyrics,
                    start,
                    melisma_y,
                    end - start,
                    LYRIC_LINE_WIDTH,
                ));
                out.set_note(None);
                continue;
            }

            if !matches!(
                lyric.syllabic,
                LyricsSyllabic::Begin | LyricsSyllabic::Middle
            ) {
                continue;
            }
            // `layoutDashes` needs its end syllable: without one there is no
            // dash line at all (`lyricslayout.cpp:283-285`). `LyricsLine`'s
            // end element is in the same track as the start one
            // (`findNextLyrics`, `:365-379`). A following syllable whose text
            // already starts with a hyphen carries its own literal dash: the
            // 4.7.4 page prints one separator, not two.
            let next = events[index + 1..].iter().find_map(|(next_x, later)| {
                if later.voice != event.voice || *next_x <= *x {
                    return None;
                }
                later
                    .lyrics
                    .iter()
                    .find(|later| later.verse == lyric.verse && !later.text.is_empty())
                    .map(|later| (*next_x, &later.text))
            });
            if let Some((_, next_text)) = next {
                if next_text.starts_with('-') {
                    continue;
                }
            }
            // Marge proportionnelle à la taille du texte (~1/4 em, approche
            // d'une espace) pour garder un blanc visible autour du tiret.
            let dash_pad = advance_em / 4;
            let start = text_right + dash_pad;
            let end = if let Some((next_x, next_text)) = next {
                let next_ink = text_ink_bounds(next_text, advance_em, false, false);
                let next_center = (next_ink.0 + next_ink.1) / 2;
                let next_left = next_x + staff_len(SP / 2, mag) - next_center + next_ink.0;
                next_left - dash_pad
            } else {
                // Word continues on the next system (`lyricsline.cpp`:
                // `!isSingleEndType()` / `dashesEndOfSystem`): dash runs to
                // the system end.
                right - dash_pad
            };
            draw_lyric_dashes(out, start, end, y, mag, spec, part, event);
        }
    }
}

/// Title-frame texts (`VBox` in the .mscx, `score.engraving.credits` in the
/// pivot model), laid out at the top of the page.
/// // Port of `boxlayout.cpp` and `textlayout.cpp`, with the style defaults
/// of `styledef.cpp` (title centred, subtitle centred, composer right).
pub(crate) fn place_credits(
    out: &mut DisplayList,
    credits: &[Credit],
    spec: &PageSpec,
    page: usize,
) {
    for line in crate::credits::layout_credits(credits, spec, page).lines {
        crate::rich_text::place_top(
            out,
            ItemKind::Text,
            &line.line,
            line.x,
            line.y,
            line.align,
            1024,
        );
    }
}

/// Ledger lines: // Port of `chordlayout.cpp:1310-1314, 1355-1360, 1394-1419`
/// — notes outside `[-1, lineBelow+1]` need lines on every even line between
/// the note and the staff, extended by `ledgerLineLength` on both sides.
#[allow(clippy::too_many_arguments)] // page geometry: note, position and style
fn place_ledger_lines(
    out: &mut DisplayList,
    head: &str,
    head_x: i32,
    line: i32,
    y: i32,
    own: i32,
    hidden: &[i32],
    strokes: Strokes,
) {
    // `chordlayout.cpp:1363-1419`: the line spans `bboxXShift` to
    // `bboxXShift + headWidth`, i.e. the glyph's ink box, extended on both
    // sides by `ledgerLineLength`.
    let (left, width) = glyph(head).map_or((0, SP), |g| {
        (
            units_to_fixed(g.bbox[0]),
            units_to_fixed(g.bbox[2] - g.bbox[0]),
        )
    });
    // `chordlayout.cpp` scales the extension by the note's magnitude and
    // `tlayout.cpp:3708` the thickness by the chord's.
    let thickness = scaled(strokes.ledger_width, own);
    for ledger in ledger_lines(line).filter(|ledger| !hidden.contains(ledger)) {
        out.push(DisplayItem::rect(
            ItemKind::LedgerLine,
            head_x + scaled(left, own) - scaled(strokes.ledger_extension, own),
            y + ledger * HALF_SP - thickness / 2,
            scaled(width + 2 * strokes.ledger_extension, own),
            thickness,
        ));
    }
}

/// // Port of `tlayout.cpp:5180-5201` and `stemlayout.cpp:220-228`: the
/// near end of a stem is the head's SMuFL stem anchor, not the note line.
/// The constant is calibrated against the 4.7.4 SVG for a normal head
/// (`stemUpSE` 40 / `stemDownNW` -42 font units); other heads shift by the
/// difference of their own anchors.
pub(crate) fn stem_anchor_offset(head: &str, up: bool) -> i32 {
    let (name, baseline) = if up {
        ("stemUpSE", 40)
    } else {
        ("stemDownNW", -42)
    };
    let units = glyph(head)
        .and_then(|g| anchor(g, name))
        .map(|a| i32::from(a.1))
        .unwrap_or(baseline);
    let offset = STEM_ANCHOR_OFFSET + (units - baseline) * 1024 / 250;
    if up {
        -offset
    } else {
        offset
    }
}

/// Page-y offset of a SMuFL anchor of a glyph, scaled by a chord's intrinsic
/// magnitude in 1/1024: `EngravingItem::symSmuflAnchor` (`dom/engravingitem.
/// cpp:1830-1833`) returns the font anchor in page orientation (SMuFL y
/// up-positive, our page y down-positive) times `magS()` (`:298-301`). Small
/// notes use the raw anchor; normal notes keep the calibrated
/// [`stem_anchor_offset`].
pub(crate) fn glyph_anchor_page_y(glyph_name: &str, anchor_name: &str, own: i32) -> Option<i32> {
    let value = glyph(glyph_name)
        .and_then(|g| anchor(g, anchor_name))
        .map(|a| a.1)?;
    Some((f64::from(-value) * f64::from(SP) / 250.0 * f64::from(own) / 1024.0).round() as i32)
}

/// Stem anchor of a small chord (`Chord::intrinsicMag() < 1`), from the
/// notehead's `stemUpSE` / `stemDownNW` SMuFL anchor
/// (`dom/note.cpp:1158-1177`, `dom/engravingitem.cpp:1830-1833`).
pub(crate) fn small_stem_anchor_offset(head: &str, up: bool, own: i32) -> i32 {
    let (anchor_name, fallback) = if up {
        ("stemUpSE", 40)
    } else {
        ("stemDownNW", -42)
    };
    glyph_anchor_page_y(head, anchor_name, own).unwrap_or_else(|| {
        (f64::from(-fallback) * f64::from(SP) / 250.0 * f64::from(own) / 1024.0).round() as i32
    })
}

/// `hook->smuflAnchor().y()` of `TLayout::layoutStem` (`tlayout.cpp:5193-
/// 5196`), for an up hook's `stemUpNW` or a down hook's `stemDownSW`, scaled
/// by the chord's intrinsic magnitude.
pub(crate) fn hook_anchor_offset(flag: &str, up: bool, own: i32) -> i32 {
    let anchor_name = if up { "stemUpNW" } else { "stemDownSW" };
    glyph_anchor_page_y(flag, anchor_name, own).unwrap_or(0)
}

/// x of a head's SMuFL stem anchor, in fixed staff spaces from the glyph
/// origin. `dom/note.cpp:1158-1177`, `stemlayout.cpp:220-228`: the stem sits
/// on `stemUpSE` / `stemDownNW`; an absent anchor keeps the right edge (up)
/// or the origin (down).
pub(crate) fn stem_anchor_x(head: &str, up: bool) -> i32 {
    let name = if up { "stemUpSE" } else { "stemDownNW" };
    glyph(head)
        .and_then(|g| {
            anchor(g, name)
                .map(|a| units_to_fixed(a.0))
                .or_else(|| up.then(|| units_to_fixed(g.bbox[2])))
        })
        .unwrap_or(if up {
            units_to_fixed(glyph("noteheadBlack").map_or(325, |g| g.bbox[2]))
        } else {
            0
        })
}

#[allow(clippy::too_many_arguments)] // chord geometry, beam override and style values
fn place_chord(
    out: &mut DisplayList,
    chord: &ChordAtom,
    x: i32,
    y: i32,
    beam: Option<(bool, i32)>,
    beam_axis: Option<BeamAxis>,
    beam_first: bool,
    mag: i32,
    spec: &PageSpec,
) {
    let up = beam.map_or(chord.stem_up, |(up, _)| up);
    // A grace chord is reduced as a whole (`grace.rs`): `own` sizes its items,
    // which `scale_staff` then scales again; `size` scales the x offsets.
    let own = intrinsic_mag(chord);
    let size = staff_len(own, mag);
    let lines: Vec<_> = chord.notes.iter().map(|n| (n.line, n.hidden)).collect();
    let hidden_ledgers = crate::invisible_items::hidden_ledger_lines(&lines);
    // Seconds (`crate::seconds`): the heads across the stem, and the dots of
    // the whole chord after the rightmost head (`chordlayout.cpp:2754-2759`).
    let shifts = crate::seconds::head_shifts(&chord.notes, up, size, spec.strokes);
    // The atoms' x is the ink left edge of the heads in place, and a glyph box
    // can extend left of its own origin (Bravura shape heads,
    // `noteheadSlashHorizontalEnds`…): the glyph origin is shifted back by the
    // left bearing. A mirrored head is placed from the origin of the head it
    // conflicts with, which is the anchor note's.
    let left_bearing =
        |name: &str| glyph(name).map_or(0, |g| staff_len(units_to_fixed(g.bbox[0]), size));
    let in_place = if up {
        chord.notes.last()
    } else {
        chord.notes.first()
    };
    let reference_left = in_place.map_or(0, |note| left_bearing(note.head));
    let origin = |note: &crate::atoms::NoteAtom, shift: i32| {
        if shift == 0 {
            x - left_bearing(note.head)
        } else {
            x - reference_left + shift
        }
    };
    let dot_origin = chord
        .notes
        .iter()
        .zip(&shifts)
        .filter_map(|(note, &shift)| {
            // `Note::headBodyWidth` (`dom/note.cpp:992-999`): right + left.
            let head = glyph(note.head)?;
            let body = units_to_fixed(head.bbox[2] + head.bbox[0]);
            Some(origin(note, shift) + staff_len(body, size))
        })
        .max()
        .unwrap_or(x);
    for (note_index, note) in chord.notes.iter().enumerate() {
        // Notehead, accidental, ledger lines and dots all carry this note's
        // stable identity; the string id is only built by the backends.
        out.set_note(Some(note.id));
        // Shared unison (`shareHeads`): the notehead is drawn by both voices at
        // the same position (MuseScore no longer hides noteheads, see
        // `chordlayout.cpp:2064`, "formerly we hid noteheads..."), so it must
        // still carry this note's stable identity. Only the duplicate dots are
        // suppressed for the down-stem voice.
        let head_x = origin(note, shifts[note_index]);
        let ny = y + note.line * HALF_SP;
        // // Port of `AccidentalsLayout` (`accidentalslayout.cpp`): the
        // position comes from the stacking of every accidental of the tick
        // (`crate::accidentals`). A chord that was not stacked puts its sign
        // just before its head.
        if let Some(name) = note.accidental {
            let accidental_layout = crate::accidental_glyph::layout(
                name,
                note.accidental_bracket,
                spec.bracketed_accidental_padding,
            );
            let accidental_x = note.accidental_x.map_or_else(
                || {
                    let width = accidental_layout.bbox.right - accidental_layout.bbox.left;
                    head_x - staff_len(width, size) - staff_len(ACCIDENTAL_DISTANCE, size)
                },
                |offset| x + staff_len(offset, mag),
            );
            for placed in &accidental_layout.glyphs {
                push_glyph(
                    out,
                    ItemKind::Accidental,
                    placed.name,
                    accidental_x + staff_len(placed.x, size),
                    ny,
                    own,
                );
            }
        }
        // // Port of `tlayout.cpp`/`tdraw.cpp`: the notehead origin is at the
        // left edge of the head, vertically centred on its staff line.
        if !note.hidden {
            push_path(out, ItemKind::Notehead, note.head, head_x, ny, own);
        }
        place_ledger_lines(
            out,
            note.head,
            head_x,
            note.line,
            y,
            own,
            &hidden_ledgers,
            spec.strokes,
        );

        // Dots: // Port of `chordlayout.cpp:2490-2564` (`placeDots`): the
        // line offset was resolved from the note's voice and its dotted
        // neighbours by `crate::dot_position` (`Note::setDotRelativeLine`,
        // `dom/note.cpp:2054-2105`). Shared unison: the down-stem voice's
        // dots are already drawn by the up-stem voice, so suppress them.
        if chord.dots > 0 && !chord.shared_head && !note.hidden {
            let dot_offset = note.dot_offset;
            for index in 0..usize::from(chord.dots) {
                let dx = dot_origin
                    + staff_len(
                        spec.dot_note_distance + index as i32 * spec.dot_dot_distance,
                        size,
                    );
                let dy = y + (note.line + dot_offset) * HALF_SP;
                push_glyph(out, ItemKind::Dot, "augmentationDot", dx, dy, own);
            }
        }
    }

    // Notehead parentheses are chord-level items
    // (`ParenthesisLayout::layoutChordParentheses`,
    // `parenthesislayout.cpp:65-87`).
    out.set_note(None);
    crate::parenthesis::place_note_parentheses(out, chord, x, y, mag);
    // The stem and its flag belong to the chord's anchor notehead.
    if let Some(anchor) = chord.notes.first() {
        out.set_note(Some(anchor.id));
    }
    if chord.notes.is_empty() || !crate::atoms::has_stem(chord.duration) {
        out.set_note(None);
        return;
    }
    let top = chord.notes.iter().map(|n| n.line).min().unwrap();
    let bottom = chord.notes.iter().map(|n| n.line).max().unwrap();
    let anchor_head = if up {
        chord.notes.first()
    } else {
        chord.notes.last()
    };
    let head = anchor_head
        .and_then(|n| glyph(n.head))
        .or_else(|| chord.notes.first().and_then(|n| glyph(n.head)))
        .unwrap();
    let head_left = staff_len(units_to_fixed(head.bbox[0]), size);
    let head_w = units_to_fixed(head.bbox[2] - head.bbox[0]);
    let stem_len = beam.map_or(chord.stem_len, |(_, length)| length);
    let anchor_line = if up { bottom } else { top };
    let ny = y + anchor_line * HALF_SP;
    // A grace stem sits where `grace.rs` reserves it; ordinary stems keep
    // their position on the head's SMuFL stem anchor (`StemLayout::stemPosX`,
    // `stemlayout.cpp:187-205`).
    let anchor_x = anchor_head.map_or_else(
        || stem_anchor_x("noteheadBlack", up),
        |note| stem_anchor_x(note.head, up),
    );
    let stem_x = if chord.grace {
        stem_left(x, head_w, up, size, spec.strokes)
    } else {
        x - head_left + staff_len(spec.strokes.stem_left(anchor_x, up), mag)
    };
    // // Port of `tlayout.cpp:5180-5187` (`TLayout::layoutStem`): the drawn
    // stem starts at the notehead's SMuFL stem anchor, not at the note's
    // centre. SMuFL anchor y is up-positive; our page coordinates are
    // down-positive, hence the sign flip. `stemlayout.cpp:227-242`
    // (`StemLayout::stemPos`) supplies the horizontal side of the stem.
    let anchor_head_name = anchor_head.map_or("noteheadBlack", |note| note.head);
    // A small chord (grace) reads the notehead's SMuFL stem anchor directly,
    // scaled by `intrinsicMag()` (`Note::stemUpSE` / `stemDownNW`,
    // `dom/note.cpp:1158-1177`, `EngravingItem::symSmuflAnchor`,
    // `dom/engravingitem.cpp:1830-1833`); normal notes keep the calibrated
    // offset.
    let anchor_y = if own < 1024 {
        small_stem_anchor_offset(anchor_head_name, up, own)
    } else {
        scaled(stem_anchor_offset(anchor_head_name, up), own)
    };
    // The far end stays at `note ± stemLength`; only the notehead end moves
    // to the anchor (`tlayout.cpp:5198-5201` computes y2 independently).
    let (base_sy, base_ey) = if up {
        (ny - stem_len, ny + anchor_y)
    } else {
        (ny + anchor_y, ny + stem_len)
    };
    let flag_name_value = if beam.is_none() {
        flag_name(chord.duration, up)
    } else {
        None
    };
    // `TLayout::layoutStem` (`tlayout.cpp:5193-5196`): a hooked stem without
    // a beam is extended by the hook's SMuFL anchor (`stemUpNW` for an up
    // stem, `stemDownSW` for a down stem), scaled by the chord magnitude.
    // Only small notes get it here; normal-note stems keep their previous
    // calibrated result.
    let (sy, ey) = if own < 1024 {
        if let Some(name) = flag_name_value {
            let hook_anchor = hook_anchor_offset(name, up, own);
            if up {
                (base_sy + hook_anchor, base_ey)
            } else {
                (base_sy, base_ey + hook_anchor)
            }
        } else {
            (base_sy, base_ey)
        }
    } else {
        (base_sy, base_ey)
    };
    // // Port of `stemlayout.cpp:227-242` and `tlayout.cpp:5143-5175`: a
    // stem is a rectangle from the notehead anchor to `stemLength` away.
    out.push(DisplayItem::rect(
        ItemKind::Stem,
        stem_x,
        sy,
        // `Stem::lineWidthMag` (`stem.cpp:69-71`).
        scaled(spec.strokes.stem_width, own),
        ey - sy,
    ));
    let mut flag = None;
    if let Some(name) = flag_name_value {
        let _ = (top, bottom);
        // `Stem::flagPosition` (`dom/stem.cpp:75-78`) uses the unadjusted
        // `±length`, not the hook-anchor-adjusted far end.
        let flag_y = if up { base_sy } else { base_ey };
        push_glyph(out, ItemKind::Flag, name, stem_x, flag_y, own);
        flag = Some((name, stem_x, flag_y));
    }
    // `ChordLayout::layoutStem` (`chordlayout.cpp:1266-1272`): the slash
    // exists for an acciaccatura and only on the first chord of a beam.
    if chord.slash && (beam.is_none() || beam_first) {
        let style = crate::stem_slash::Style::from_page(spec);
        let line = crate::stem_slash::line(
            &crate::stem_slash::Input {
                up,
                own_mag: own,
                staff_mag: mag,
                stem_x,
                stem_width: spec.strokes.stem_width,
                stem_top: sy,
                stem_bottom: ey,
                flag,
                beamed: beam.is_some(),
                beam_axis,
            },
            &style,
        );
        crate::stem_slash::place(out, line);
    }
    out.set_note(None);
}

#[allow(clippy::too_many_arguments)] // page-local helper: item, bounds, staff y and beam override
fn place_event(
    out: &mut DisplayList,
    event: &Atom,
    x: i32,
    right: i32,
    header_end: i32,
    measure_end: i32,
    y: i32,
    mm_rest_count: u16,
    mm_rest_one: bool,
    measure_numbering: i32,
    mm_rest_number: MmRestNumber,
    beam: Option<(bool, i32)>,
    beam_axis: Option<BeamAxis>,
    beam_first: bool,
    _lyrics_em: i32,
    spec: &PageSpec,
    offset_voices: bool,
    rest_offset: i32,
    rest_merged: bool,
    mag: i32,
) {
    match event.kind {
        AtomKind::Clef { name, clef, small } => {
            // // Port of `tlayout.cpp:1694-1727`: the table's line fixes the
            // glyph origin; `lineDist` is 1.0 on our five-line staff, so the
            // offset from the top line is `(5 - line) * spatium`.
            if let Some(index) = scoretk_smufl::glyph_index(name) {
                out.push(DisplayItem::glyph_mag(
                    ItemKind::Clef,
                    index,
                    x,
                    y + crate::clef::origin_offset(clef, SP),
                    crate::courtesy::clef_mag(small),
                ));
            }
        }
        AtomKind::KeySig {
            fifths,
            prev_fifths,
            naturals,
            clef,
        } => place_key_sig(
            out,
            fifths,
            prev_fifths,
            naturals,
            clef,
            x,
            y,
            &HeaderStyle::from_page(spec),
        ),
        AtomKind::TimeSig {
            numerator,
            denominator,
            ..
        } => place_time_sig(out, numerator, denominator, x, y),
        AtomKind::Chord => {
            if let Some(chord) = event.chord.as_ref().filter(|_| event.dy == 0) {
                place_chord(out, chord, x, y, beam, beam_axis, beam_first, mag, spec);
                if let Some(cue) = &event.trill_cue {
                    crate::trill_cue_note::place(
                        out,
                        cue,
                        x,
                        y,
                        mag,
                        spec.bracketed_accidental_padding,
                        spec.strokes,
                    );
                }
            }
        }
        AtomKind::MeasureRepeat => {
            out.set_note(None);
            crate::measure_repeat::place_sign(out, header_end, measure_end, y);
        }
        AtomKind::Rest { dots, measure, .. } => {
            out.set_note(Some(event.id));
            if rest_merged {
                // The surviving rest keeps its own identity; the skipped
                // duplicate must not leak it to the following bar line.
                out.set_note(None);
                return;
            }
            // // Port of `RestLayout::layoutRest` (`restlayout.cpp:145-176`):
            // the glyph origin is `naturalLine + voiceOffset +
            // wholeRestOffset` below the staff top, then the collision moves.
            // `computeVoiceOffset` (`:694-765`) already decided the voice
            // offset: voices 0/2 move one line up, 1/3 one line down.
            let rest_y = crate::rests::rest_origin(event, y, offset_voices) + rest_offset;
            // The MMRest branch keeps the header exception of
            // `getMeasureStartEndPos` (`measurelayout.cpp:1435-1440`): x1 is
            // the first chord/rest segment x minus `barNoteDistance`.
            let x1 = x - BAR_NOTE_DISTANCE;
            let old_style_single = mm_rest_one && spec.single_measure_mm_rest_use_normal_rest;
            if mm_rest_count > 1 || mm_rest_one {
                // // Port of `MeasureLayout::layoutMeasure`
                // (`measurelayout.cpp:1477-1492`, `:2997-3005`): an MMRest
                // is centred in the free space, inset by
                // `multiMeasureRestMargin` (1.25 sp) on both sides.
                let margin = 5 * SP / 4;
                let left = x1 + margin;
                let width = (right - x1 - 2 * margin).max(SP / 2);
                let mid = y + 2 * SP;
                // `MMRest::shouldShowNumberByDefault` (`dom/mmrest.cpp:57-68`):
                // an old-style one-measure MMRest obeys
                // `singleMeasureMMRestShowNumber`; every other MMRest shows
                // its number. `mm_rest_number` already hides it on the top
                // staff of a multi-staff part under `mmRestBetweenStaves`.
                let show_number = !(old_style_single && !spec.single_measure_mm_rest_show_number);
                let number_placement = if show_number {
                    mm_rest_number
                } else {
                    MmRestNumber::Hidden
                };
                if old_style_single {
                    // // Port of `TLayout::layoutMMRest` (`tlayout.cpp:3990-
                    // 4019`) and `TDraw::draw(const MMRest*)` (`tdraw.cpp:
                    // 2268-2276`): a one-measure old-style MMRest draws
                    // `restWhole` at `x = (restWidth - symsWidth) / 2`,
                    // `y = -spatium` below its middle-line origin, and its
                    // number at `MMRest::numberPos` (`dom/mmrest.cpp:82-98`).
                    if event.voice == 0 {
                        place_mmrest_number(
                            out,
                            mm_rest_count,
                            left,
                            width,
                            mid,
                            spec,
                            number_placement,
                        );
                    }
                    let rest_width = glyph("restWhole")
                        .map_or(SP, |item| units_to_fixed(item.bbox[2] - item.bbox[0]));
                    let rest_x = left + (width - rest_width) / 2;
                    out.glyph(ItemKind::Rest, "restWhole", rest_x, y + SP);
                    out.set_note(None);
                    return;
                }
                let bar_y = mid - 7 * SP / 20;
                let bar_height = 7 * SP / 10;
                // // Port of `TDraw::draw(const MMRest*)` (`tdraw.cpp:2247-
                // 2310`): the number is drawn before the bar, only for voice
                // 1 (`track() % VOICES`), and `mmRestNumberMaskHBar` splits
                // the bar when its ink overlaps it (`numberBox.bottom() >=
                // -halfThickness && numberBox.top() <= halfThickness`).
                let number = if event.voice == 0 {
                    place_mmrest_number(
                        out,
                        mm_rest_count,
                        left,
                        width,
                        mid,
                        spec,
                        number_placement,
                    )
                } else {
                    None
                };
                let mut segments: [(i32, i32); 2] = [(left, width), (0, 0)];
                if let Some((_, ny0, _, ny1, number_width)) = number {
                    if spec.mm_rest_number_mask_h_bar
                        && ny1 >= mid - bar_height / 2
                        && ny0 <= mid + bar_height / 2
                    {
                        let midpoint = left + width / 2;
                        let gap = (number_width + SP) / 2;
                        let split = (midpoint - gap - left).clamp(0, width);
                        let resume = (midpoint + gap - left).clamp(0, width);
                        segments = [(left, split), (left + resume, width - resume)];
                    }
                }
                for (start, length) in segments {
                    if length > 0 {
                        out.push(DisplayItem::rect(
                            ItemKind::Rest,
                            start,
                            bar_y,
                            length,
                            bar_height,
                        ));
                    }
                }
                for end in [left, left + width - SP / 5] {
                    out.push(DisplayItem::rect(
                        ItemKind::Rest,
                        end,
                        mid - SP,
                        SP / 5,
                        2 * SP,
                    ));
                }
                // // Port of `MeasureLayout::layoutMMRestRange`
                // (`measurelayout.cpp:1352-1395`): with
                // `mmRestShowMeasureNumberRange`, the covered measures are
                // written `first–last` (an en dash; one number for a single
                // measure), centred on the bar in the range style (8 pt,
                // not spatium dependent) and placed below the staff
                // (`mmRestRangeVPlacement` BELOW, `styledef.cpp:1261`, one
                // spatium under it, `:1259`). `MMRestRange::setXmlText`
                // wraps it in brackets per `mmRestRangeBracketType`
                // (`dom/mmrestrange.cpp:92-106`; the witness style keeps
                // the default `MMRestRangeBracketType::BRACKETS`) and the
                // range style is italic (`mmRestRangeFontStyle`,
                // `styledef.cpp:1256`).
                if event.voice == 0 && spec.mm_rest_show_measure_number_range {
                    let first = measure_numbering.saturating_add(1);
                    let last = measure_numbering.saturating_add(i32::from(mm_rest_count));
                    let range = if mm_rest_count > 1 {
                        alloc::format!("{first}–{last}")
                    } else {
                        alloc::format!("{first}")
                    };
                    let text = match spec.mm_rest_range_bracket_type {
                        0 => alloc::format!("[{range}]"),
                        1 => alloc::format!("({range})"),
                        _ => range,
                    };
                    let em = text_font_em(spec, MM_REST_RANGE_FONT_SIZE, false);
                    // `place_text_kind` anchors the run's top and derives the
                    // baseline from the cap height, so the top goes one
                    // spatium under the staff.
                    place_text_kind_styled(
                        out,
                        ItemKind::Text,
                        &text,
                        left + width / 2,
                        y + STAFF_HEIGHT + MM_REST_RANGE_POS_BELOW,
                        em,
                        false,
                        spec.mm_rest_range_italic,
                        1,
                        mag,
                    );
                }
                out.set_note(None);
                return;
            }
            // // Port of `Rest::getSymbol` (`rest.cpp:246-284`) after
            // `updateSymbol`: the ledger-line variant follows the final line.
            // `rest_y` is page-absolute; the glyph line is staff-local
            // (`RestLayout::updateSymbol` divides `item->pos().y()`).
            let name = crate::rests::rest_glyph(event, rest_y - y);
            let no_ledger = crate::rests::rest_no_ledger_width(event);
            // // Port of `measurelayout.cpp:1479-1482, 1501-1514`: a
            // full-measure rest is centred in the free space from the right
            // edge of the header to the measure's end, not at its own segment
            // x. In measure 1 the old left bound (segment x minus
            // `barNoteDistance`) sat on the 12/8 time signature.
            let rest_x = if measure {
                crate::rests::full_rest_x(header_end, measure_end, name)
            } else {
                x
            };
            out.glyph(ItemKind::Rest, name, rest_x, rest_y);
            // // Port of `RestLayout::layoutRest` (`restlayout.cpp:167-176`):
            // the dot sits `symWidthNoLedgerLines + dotNoteDistance` right of
            // the rest origin, `dotDotDistance` apart, at `dotLine` half
            // spaces (`Rest::getDotline`, `rest.cpp:339-361`, positive down).
            let dot_y = rest_y + crate::rests::rest_dot_line(event) * HALF_SP;
            for index in 0..usize::from(dots) {
                out.glyph(
                    ItemKind::Dot,
                    "augmentationDot",
                    staff_x(
                        rest_x,
                        rest_x
                            + no_ledger
                            + spec.dot_note_distance
                            + index as i32 * spec.dot_dot_distance,
                        mag,
                    ),
                    dot_y,
                );
            }
            out.set_note(None);
        }
    }
}

/// // Port of `SystemLayout::createSkylines` (`systemlayout.cpp:1609-1724`):
/// one north/south skyline per staff of a system, built from the items that
/// are actually drawn. Item bounding boxes play the role of MuseScore's
/// `EngravingItem::shape()`, in coordinates relative to the staff's top line.
/// The measure number, brackets, instrument names and initial bar line are
/// attributed to the first staff of the system (`systemlayout.cpp:1285,
/// :1900-1940`); title-frame credits are not part of any staff skyline.
pub(crate) fn skyline_from_items(
    items: &[DisplayItem],
    list: &DisplayList,
    staff_y: i32,
    spec: &PageSpec,
    include_lyrics: bool,
) -> Skyline {
    let mut skyline = Skyline::new();
    // `TextLayout::layoutTextBlock` (`textlayout.cpp:300-373`) gives a text
    // block one rectangle per `TextFragment`, not one per glyph;
    // `computeTextHighResShape` (`:139-172`), one box per character, is for
    // lyrics only. The other items keep their ordinary box.
    let is_curve_spanner = |item: &DisplayItem| {
        matches!(
            item.kind,
            ItemKind::Slur | ItemKind::Tie | ItemKind::Parenthesis
        ) && matches!(item.geometry, Geometry::Curve(_))
    };
    let frames = crate::text_shape::frames_where(items, list, |item| {
        if !include_lyrics && item.kind == ItemKind::Lyrics {
            return false;
        }
        // `Autoplace::autoplaceMeasureElement` (`autoplace.cpp:136-198`)
        // only adds an item to the skyline inside `if (item->autoplace())`:
        // a n-olet with `<autoplace>0` stays out of every skyline.
        if item.skyline_ignored {
            return false;
        }
        // Choir brackets, piano braces and instrument names are drawn by
        // `layoutBracketsVertical`/`layoutInstrumentNames`, after the
        // skylines are built; MuseScore does not add them to a skyline
        // (`systemlayout.cpp:1609-1724`, `:2588-2598`).
        if matches!(item.kind, ItemKind::Bracket | ItemKind::InstrumentName) {
            return false;
        }
        // A bar line spanning several staves is drawn once for the whole
        // system; it must not count as ink reaching to the bottom of the
        // grand staff on the first staff's skyline. MuseScore adds the
        // per-staff bar-line shapes instead (`systemlayout.cpp:1625-1629`).
        if item.kind == ItemKind::BarLine
            && matches!(item.geometry, Geometry::Rect { h, .. } if h > STAFF_HEIGHT + SP)
        {
            return false;
        }
        // Curves and staff lines have their own composite shape below.
        if is_curve_spanner(item) || item.kind == ItemKind::StaffLine {
            return false;
        }
        true
    });
    for frame in frames {
        let (x0, y0, x1, y1) = frame.bbox;
        let y0 = y0 - staff_y;
        let y1 = y1 - staff_y;
        // `LyricsLayout::addToSkyline` (`lyricslayout.cpp:704-742`) translates
        // a lyric's shape by `Lyrics::yRelativeToStaff()`
        // (`lyrics.cpp:521-531`), which reads `EngravingItem::pos()`:
        // `ldata()->pos() + m_offset` (`engravingitem.h:680`). The
        // `lyricsPosBelow` text-style offset is part of that position, so the
        // drawn bbox already is MuseScore's skyline shape. Shifting it back up
        // by the offset put a magnified staff's lyrics above the next staff
        // (Magnificat pages 5-7 at 150 % and 200 %).
        let south_pad = if frame.kind == ItemKind::Lyrics {
            (spec.lyrics_min_bottom_distance - spec.min_vertical_distance).max(0)
        } else {
            0
        };
        skyline.add(x0, y0, x1, y1, STAFF_HEIGHT, south_pad);
    }
    for item in items {
        if item.skyline_ignored {
            continue;
        }
        // A slur, a tie or a parenthesis enters the skyline with the composite
        // shape of its curve, not with the box of its control points
        // (`ParenthesisLayout::createPathAndShape`,
        // `parenthesislayout.cpp:313-334`). The only other
        // curves, the rings of a niente hairpin tip, keep their box: it lies
        // inside the box of the hairpin's strokes, which is all
        // `TLayout::layoutHairpinSegment` gives a skyline.
        if is_curve_spanner(item) {
            if let Geometry::Curve(path) = item.geometry {
                for (x0, y0, x1, y1) in crate::curve_shape::boxes(path) {
                    skyline.add(x0, y0 - staff_y, x1, y1 - staff_y, STAFF_HEIGHT, 0);
                }
            }
            continue;
        }
        if item.kind == ItemKind::StaffLine {
            if let Some((x0, y0, x1, y1)) = item.bbox(list) {
                skyline.add_staff_line(x0, y0 - staff_y, x1, y1 - staff_y);
            }
        }
    }
    skyline
}

/// // Port of `LyricsLayout::checkCollisionsWithStaffElements` and
/// `moveThisVerseAndOuterOnes` (`lyricslayout.cpp:616-702`): the minimum
/// distance is measured between the staff's south skyline and the **whole
/// verse's** skyline (`:634-650`), then one `diff` moves every `Lyrics` of
/// that verse and all outer verses (`:679-701`). Moving glyph by glyph, as
/// the earlier `lyric_autoplace_moves` did, split "Minuit" across three
/// baselines. The result is indexed by verse.
fn lyric_verse_moves(
    events: &[(i32, &Atom)],
    em: i32,
    staff_y: i32,
    skyline: &Skyline,
    spec: &PageSpec,
    above: bool,
) -> Vec<i32> {
    let max_verse = events
        .iter()
        .flat_map(|(_, event)| event.lyrics.iter())
        .filter(|lyric| {
            if above {
                lyric.placement == Placement::Above
            } else {
                lyric.placement != Placement::Above
            }
        })
        .map(|lyric| lyric.verse)
        .max()
        .unwrap_or(0);
    let mut offsets = vec![0; max_verse + 1];
    let mut required = vec![0; max_verse + 1];
    for (x, event) in events {
        for lyric in &event.lyrics {
            if lyric.text.is_empty() {
                continue;
            }
            if above != (lyric.placement == Placement::Above) {
                continue;
            }
            let width = text_run_width(&lyric.text, em, false, false);
            let centre = *x + SP / 2;
            let (x0, x1) = (centre - width / 2, centre + width / 2);
            if above {
                let line = lyric_line_offset(max_verse.saturating_sub(lyric.verse), em, spec);
                let top_rel = -spec.lyrics_pos_below - line - text_cap_height("M", em, false);
                let bottom_rel = top_rel + text_cap_height("M", em, false);
                if let Some(north) = skyline.north().min_at(x0, x1, 0) {
                    let dy = (bottom_rel + spec.lyrics_min_top_distance - north).max(0);
                    let verse = lyric.verse;
                    required[verse] = required[verse].max(dy);
                }
            } else {
                // The verse's ink starts at the top of the text, one cap
                // height above its baseline (`place_lyrics` positions the
                // baseline at `staffHeight + lyricsPosBelow + line`).
                let top = staff_y
                    + STAFF_HEIGHT
                    + spec.lyrics_pos_below
                    + lyric_line_offset(lyric.verse, em, spec)
                    - text_cap_height("M", em, false);
                if let Some(south) = skyline.south().max_at(x0, x1, 0) {
                    let dy = (south + spec.lyrics_min_top_distance - (top - staff_y)).max(0);
                    let verse = lyric.verse;
                    required[verse] = required[verse].max(dy);
                }
            }
        }
    }
    if above {
        for verse in (0..offsets.len()).rev() {
            offsets[verse] = offsets[verse].max(required[verse]);
            for outer in 0..verse {
                offsets[outer] = offsets[outer].max(offsets[verse]);
            }
        }
        for value in &mut offsets {
            *value = -*value;
        }
    } else {
        for verse in 0..offsets.len() {
            offsets[verse] = offsets[verse].max(required[verse]);
            for outer in verse + 1..offsets.len() {
                offsets[outer] = offsets[outer].max(offsets[verse]);
            }
        }
    }
    offsets
}

/// Emits the repeat marks of one measure above (or below) the top staff.
///
/// // Port of `MarkerLayout::layoutMarker` (`markerlayout.cpp:32-132`) and
/// `TLayout::layoutJump` (`tlayout.cpp:3323-3369`): a symbol marker is
/// centred on the measure's start (or end) bar line, text markers are left or
/// right aligned on that anchor, and every already laid-out item of the staff
/// pushes the mark away through the north/south skyline
/// (`Autoplace::autoplaceMeasureElement`, `autoplace.cpp:128-200`).
#[allow(clippy::too_many_arguments)] // page-local helper: list, measure, style
fn place_repeat_marks(
    out: &mut DisplayList,
    atom: &MeasureAtom,
    grid: &SharedMeasure,
    start_x: i32,
    end_x: i32,
    staff_y: i32,
    part: usize,
    spec: &PageSpec,
    base: &Skyline,
    staff_mag: i32,
) {
    // `Fine`, `To Coda`, `D.S. al Fine`… and the segno/coda symbols follow
    // the same "Taille du texte" knob as every other written indication:
    // `text_font_em` keeps the 10/10 and 18/10 style ratios to the effective
    // lyric em; without the option the MuseScore/CLI style sizes are kept.
    // The 4.7.4 repeat text style is 10 pt, the same value as the lyricist
    // style; passing the page's lyric style keeps the print path byte for
    // byte when a score sets a custom `lyricistFontSize`.
    let repeat_text_em = text_font_em(spec, spec.lyric_font_size, true);
    let repeat_symbol_em = text_font_em(spec, REPEAT_SYMBOL_FONT_SIZE, true);
    for mark in &atom.repeat_marks {
        let kind = match mark.class {
            RepeatClass::Marker => ItemKind::Marker,
            RepeatClass::Jump => ItemKind::Jump,
        };
        let x = if mark.at_end {
            end_x
        } else {
            mark.segment
                .and_then(|segment| grid.xs.get(usize::from(segment)).copied())
                .map_or(start_x, |offset| start_x + offset)
        };
        let below = mark.placement == Placement::Below;
        let baseline = if below {
            staff_y + STAFF_HEIGHT + REPEAT_POS_ABOVE
        } else {
            staff_y - REPEAT_POS_ABOVE
        };
        let mut items = DisplayList::new(out.page);
        if let Some(name) = mark.glyph {
            let (Some(index), Some(symbol)) = (glyph_index(name), glyph(name)) else {
                continue;
            };
            // The SMuFL outline is one em = 4 staff spaces tall; scaling it to
            // the symbol em gives `repeatLeftMusicalSymbolSize` points.
            let mag = repeat_symbol_em / 4;
            let width = units_to_fixed(symbol.bbox[2] - symbol.bbox[0]) * mag / 1024;
            items.push(DisplayItem::glyph_mag(
                kind,
                index,
                staff_x(x, x - width / 2, staff_mag),
                baseline,
                mag,
            ));
        } else if !mark.text.is_empty() {
            let align = if mark.at_end { 2 } else { 0 };
            place_text_baseline(
                &mut items,
                kind,
                &mark.text,
                x,
                baseline,
                repeat_text_em,
                false,
                false,
                align,
                staff_mag,
            );
        } else {
            continue;
        }
        // `Autoplace::autoplaceMeasureElement` compares the mark's shape with
        // the staff skyline and moves it by `d + minDistance`; the display
        // list already holds every item of the staff, so the same rule is
        // applied here before the final skyline is built.
        let mut bounds: Option<(i32, i32, i32, i32)> = None;
        for item in &items.items {
            if let Some((x0, y0, x1, y1)) = item.bbox(&items) {
                bounds = Some(match bounds {
                    None => (x0, y0, x1, y1),
                    Some(old) => (old.0.min(x0), old.1.min(y0), old.2.max(x1), old.3.max(y1)),
                });
            }
        }
        let dy = bounds.map_or(0, |(x0, y0, x1, y1)| {
            if below {
                let Some(south) = base.south().max_at(x0, x1, 0) else {
                    return 0;
                };
                let limit = south + spec.min_vertical_distance;
                (limit - (y0 - staff_y)).max(0)
            } else {
                let Some(north) = base.north().min_at(x0, x1, 0) else {
                    return 0;
                };
                let limit = north - spec.min_vertical_distance;
                (limit - (y1 - staff_y)).min(0)
            }
        });
        out.set_measure(atom.ordinal, part);
        out.set_note(None);
        for mut item in items.items {
            item.translate_y(dy);
            out.push(item);
        }
    }
}

/// Moves a run of just-drawn items clear of the staff outline by
/// `minVerticalDistance` (`Autoplace::autoplaceMeasureElement`,
/// `autoplace.cpp:128-200`; `Skyline::minDistance`, `skyline.cpp:198-206`).
/// The skyline is built from every item drawn before the run, so a direction
/// cannot overlap notes, lyrics or a text drawn earlier.
fn autoplace_direction_run(
    out: &mut DisplayList,
    start: usize,
    staff_y: i32,
    below: bool,
    base: &Skyline,
    spec: &PageSpec,
) -> i32 {
    // `Autoplace::autoplaceSegmentElement` reads `item->minDistance()`
    // (`autoplace.cpp:75`); for a rehearsal mark that is
    // `rehearsalMarkMinDistance`, not the generic `minVerticalDistance`
    // (`styledef.cpp:1379`). The frame is part of the mark's shape
    // (`textbase.cpp:1867-1869`), so it is the framed box that must clear.
    let is_fret = out.items[start..].iter().any(|item| {
        item.kind == ItemKind::FretDiagram && matches!(item.geometry, Geometry::Box { .. })
    });
    let min_distance = if is_fret {
        // FretDiagram::minDistance() is `fretMinDistance` (`styledef.cpp:443`).
        spec.fret_min_distance
    } else if out.items[start..]
        .iter()
        .any(|item| item.kind == ItemKind::RehearsalMark)
    {
        spec.rehearsal_mark_min_distance
    } else if out.items[start..]
        .iter()
        .any(|item| item.kind == ItemKind::Fermata)
    {
        // `Fermata::minDistance()` is `fermataMinDistance`, 0.4 sp
        // (`styledef.cpp:1956`), not the generic `minVerticalDistance` (0.5).
        2 * SP / 5
    } else {
        spec.min_vertical_distance
    };
    let is_mark = out.items[start..]
        .iter()
        .any(|item| item.kind == ItemKind::RehearsalMark);
    let clearance = if is_fret {
        spec.skyline_clearance
    } else if is_mark {
        spec.skyline_clearance.max(min_distance)
    } else {
        0
    };
    // `Autoplace` measures the item's *shape*, element by element, against
    // the skyline (`autoplace.cpp:75,101-119`, `shape.cpp:221-245`): only the
    // parts that overlap horizontally constrain. Unioning the whole run into
    // one box let the tall metronome symbol of a tempo text decide the
    // clearance of its words, which sit far to the right (Minuit chrétien:
    // the dynamic under "Andante" pushed the whole tempo up against the
    // symbol instead of the letter above it). Each item takes the largest
    // constraint it actually meets.
    let boxes: Vec<_> = if is_fret {
        // `TLayout::layoutFretDiagram` puts the shape rectangle and the
        // fingering metrics in the item's shape; the associated Harmony is
        // not part of the diagram's own autoplace (`tlayout.cpp:2519-2527`).
        out.items[start..]
            .iter()
            .filter(|item| item.kind == ItemKind::FretDiagram || item.kind == ItemKind::Text)
            .filter_map(|item| item.bbox(out))
            .collect()
    } else {
        crate::text_shape::boxes(&out.items[start..], out)
    };
    let dy = autoplace_dy(
        boxes.into_iter(),
        staff_y,
        below,
        base,
        min_distance,
        clearance,
    );
    for item in &mut out.items[start..] {
        item.translate_y(dy);
    }
    dy
}

/// The vertical move that clears `boxes` of the staff outline `base`.
fn autoplace_dy(
    boxes: impl Iterator<Item = (i32, i32, i32, i32)>,
    staff_y: i32,
    below: bool,
    base: &Skyline,
    min_distance: i32,
    clearance: i32,
) -> i32 {
    let mut dy = 0;
    for (x0, y0, x1, y1) in boxes {
        if below {
            let Some(south) = base.south().max_at(x0, x1, clearance) else {
                continue;
            };
            // The item's **top** edge must clear the skyline's lowest ink:
            // using its bottom put a dynamic on top of the lyrics below
            // the staff (visible on the Morandi page).
            dy = dy.max((south + staff_y + min_distance - y0).max(0));
        } else {
            let Some(north) = base.north().min_at(x0, x1, clearance) else {
                continue;
            };
            // MuseScore measures the distance from the skyline to the whole
            // incoming shape and moves it up by that gap plus `minDistance`
            // (`autoplace.cpp:75,101-119`, `skyline.cpp:208-215`). For an
            // item above the staff that means its **bottom** edge must clear
            // the north skyline: using its top only subtracted one
            // `minVerticalDistance` and drew a tempo over the staff text at
            // the same segment (moonlight measure 1).
            dy = dy.min((north + staff_y - min_distance - y1).min(0));
        }
    }
    dy
}

/// Union of the ink boxes of a freshly emitted display-list run.
fn bbox_of_items(items: &[DisplayItem], list: &DisplayList) -> Option<(i32, i32, i32, i32)> {
    let mut bounds: Option<(i32, i32, i32, i32)> = None;
    for item in items {
        if let Some((x0, y0, x1, y1)) = item.bbox(list) {
            bounds = Some(match bounds {
                None => (x0, y0, x1, y1),
                Some(old) => (old.0.min(x0), old.1.min(y0), old.2.max(x1), old.3.max(y1)),
            });
        }
    }
    bounds
}

/// A tempo markup run: a SMuFL metronome note or a piece of Edwin text.
/// MuseScore's tempo text is HTML-like (`<sym>metNoteQuarterUp</sym> = 150`,
/// `musicxml-import/direction.rs::read_metronome`, `:737-768`); the LilyPond
/// reader normalises `♩` to the SMuFL private-use U+ECA5 (`events.rs:3025-3029`).
/// MuseScore import parses `<sym>` tags into SMuFL PUA chars via
/// `RichText::from_markup` (`scoretk-core/src/model/text.rs`), so the
/// metronome range U+ECA0..=U+ECB7 (and `♩`) must be accepted here too.
/// Source: SMuFL "Metronome marks" range U+ECA0-U+ECBF.
fn tempo_parts(text: &str, text_font: bool) -> Vec<(Option<&'static str>, String)> {
    // Normalise metronome PUA chars to `<sym>` markup so both raw markup and
    // RichText-parsed plain text feed the same glyph path.
    let mut normalised = String::with_capacity(text.len());
    for ch in text.chars() {
        if ch == '♩' {
            normalised.push_str("<sym>metNoteQuarterUp</sym>");
            continue;
        }
        let cp = ch as u32;
        if (0xECA0..=0xECB7).contains(&cp) {
            if let Some(g) = glyph_by_codepoint(cp as u16) {
                normalised.push_str("<sym>");
                normalised.push_str(g.name);
                normalised.push_str("</sym>");
                continue;
            }
        }
        normalised.push(ch);
    }
    let text = normalised;
    let mut parts = Vec::new();
    let mut rest = text.as_str();
    while let Some(open) = rest.find("<sym>") {
        if open > 0 {
            parts.push((None, String::from(&rest[..open])));
        }
        let after = &rest[open + 5..];
        let Some(close) = after.find("</sym>") else {
            break;
        };
        let name = &after[..close];
        // Un `<sym>` de texte est dessiné avec `musicalTextFont`
        // (`TextFragment::font`, `dom/textbase.cpp:900-902`) : quand c'est
        // « Leland Text », `text.` préfixe son entrée dans la table, plus
        // petite que le glyphe de notation à même taille de point. Les autres
        // polices de texte musical ne sont pas embarquées : repli sur Leland.
        let symbol = if text_font {
            text_symbol(name).or_else(|| glyph(name))
        } else {
            glyph(name)
        };
        if let Some(symbol) = symbol {
            parts.push((Some(symbol.name), String::new()));
        } else {
            parts.push((None, String::from(name)));
        }
        rest = &after[close + 6..];
    }
    if !rest.is_empty() {
        parts.push((None, String::from(rest)));
    }
    parts
}

/// Pen advance of a tempo run, used to decide whether it fits beside a
/// rehearsal mark on the same line. `text_em` and `symbol_em` are the two
/// sizes the run is drawn with (see `place_directions`).
fn tempo_run_width(
    text: &str,
    text_em: i32,
    symbol_em: i32,
    staff_mag: i32,
    text_font: bool,
) -> i32 {
    let symbol_mag = (symbol_em / 4).max(1);
    tempo_parts(text, text_font)
        .iter()
        .map(|(symbol, text)| match symbol {
            Some(name) => glyph(name).map_or(0, |outline| {
                staff_len(
                    units_to_fixed(outline.bbox[2] - outline.bbox[0]) * symbol_mag / 1024,
                    staff_mag,
                )
            }),
            None => staff_len(text_run_width(text, text_em, true, false), staff_mag),
        })
        .sum()
}

/// True for a vocal instrument (MuseScore 4.7.4
/// `Instrument::isVocalInstrument`, `dom/instrument.cpp:792`): the family of the
/// template is `voices` or `voice-groups`. Sources without a template
/// identifier are judged on their MusicXML sound identifier.
fn is_vocal_instrument(instrument: &scoretk_core::model::Instrument) -> bool {
    match &instrument.musescore_id {
        Some(id) => scoretk_core::instruments::VOCAL_TEMPLATE_IDS.contains(&id.as_str()),
        None => {
            let id = instrument.id.trim();
            id == "voice" || id.starts_with("voice.") || id.starts_with("voice-")
        }
    }
}

/// Which directions are laid out in one `place_directions` call. The C++
/// order (`SystemLayout::layoutSystemElements`, `systemlayout.cpp:1276-1362`)
/// puts rehearsals and tempo texts after the volta brackets, so they must
/// autoplace against a skyline that already contains the voltas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DirectionPhase {
    /// No volta on this staff's system: every direction is laid out in one
    /// pass before the lyrics, as before. Keeping this path unchanged also
    /// keeps a score without voltas byte-identical.
    All,
    /// Dynamics, expression/staff/system text, harmony, figured bass and the
    /// hairpin pass, before lyrics and voltas.
    BeforeVolta,
    /// Rehearsal marks and tempo texts, after voltas and before markers/jumps.
    AfterVolta,
}

fn in_direction_phase(kind: &DirectionKind, phase: DirectionPhase) -> bool {
    let late = matches!(
        kind,
        DirectionKind::Tempo { .. } | DirectionKind::RehearsalMark { .. }
    );
    match phase {
        DirectionPhase::All => true,
        DirectionPhase::BeforeVolta => !late,
        DirectionPhase::AfterVolta => late,
    }
}

/// Emits the segment annotations of one staff: dynamics below the staff,
/// centred on the notehead (`dynamicsPlacement` and `centerOnNotehead`,
/// `styledef.cpp:763,768`), tempo above it (`tempoPlacement`, `:1156`).
/// // Port of `TLayout::layoutDynamic` (`tlayout.cpp:3505-3513`) and
/// `DynamicsLayout::doLayoutDynamic` (`dynamicslayout.cpp:64-97`).
#[allow(clippy::too_many_arguments)] // page-local helper: list, atoms, grid, style
fn place_directions(
    out: &mut DisplayList,
    atoms: &[MeasureAtom],
    system: &crate::breaking::SystemPlan,
    events: &[(i32, &Atom)],
    grids: &[SharedMeasure],
    left: i32,
    open: crate::open_ends::OpenEnds,
    y: i32,
    part: usize,
    spec: &PageSpec,
    base: &Skyline,
    ink_base: &Skyline,
    staff_mag: i32,
    staff_start: usize,
    phase: DirectionPhase,
    measure_numbers: Option<(
        &crate::measure_number::MeasureNumberLayout<'_>,
        crate::measure_number_placement::StaffTarget,
    )>,
) -> Vec<crate::snapping::Node> {
    // Most text families go through `text_font_em`: with cantus' `lyricSize`
    // they keep their 4.7.4 style ratio to the effective lyric em (10/10 for
    // dynamics and staff/system text, 11/10 for expression and voltas, 8/10
    // for measure numbers); without it the point style is kept. Tempo and
    // rehearsal marks are the exception: they are drawn at the lyric em
    // itself (deliberate departure, see below).
    // `styledef.cpp:1114,1131,1293,1311,1149,1363,620,1210,878`.
    // `TextLayout::layoutBaseTextBase` centres a notehead-relative item on
    // `layoutWidth = symWidth(noteheadBlack) * staffMag`
    // (`textlayout.cpp:200-204`), i.e. the head's own width, not a fixed
    // one-space width. With `AlignH::HCENTER` the alignment point is half of
    // that width from the segment's x, which is where the head's bbox starts.
    let head_centre = glyph("noteheadBlack")
        .map(|head| units_to_fixed(head.bbox[2] - head.bbox[0]) / 2)
        .unwrap_or(SP / 2);
    let harmony_em = harmony_em(spec);
    // Deliberate departure from MuseScore, decided for e-reader readability:
    // a tempo text and a rehearsal mark are drawn at the lyric em itself
    // (the same text size as the syllables), not at the 12 pt / 14 pt style
    // ratio to `lyricsOddFontSize`. `lyric_em` is the single scaling
    // point, so « Taille du texte » (`lyricSize`, the serve's `set text`)
    // moves them exactly like the syllables.
    let lyric = lyric_em(spec);
    let tempo_em = lyric;
    // A `<sym>` in the tempo run is a TextFragment of the tempo text: it
    // keeps the style's `MUSIC_SYMBOL_SIZE` / text size ratio
    // (`tempoMusicalSymbolSize` 20 pt over `tempoFontSize` 12 pt,
    // `dom/textbase.cpp:899-905`; `styledef.cpp:1151,2181`). Its outline is
    // the `Leland Text` one (`musicalTextFont`, `:591`), smaller than the
    // notation glyph at the same point size.
    let tempo_symbol_em = if spec.tempo_font_size > 0.0 {
        (f64::from(tempo_em) * spec.tempo_musical_symbol_size / spec.tempo_font_size).round() as i32
    } else {
        tempo_em
    };
    let tempo_bold = spec.tempo_font_style & 1 != 0;
    let rehearsal_em = lyric;
    let rehearsal_bold = spec.rehearsal_mark_font_style & 1 != 0;
    // A direction must also clear the directions drawn before it: after each
    // one, its shape joins the skyline used by the next one.
    let mut base = base.clone();
    let directions_start = out.items.len();
    // The last framed mark, for a tempo on the same segment: MuseScore's
    // reference places that tempo to the right of the mark, on its line
    // (here the witness moves the mark 3.7 sp left with `<offset x="-3.7">`).
    // Only a mark that was actually framed is remembered.
    let mut last_mark: Option<(usize, u16, i32, i32)> = None;
    // Source measure, ink and text baseline of a tempo anchored on a
    // multi-measure rest, in page coordinates. A compressed rest can be much
    // narrower than its tempo text, which then runs over the following
    // measure; a later rehearsal mark slides beside it instead of stacking
    // above it (see the mark branch).
    let mut mmrest_tempo: Option<(usize, i32, i32, i32, i32, i32)> = None;
    // LilyPond's `Chord_name_engraver` prints the current chord again at a
    // line break (`chordChanges = ##t`): an unchanged symbol is suppressed
    // *within* a system, but the first chord event of the next system is
    // always printed. The reader dropped the repeated events from the model,
    // so recover the last label from the preceding measures and draw it at
    // the first event of this system when no new label is printed there.
    let carried = if phase != DirectionPhase::AfterVolta {
        atoms[..system.first].iter().rev().find_map(|atom| {
            atom.directions
                .iter()
                .rev()
                .find_map(|direction| match &direction.kind {
                    DirectionKind::Harmony {
                        text,
                        grid: true,
                        chord_changes: true,
                    } => Some(text.clone()),
                    _ => None,
                })
        })
    } else {
        None
    };
    if phase != DirectionPhase::AfterVolta {
        if let (Some(text), Some((event_x, first_event))) = (carried.as_deref(), events.first()) {
            let first_has_label = atoms[system.first].directions.iter().any(|direction| {
                direction.segment == first_event.segment
                    && matches!(&direction.kind, DirectionKind::Harmony { grid: true, .. })
            });
            if !first_has_label {
                out.set_measure(atoms[system.first].ordinal, part);
                out.set_note(None);
                place_text_baseline(
                    out,
                    ItemKind::Harmony,
                    text,
                    *event_x,
                    y + HARMONY_POS_ABOVE,
                    harmony_em,
                    false,
                    false,
                    0,
                    staff_mag,
                );
            }
        }
    }
    // MuseScore lays out the segment annotations of every measure first
    // (dynamics, expression, hairpins; `SystemLayout::layoutSystemElements`
    // calls `layoutDynamicExpressionAndHairpins`, `systemlayout.cpp:1276`)
    // and the system tempo texts afterwards (`:1345-1350`). Keeping the
    // measure order for tempo put it on the skyline before a later measure's
    // dynamic, so the dynamic was pushed above the words instead of the
    // words above the dynamic (Minuit chrétien: `p` under "Andante").
    let measure_xs: Vec<i32> = {
        let mut xs = Vec::with_capacity(system.count);
        let mut x = left;
        for grid in grids.iter().take(system.count) {
            x += grid.lead;
            xs.push(x);
            x += grid.end();
        }
        xs
    };
    let event_offsets: Vec<usize> = {
        let mut offsets = Vec::with_capacity(system.count);
        let mut offset = 0;
        for atom in &atoms[system.first..system.first + system.count] {
            offsets.push(offset);
            offset += atom.events.len();
        }
        offsets
    };
    let mut order: Vec<(usize, usize)> = Vec::new();
    for (measure, atom) in atoms[system.first..system.first + system.count]
        .iter()
        .enumerate()
    {
        // Stable key: dynamic (0); rehearsal mark sharing a segment with a tempo,
        // so layoutTempoText aligns right of it (tlayout.cpp:5580-5598) (1); rest (2).
        let mut indices: Vec<usize> = (0..atom.directions.len())
            .filter(|&i| in_direction_phase(&atom.directions[i].kind, phase))
            .collect();
        indices.sort_by_key(|&i| {
            let d = &atom.directions[i];
            match &d.kind {
                DirectionKind::Dynamic { .. } => 0,
                DirectionKind::RehearsalMark { .. }
                    if atom.directions.iter().any(|o| {
                        o.segment == d.segment && matches!(o.kind, DirectionKind::Tempo { .. })
                    }) =>
                {
                    1
                }
                _ => 2,
            }
        });
        order.extend(indices.into_iter().map(|index| (measure, index)));
    }
    // Stable sort: within each pass the measure order above is preserved.
    // Tempo texts come after the measure annotations, rehearsal marks after
    // them (`systemlayout.cpp:1276,1345-1350,1361-1363`) - except a mark of
    // the tempo's own segment, which `layoutTempoText` reads to place the
    // tempo beside it (`tlayout.cpp:5580-5598`), so that mark is laid out
    // first, in pass 0.
    let pass = |&(measure, index): &(usize, usize)| {
        let atom = &atoms[system.first + measure];
        let direction = &atom.directions[index];
        let shares_tempo = atom.directions.iter().any(|other| {
            other.segment == direction.segment && matches!(other.kind, DirectionKind::Tempo { .. })
        });
        match &direction.kind {
            // `SystemLayout::layoutSystemElements` (`systemlayout.cpp:1269-
            // 1276`): figured bass and the dynamics/expressions/hairpins pass
            // come before the text lines, measure numbers and ottavas.
            DirectionKind::FiguredBass(..) => -1,
            DirectionKind::StaffText {
                style: FreeTextStyle::Expression,
                ..
            } => 0,
            // Harmonies (chord symbols), staff/system texts and instrument
            // changes follow the measure numbers and ottavas
            // (`systemlayout.cpp:1305-1326`), so they see their shapes.
            DirectionKind::Harmony { .. }
            | DirectionKind::FretDiagram { .. }
            | DirectionKind::InstrumentChange { .. }
            | DirectionKind::StaffText { .. } => 1,
            // A rehearsal mark sharing a tempo's segment is laid out first so
            // `layoutTempoText` can place the tempo beside it
            // (`tlayout.cpp:5580-5598`); it still follows the measure numbers.
            DirectionKind::RehearsalMark { .. } if shares_tempo => 1,
            DirectionKind::Tempo { .. } => 2,
            DirectionKind::RehearsalMark { .. } => 3,
            _ => 0,
        }
    };
    order.sort_by_key(pass);
    // Hairpins follow the dynamics of the whole system and precede tempo
    // texts and marks (`systemlayout.cpp:985-1020,1276`). They ignore the
    // dynamics, so they get their own skyline.
    let hairpins_at = order.partition_point(|entry| pass(entry) <= 0);
    // Continuation lines are drawn once every figured bass has its place.
    let lines_at = order.partition_point(|entry| pass(entry) < 0);
    let figured = crate::figured_bass::StaffSystem {
        atoms: &atoms[system.first..system.first + system.count],
        events,
        event_offsets: &event_offsets,
        grids,
        measure_xs: &measure_xs,
    };
    let mut placed_figures: Vec<crate::figured_bass::Placed> = Vec::new();
    let mut hairpin_base = base.clone();
    let mut figured_bass_base = base.clone();
    // Dynamics and hairpins ignore each other in MuseScore's autoplace
    // (`autoplace.cpp:394-412`), so a dynamic must not stack on a previous
    // dynamic of the same system.
    let mut dynamic_base = base.clone();
    let hairpin_page = crate::hairpins::HairpinPage {
        atoms: &atoms[system.first..system.first + system.count],
        grids,
        measure_xs: &measure_xs,
        y,
        part,
        vocal_above: spec.dynamics_above_vocal_staves
            && part < 64
            && (spec.vocal_parts_mask & (1u64 << part)) != 0,
        staff_mag,
        spec,
        continuation_x: open.start,
        open_end: open.end,
    };
    // Trill lines come before every direction
    // (`SystemLayout::layoutSystemElements`, `systemlayout.cpp:1261`), and
    // only once: the AfterVolta call finds them already in `out`.
    if phase != DirectionPhase::AfterVolta {
        let trills = crate::lines::place_trills(out, &hairpin_page, &base);
        for skyline in [&mut base, &mut hairpin_base, &mut figured_bass_base] {
            skyline.merge(skyline_from_items(
                &out.items[trills.clone()],
                out,
                y,
                spec,
                true,
            ));
        }
    }
    let mut attached: Vec<crate::hairpins::Attached> = Vec::new();
    let mut snapped_nodes = Vec::new();
    let mut drawn_text_lines: Option<core::ops::Range<usize>> = None;
    // The end of the list is a step of its own, for a system without tempo.
    for (at, entry) in order.iter().map(Some).chain([None]).enumerate() {
        if phase != DirectionPhase::AfterVolta && at == lines_at {
            crate::figured_bass::place_lines(out, &figured, &placed_figures, part, staff_mag, spec);
        }
        if phase != DirectionPhase::AfterVolta && at == hairpins_at {
            let start = out.items.len();
            let drawn = crate::hairpins::place_system(out, &hairpin_page, &hairpin_base, &attached);
            let end = out.items.len();
            snapped_nodes = crate::snapping::align(out, &attached, &drawn);
            // Rebuilt, not completed: the signs just moved must leave no ink
            // at their old place (`SystemLayout::updateSkylineForElement`).
            base = hairpin_base.clone();
            base.merge(skyline_from_items(
                &out.items[start..end],
                out,
                y,
                spec,
                true,
            ));
            for a in &attached {
                base.merge(skyline_from_items(
                    &out.items[a.items.clone()],
                    out,
                    y,
                    spec,
                    true,
                ));
            }
            // Text lines (all other spanners) follow the dynamics and
            // hairpins, before measure numbers, ottavas and pedals
            // (`SystemLayout::layoutSystemElements`, `systemlayout.cpp:1278`).
            // They use the staff ink without the measure numbers, which are
            // laid out after them in MuseScore.
            if phase != DirectionPhase::AfterVolta
                && atoms[system.first..system.first + system.count]
                    .iter()
                    .any(|atom| !atom.text_lines.is_empty())
            {
                let mut text_skyline = ink_base.clone();
                let placed: Vec<DisplayItem> = out.items[directions_start..]
                    .iter()
                    .copied()
                    .filter(|item| item.kind != ItemKind::Harmony)
                    .collect();
                text_skyline.merge(skyline_from_items(&placed, out, y, spec, true));
                let drawn = crate::text_lines::place_system(out, &hairpin_page, &text_skyline);
                base.merge(skyline_from_items(
                    &out.items[drawn.clone()],
                    out,
                    y,
                    spec,
                    true,
                ));
                drawn_text_lines = Some(drawn);
            }
            // Measure numbers follow the text lines (`systemlayout.cpp:1280-
            // 1287`) and join their own staff's skyline before ottavas/pedals,
            // lyrics, harmonies, texts and voltas.
            if phase != DirectionPhase::AfterVolta {
                if let Some((numbers, target)) = measure_numbers {
                    let mut number_skyline = base.clone();
                    if let Some(range) = drawn_text_lines.as_ref() {
                        crate::measure_number_placement::merge_text_line_runs(
                            &mut number_skyline,
                            &out.items[range.clone()],
                            out,
                            y,
                        );
                    }
                    crate::measure_number_placement::place_staff(
                        out,
                        numbers,
                        target,
                        y,
                        staff_mag,
                        &number_skyline,
                        &mut base,
                    );
                }
            }
            // Ottavas and pedals follow the hairpins of the whole system
            // (`SystemLayout::layoutSystemElements`, `systemlayout.cpp:1294`).
            let lines = crate::lines::place_system(out, &hairpin_page, &base, staff_start);
            base.merge(skyline_from_items(&out.items[lines], out, y, spec, true));
        }
        let Some(&(measure, index)) = entry else {
            continue;
        };
        let atom = &atoms[system.first + measure];
        let measure_x = measure_xs[measure];
        let event_offset = event_offsets[measure];
        let direction = &atom.directions[index];
        let mut below = direction.placement == Placement::Below;
        // MuseScore 4.7.4 `dom/dynamic.cpp` placement(): vocal staves
        // force dynamics above when `dynamicsHairpinsAboveForVocalStaves`
        // is set (instrument id/group "voice").
        if matches!(direction.kind, DirectionKind::Dynamic { .. })
            && spec.dynamics_above_vocal_staves
            && part < 64
            && (spec.vocal_parts_mask & (1u64 << part)) != 0
        {
            below = false;
        }
        let start = out.items.len();
        out.set_measure(atom.ordinal, part);
        out.set_note(None);
        // Baseline a tempo run was drawn at, kept for the mmrest bookkeeping
        // below (it is only set by the Tempo arm).
        let mut drawn_baseline: Option<i32> = None;
        // A figured bass takes room by its line boxes, not by its ink.
        let mut boxes: Vec<(i32, i32, i32, i32)> = Vec::new();
        let segment_x = match direction.time {
            Some(anchor) => crate::timetick::shared_x(&grids[measure], &anchor, measure_x),
            None => shared_segment_x(direction.x, direction.segment, &grids[measure], measure_x),
        };
        let x = if matches!(direction.kind, DirectionKind::RehearsalMark { .. }) {
            crate::rehearsal_mark::anchor_x(
                atom,
                direction,
                events,
                event_offset,
                measure_x,
                measure == 0,
                &HeaderStyle::from_page(spec),
            )
            .unwrap_or(segment_x)
        } else {
            segment_x
        };
        match &direction.kind {
            DirectionKind::Dynamic {
                glyph: glyph_opt,
                markup,
                subtype,
            } => {
                let style_y = if below {
                    spec.dynamics_pos_below
                } else {
                    spec.dynamics_pos_above
                };
                let offset = DirectionOffset::resolve(direction.offset, style_y);
                let origin_y = offset.baseline(y, STAFF_HEIGHT, below);
                if let Some(markup) = markup.as_deref() {
                    if !crate::dynamic_text::place_dynamic(
                        out,
                        markup,
                        subtype.as_deref(),
                        x + offset.dx(staff_mag),
                        origin_y,
                        spec,
                        staff_mag,
                    ) {
                        continue;
                    }
                } else {
                    let Some(name) = glyph_opt.as_deref() else {
                        continue;
                    };
                    let (Some(index), Some(outline)) = (glyph_index(name), glyph(name)) else {
                        continue;
                    };
                    // MuseScore 4.7.4: SMuFL dynamic glyph mag = `dynamicsSize`
                    // (`styledef.cpp` Sid::dynamicsSize, default 1.0, "percentage
                    // of the standard size"), scaled by staff magnitude
                    // (`dom/dynamic.cpp` uses `magS()`). A missing value means the
                    // default (1.0), never the 10pt text-em formula: that formula
                    // gave ~516 (half the natural SMuFL size) because a dynamic is
                    // a music glyph, not text sized by `dynamicsFontSize` (which is
                    // obsolete since 4.1, `styledef.cpp:1113-1115`).
                    let size = spec.dynamics_size.unwrap_or(1.0);
                    // Natural glyph magnitude: `scale_staff_range` applies the
                    // staff magnitude once, and `staff_x` reduces the offset
                    // once, as for StaffText and custom dynamics.
                    let mag = ((size * 1024.0) as i32).max(1);
                    // Use the SMuFL optical centre when the font declares one
                    // (`dynamicslayout.cpp:87-96`).
                    let optical = anchor(outline, "opticalCenter")
                        .map(|(x, _)| units_to_fixed(x) * mag / 1024)
                        .unwrap_or_else(|| {
                            units_to_fixed(outline.bbox[0] + outline.bbox[2]) * mag / 2048
                        });
                    out.push(DisplayItem::glyph_mag(
                        ItemKind::Dynamic,
                        index,
                        staff_x(x, x + head_centre - optical, staff_mag) + offset.dx(staff_mag),
                        origin_y,
                        mag,
                    ));
                }
            }
            DirectionKind::Breath { glyph: name } =>
            // Port of `TLayout::layoutBreath` (`tlayout.cpp:1475-1503`):
            // a caesura is centred on its half symbol height, a comma
            // sits half a staff space above (or below) the staff, and
            // `posX = -bbox.right()` puts the symbol's right edge on the
            // breath segment.
            {
                let (Some(index), Some(outline)) = (glyph_index(name), glyph(name)) else {
                    continue;
                };
                let height = units_to_fixed(outline.bbox[3] - outline.bbox[1]);
                let caesura = name.starts_with("caesura");
                let offset = DirectionOffset::resolve(direction.offset, 0);
                let origin_y = if caesura {
                    offset.baseline(y, STAFF_HEIGHT, below) + height / 2
                } else if below {
                    offset.baseline(y, STAFF_HEIGHT, true) + SP / 2 + height
                } else {
                    offset.baseline(y, STAFF_HEIGHT, false) - SP / 2
                };
                out.push(DisplayItem::glyph_mag(
                    ItemKind::Breath,
                    index,
                    staff_x(x, x - units_to_fixed(outline.bbox[2]), staff_mag)
                        + offset.dx(staff_mag),
                    origin_y,
                    1024,
                ));
            }
            DirectionKind::Fermata {
                glyph: name,
                anchor,
            } => {
                // // Port of `TLayout::layoutFermata` (`tlayout.cpp:1890-
                // 1950`): the symbol is centred on the chord or rest and
                // sits half a spatium outside the staff
                // (`fermataPosAbove`/`fermataPosBelow`, -0.5/+0.5 sp,
                // `styledef.cpp:1954-1955`); autoplace then clears the
                // staff shape by `fermataMinDistance` (0.4 sp, `:1956`).
                let (Some(index), Some(outline)) = (glyph_index(name), glyph(name)) else {
                    continue;
                };
                let style_y = if below { SP / 2 } else { -SP / 2 };
                let offset = DirectionOffset::resolve(direction.offset, style_y);
                let centre = match anchor {
                    crate::atoms::FermataAnchor::Offset(dx) => x + staff_len(*dx, staff_mag),
                    crate::atoms::FermataAnchor::MeasureRest => {
                        let header = measure_header_end(
                            atom,
                            events,
                            event_offset,
                            measure_x,
                            &HeaderStyle::from_page(spec),
                        )
                        .max(measure_x);
                        (header + measure_x + grids[measure].end() - grids[measure].bar) / 2
                    }
                } + offset.dx(staff_mag);
                let half =
                    staff_len(units_to_fixed(outline.bbox[2] - outline.bbox[0]), staff_mag) / 2;
                let origin_y = offset.baseline(y, STAFF_HEIGHT, below);
                out.push(DisplayItem::glyph_mag(
                    ItemKind::Fermata,
                    index,
                    centre - half,
                    origin_y,
                    staff_mag,
                ));
            }
            DirectionKind::FiguredBass(fb, tick) => {
                // Unlike a text, a figured bass has no styled offset
                // (`FiguredBass::getPropertyStyle`, `figuredbass.cpp:692`):
                // the file value adds to its position, before autoplace.
                let offset = DirectionOffset::resolve(direction.offset, 0);
                let x = x + offset.dx(staff_mag);
                let (shape, top) = crate::figured_bass::place_text(
                    out,
                    &figured,
                    fb,
                    measure,
                    *tick,
                    x,
                    y + offset.dy,
                    below,
                    staff_mag,
                    spec,
                );
                boxes = shape;
                placed_figures.push(crate::figured_bass::Placed {
                    measure,
                    direction: index,
                    x,
                    top,
                });
            }
            DirectionKind::StaffText {
                text,
                style,
                italic,
                ..
            } => {
                // `staffTextAlign` is LEFT/BASELINE (`styledef.cpp:1316-1319`). A
                // legacy file also carries the older staff-text position
                // (`staffPosAbove`).
                let offset = DirectionOffset::resolve(
                    direction.offset,
                    crate::instrument_change::staff_text_style_y(spec, *style, below),
                );
                let baseline = offset.baseline(y, STAFF_HEIGHT, below);
                if text.is_empty() {
                    continue;
                }
                crate::instrument_change::place_text(
                    out,
                    ItemKind::StaffText,
                    text,
                    x + offset.dx(staff_mag),
                    baseline,
                    crate::rich_text::BaseStyle {
                        size_pt: style.font_size(spec),
                        bold: false,
                        italic: *italic,
                        underline: false,
                        strike: false,
                    },
                    spec,
                    staff_mag,
                );
            }
            DirectionKind::InstrumentChange { text, size_pt } => {
                // `TLayout::layoutInstrumentChange` (`tlayout.cpp:3295-3310`)
                // lays out a segment `TextBase`; the instrument-change style
                // is left/baseline, bold Edwin (`styledef.cpp:1613-1631`).
                // `TextBase::offsetSid` has no `INSTRUMENT_CHANGE` case
                // (`textbase.cpp:2820-2854`), so `Pid::OFFSET` resolves to
                // `instrumentChangeOffset` (0,0; `textstyle.cpp:1212`) and the
                // text starts on the staff top or bottom; autoplace then
                // clears the staff by `instrumentChangeMinDistance` 0.5 sp
                // (`autoplace.cpp:39-124`, `styledef.cpp:1624`).
                let offset = DirectionOffset::resolve(
                    direction.offset,
                    crate::instrument_change::instrument_change_style_y(),
                );
                let baseline = offset.baseline(y, STAFF_HEIGHT, below);
                crate::instrument_change::place_text(
                    out,
                    ItemKind::InstrumentChange,
                    text,
                    x + offset.dx(staff_mag),
                    baseline,
                    crate::rich_text::BaseStyle {
                        size_pt: *size_pt,
                        bold: true,
                        italic: false,
                        underline: false,
                        strike: false,
                    },
                    spec,
                    staff_mag,
                );
            }
            DirectionKind::RehearsalMark { text, frame } => {
                // `rehearsalMarkAlign` is HCENTER/BASELINE and
                // `rehearsalMarkFontStyle` is BOLD
                // (`styledef.cpp:1366,1368`, `tlayout.cpp:4436`).
                let style_y = if below {
                    REHEARSAL_MARK_POS_BELOW
                } else {
                    REHEARSAL_MARK_POS_ABOVE
                };
                let offset = DirectionOffset::resolve(direction.offset, style_y);
                let baseline = offset.baseline(y, STAFF_HEIGHT, below);
                // A mark wider than the space left of the page edge is clipped
                // by MuseScore; on a narrow screen a label like "Strophe 2"
                // (about 16 sp) centred on a late segment passes the right
                // margin. Like the long StaffText above, keep it readable
                // inside the printable area by shifting the centred run left.
                // The advance width bounds the glyph ink on the right.
                let half = text_run_width(text, rehearsal_em, true, false).max(0) / 2;
                let left = spec.margin_left;
                let right = spec.margin_left + spec.printable_width;
                let mut mark_x = x + offset.dx(staff_mag);
                if mark_x + half > right {
                    mark_x = right - half;
                }
                if mark_x - half < left {
                    mark_x = left + half;
                }
                place_text_baseline(
                    out,
                    ItemKind::RehearsalMark,
                    text,
                    mark_x,
                    baseline,
                    rehearsal_em,
                    rehearsal_bold,
                    false,
                    1,
                    staff_mag,
                );
                // `TextBase::layoutFrame` (`textbase.cpp:1837-1869`):
                // frame = ink bbox grown by padding + half the pen width;
                // a square frame is widened to height if needed. `tdraw.cpp:
                // 1702-1725` strokes that rectangle with `frameWidth` and
                // no brush. Four thin rects keep the existing SVG/raster
                // backends (which only fill rects) faithful to the pen.
                // The frame stays proportional to the text: its style padding
                // and pen were designed for the 14 pt mark style, so they are
                // scaled with the em actually drawn. `text_em` without a
                // text-size multiplier gives that reference at the page's
                // spatium; the mark em already carries « Taille du texte ».
                let frame_ref_em =
                    text_em(spec.rehearsal_mark_font_size, spec.spatium_mm, true, 1.0);
                let frame_part = |value: i32| {
                    if frame_ref_em > 0 {
                        (f64::from(value) * f64::from(rehearsal_em) / f64::from(frame_ref_em))
                            .round() as i32
                    } else {
                        value
                    }
                };
                let frame_width = frame_part(spec.rehearsal_mark_frame_width);
                let pad = frame_part(spec.rehearsal_mark_frame_padding);
                let frame_round = if *frame == RehearsalFrame::Circle {
                    0
                } else {
                    frame_part(spec.rehearsal_mark_frame_round)
                };
                let ink = bbox_of_items(&out.items[start..], out);
                let right = crate::rehearsal_mark::draw_frame(
                    out,
                    *frame,
                    ink,
                    pad,
                    frame_width,
                    frame_round,
                );
                last_mark = right.map(|x1| (direction.measure, direction.segment, x1, baseline));
                // Deliberate departure from MuseScore for e-reader
                // readability: a tempo anchored on a multi-measure rest can
                // overflow the compressed rest and run under this mark.
                // MuseScore autoplaces the mark above it; when the mark fits
                // beside the tempo's ink, slide it right instead so both stay
                // on one line. Done before the autoplace below, which then
                // sees a clear shape.
                if let Some((
                    tempo_measure,
                    tempo_x0,
                    tempo_y0,
                    tempo_x1,
                    tempo_y1,
                    tempo_baseline,
                )) = mmrest_tempo
                {
                    if let Some((x0, y0, x1, y1)) = bbox_of_items(&out.items[start..], out) {
                        let right = spec.margin_left + spec.printable_width;
                        // The tempo must not come from a later measure than
                        // the mark, and the two inks must really overlap: a
                        // mark shifted left by a negative offset can start
                        // left of the tempo and still run under it, so the
                        // left edges are not ordered.
                        if tempo_measure <= direction.measure
                            && x0 < tempo_x1
                            && tempo_x0 < x1
                            && y0 < tempo_y1
                            && tempo_y0 < y1
                        {
                            // The mark's user offset is already part of its
                            // ink; aim that final ink just after the tempo.
                            let wanted = tempo_x1 + spec.rehearsal_mark_min_distance - x0;
                            if wanted > 0 && x1 + wanted <= right {
                                // Same line as the tempo, not a staircase.
                                let down = tempo_baseline - baseline;
                                for item in &mut out.items[start..] {
                                    item.translate(wanted, down);
                                }
                                if let Some((_, _, ref mut mark_right, ref mut mark_baseline)) =
                                    last_mark
                                {
                                    *mark_right += wanted;
                                    *mark_baseline += down;
                                }
                            }
                        }
                    }
                }
            }
            DirectionKind::Harmony { text, .. } => {
                // AlignH::LEFT/BASELINE, like `staffTextAlign`; the
                // chord-symbol style uses its own 12 pt size and position.
                let style_y = if below {
                    HARMONY_POS_BELOW
                } else {
                    HARMONY_POS_ABOVE
                };
                let offset = DirectionOffset::resolve(direction.offset, style_y);
                place_text_baseline(
                    out,
                    ItemKind::Harmony,
                    text,
                    x + offset.dx(staff_mag),
                    offset.baseline(y, STAFF_HEIGHT, below),
                    harmony_em,
                    false,
                    false,
                    0,
                    staff_mag,
                );
            }
            DirectionKind::FretDiagram { diagram, text } => {
                // `TLayout::layoutFretDiagram` uses the first note or rest of
                // the segment (`pSeg->firstElementOfSegment`, `tlayout.cpp:
                // 2492-2513`), which is the grace chord when one is written.
                let first = events[event_offset..event_offset + atom.events.len()]
                    .iter()
                    .find(|(_, event)| event.segment == direction.segment)
                    .map(|(_, event)| *event);
                let head_width = first.map_or_else(
                    || crate::atoms::glyph_width("noteheadBlack"),
                    crate::atoms::placement_head_width,
                );
                crate::fret_diagram::draw(
                    out, diagram, text, x, y, head_width, spec, staff_mag, harmony_em,
                );
            }
            DirectionKind::Tempo { text } => {
                // `tempoAlign` is LEFT/BASELINE and `tempoFontStyle` is
                // BOLD (`styledef.cpp:1146,1152`).
                let style_y = if below {
                    TEMPO_POS_BELOW
                } else {
                    TEMPO_POS_ABOVE
                };
                let offset = DirectionOffset::resolve(direction.offset, style_y);
                let baseline = offset.baseline(y, STAFF_HEIGHT, below);
                let mut pen = x;
                // `TLayout::layoutTempoText` (`tlayout.cpp:5565-5576`): a tempo
                // on the first chord/rest of a measure moves over the measure's
                // time signature (a preceding TimeSig segment).
                let at_measure_start = atom.events.iter().any(|event| {
                    event.segment == direction.segment
                        && event.tick == 0
                        && matches!(
                            event.kind,
                            AtomKind::Chord | AtomKind::Rest { .. } | AtomKind::MeasureRepeat
                        )
                });
                if at_measure_start {
                    if let Some(time_sig) = atom.events.iter().rev().find(|event| {
                        event.segment < direction.segment
                            && matches!(event.kind, AtomKind::TimeSig { .. })
                    }) {
                        pen = shared_segment_x(
                            time_sig.x,
                            time_sig.segment,
                            &grids[measure],
                            measure_x,
                        );
                    }
                }
                // Beside a rehearsal mark of the SAME segment:
                // `TLayout::layoutTempoText` (`tlayout.cpp:5580-5598`)
                // moves the tempo to the right of the mark's box (with
                // half a spatium of padding) when
                // `TEMPO_ALIGN_RIGHT_OF_REHEARSAL_MARK` is set, which
                // `TempoText::propertyDefault` makes true
                // (`tempotext.cpp`). It never looks at another segment:
                // a mark of a later measure is autoplaced after the
                // tempo (`systemlayout.cpp:1361-1363`) and therefore
                // stacks above it.
                if !below {
                    let width = tempo_run_width(
                        text,
                        tempo_em,
                        tempo_symbol_em,
                        staff_mag,
                        spec.tempo_symbol_text_font,
                    );
                    let beside = last_mark
                        .filter(|&(measure, segment, _, _)| {
                            measure == direction.measure && segment == direction.segment
                        })
                        .map(|(_, _, right, mark_baseline)| (right, mark_baseline));
                    if let Some((right, _)) = beside {
                        // Half a spatium of padding, as in the 4.7.4 reference:
                        // `ldata->setPosX(max(curX, rightEdge + padding))`, the
                        // tempo's own offset then still shifts it (`tlayout.cpp:
                        // 5591-5595`).
                        let start = pen.max(right + spec.rehearsal_mark_min_distance);
                        if start + width <= spec.margin_left + spec.printable_width {
                            pen = start;
                        }
                    }
                }
                pen += offset.dx(staff_mag);
                for (symbol, text) in tempo_parts(text, spec.tempo_symbol_text_font) {
                    if let Some(name) = symbol {
                        if let (Some(index), Some(outline)) = (glyph_index(name), glyph(name)) {
                            let mag = (tempo_symbol_em / 4).max(1);
                            out.push(DisplayItem::glyph_mag(
                                ItemKind::Tempo,
                                index,
                                pen,
                                baseline,
                                mag,
                            ));
                            pen += staff_len(
                                units_to_fixed(outline.bbox[2] - outline.bbox[0]) * mag / 1024,
                                staff_mag,
                            );
                            continue;
                        }
                    }
                    if !text.is_empty() {
                        place_text_baseline(
                            out,
                            ItemKind::Tempo,
                            &text,
                            pen,
                            baseline,
                            tempo_em,
                            tempo_bold,
                            false,
                            0,
                            staff_mag,
                        );
                        pen += staff_len(text_run_width(&text, tempo_em, true, false), staff_mag);
                    }
                }
                drawn_baseline = Some(baseline);
            }
        }
        // `TLayout::layoutExpression`: beside the dynamic of its segment.
        let mut snapped_to = None;
        if let DirectionKind::StaffText {
            style: FreeTextStyle::Expression,
            snap_to_dynamics,
            ..
        } = direction.kind
        {
            let dynamic = attached
                .iter()
                .position(|a| a.dynamic && a.at == (atom.ordinal, direction.segment));
            if let Some(index) = dynamic.filter(|&i| attached[i].below == below) {
                // Both runs already include their user offsets; the expression
                // snaps so its left ink meets the dynamic's right ink, as
                // `layoutExpression` does from `dynamic->pos()` / `item->pos()`.
                crate::snapping::place_beside(
                    out,
                    start,
                    &attached[index],
                    spec.dynamics_size.unwrap_or(1.0),
                    spec.expression_font_size,
                    0,
                    staff_mag,
                );
                // `TLayout::layoutExpression` (`tlayout.cpp:1883-1884`):
                // `if (item->snapToDynamics()) connectItemSnappedBefore`.
                if snap_to_dynamics {
                    snapped_to = Some(index);
                }
            }
        }
        let is_dynamic = matches!(direction.kind, DirectionKind::Dynamic { .. });
        let mut moved = 0;
        if !matches!(&direction.kind, DirectionKind::Harmony { grid: true, .. }) {
            // A LilyPond `ChordNames` line keeps one baseline for every
            // symbol: autoplacing each label against the previous one
            // stacked "Am" above "Am" above "Am" in Encantada.
            if let DirectionKind::FiguredBass(..) = direction.kind {
                moved = autoplace_dy(
                    boxes.iter().copied(),
                    y,
                    below,
                    &figured_bass_base,
                    spec.min_vertical_distance,
                    0,
                );
                for item in &mut out.items[start..] {
                    item.translate_y(moved);
                }
            } else {
                let autoplace_base = if is_dynamic { &dynamic_base } else { &base };
                moved = autoplace_direction_run(out, start, y, below, autoplace_base, spec);
            }
        }
        if matches!(&direction.kind, DirectionKind::RehearsalMark { .. }) {
            if let Some((_, _, _, ref mut baseline)) = last_mark {
                *baseline += moved;
            }
        }
        if let DirectionKind::FiguredBass(..) = direction.kind {
            for b in &mut boxes {
                *b = (b.0, b.1 + moved, b.2, b.3 + moved);
            }
            if let Some(placed) = placed_figures.last_mut() {
                placed.top += moved;
            }
        }
        if matches!(&direction.kind, DirectionKind::Tempo { .. }) && atom.mm_rest_count > 1 {
            if let (Some(baseline), Some((x0, y0, x1, y1))) =
                (drawn_baseline, bbox_of_items(&out.items[start..], out))
            {
                mmrest_tempo = Some((direction.measure, x0, y0, x1, y1, baseline + moved));
            }
        }
        // The centred placement of a rehearsal mark only knows its advance
        // width, and both the frame (padding + pen) and the user offset above
        // extend the drawn shape past it. Clamp the real ink, frame included,
        // to the printable area; the left margin is applied last so a mark
        // wider than the page keeps its start readable.
        if matches!(&direction.kind, DirectionKind::RehearsalMark { .. }) {
            if let Some((x0, _, x1, _)) = bbox_of_items(&out.items[start..], out) {
                let left = spec.margin_left;
                let right = spec.margin_left + spec.printable_width;
                let mut dx = 0;
                if x1 > right {
                    dx = right - x1;
                }
                if x0 + dx < left {
                    dx = left - x0;
                }
                if dx != 0 {
                    for item in &mut out.items[start..] {
                        item.translate(dx, 0);
                    }
                    if let Some((_, _, ref mut mark_right, _)) = last_mark {
                        *mark_right += dx;
                    }
                }
            }
        }
        let shape = if let DirectionKind::FiguredBass(..) = direction.kind {
            let mut shape = Skyline::new();
            for &(x0, y0, x1, y1) in &boxes {
                shape.add(x0, y0 - y, x1, y1 - y, STAFF_HEIGHT, 0);
            }
            shape
        } else {
            skyline_from_items(&out.items[start..], out, y, spec, true)
        };
        let dynamic = is_dynamic;
        let expression = matches!(
            direction.kind,
            DirectionKind::StaffText {
                style: FreeTextStyle::Expression,
                ..
            }
        );
        if dynamic || expression {
            let centre = crate::snapping::optical_centre(
                &out.items[start..],
                dynamic,
                spec.dynamics_size.unwrap_or(1.0),
                text_font_em(spec, spec.expression_font_size, true),
            );
            let Some(centre) = centre else {
                continue;
            };
            let forte = match &direction.kind {
                DirectionKind::Dynamic { glyph, markup, .. } => match glyph {
                    Some(glyph) => matches!(
                        *glyph,
                        "dynamicForte"
                            | "dynamicMF"
                            | "dynamicFF"
                            | "dynamicFFF"
                            | "dynamicFFFF"
                            | "dynamicFFFFF"
                            | "dynamicFFFFFF"
                            | "dynamicSforzando1"
                            | "dynamicRinforzando"
                    ),
                    None => markup
                        .as_deref()
                        .is_some_and(|markup| markup.ends_with("<sym>dynamicForte</sym>")),
                },
                _ => false,
            };
            attached.push(crate::hairpins::Attached {
                at: (atom.ordinal, direction.segment),
                below,
                dynamic,
                items: start..out.items.len(),
                centre,
                forte,
                snapped_to,
                manual: crate::centering::is_moved_by_hand(direction.offset, dynamic, below),
            });
        } else {
            hairpin_base.merge(shape.clone());
        }
        if !dynamic {
            dynamic_base.merge(shape.clone());
        }
        if !matches!(direction.kind, DirectionKind::FiguredBass(..)) {
            figured_bass_base.merge(shape.clone());
        }
        base.merge(shape);
    }
    snapped_nodes
}

/// Builds the display list and skylines of one page range. The range may
/// repeat a system from the previous page: it is redrawn from the top margin
/// at the y recorded in `range.ys`.
pub fn build_page_with_skylines(
    atoms: &[Vec<MeasureAtom>],
    spec: &PageSpec,
    systems: &[crate::breaking::SystemPlan],
    staffs: &[crate::staffs::StaffInfo],
    credits: &[Credit],
    range: &crate::breaking::PageRange,
) -> (DisplayList, Vec<Vec<Skyline>>) {
    let page = range.page;
    let mut out = DisplayList::new(page);
    let drawn = systems
        .get(range.first..range.first + range.count)
        .unwrap_or(&[]);
    let mut skylines = vec![vec![Skyline::new(); staffs.len().max(1)]; drawn.len()];
    place_credits(&mut out, credits, spec, page);
    crate::vertical_frames::draw(&mut out, spec, page);
    let (staff_y, _) = crate::staffs::system_geometry(staffs, spec);
    let lyrics_em = lyric_em(spec);
    // Glissandos are drawn once every system they cross is laid out.
    let mut glissandos = Vec::new();
    for (system_index, system) in drawn.iter().enumerate() {
        let sy = range.ys.get(system_index).copied().unwrap_or(system.y);
        // Visibility is decided once per system in `breaking`: MuseScore's
        // `visibleStaves` (`systemlayout.cpp:2472-2483`) is the only list of
        // staves that take part in spacing, skylines and drawing. The plan's
        // offsets are already indexed by that list, so no second style-only
        // offset pass is needed here.
        let visible = &system.visible_staves;
        let staff_offsets_local = &system.staff_offsets;
        let mut floors: Vec<(usize, i32)> = Vec::new();
        // Brackets, braces and instrument names read `system.y`: a repeated
        // system must place them at its new top-of-page position too.
        let decor_system = if sy != system.y {
            let mut plan = system.clone();
            plan.y = sy;
            Some(plan)
        } else {
            None
        };
        let system_for_decor = decor_system.as_ref().unwrap_or(system);
        // Source identity of every item pushed from now on: the system index
        // is the one used by `data-system` in the SVG backend.
        out.set_system(system_index);
        let grids = shared_measures(atoms, system);
        // Items emitted before the first staff (measure number, brackets,
        // instrument names, initial bar line) belong to that staff's skyline.
        let system_start = out.items.len();
        // Ink drawn from one staff's atoms that belongs to another skyline.
        let mut moved = Vec::new();
        let mut staff_starts = Vec::new();
        let mut staff_nodes = Vec::new();
        // // Port of `SystemLayout::layoutSystem` (`systemlayout.cpp:2082-2127`):
        // the system's left margin reserves the instrument name and bracket
        // widths; a first system (`ctx.state().firstSystem()`, `:169, :398`:
        // start of the score or of a section) also honours
        // `firstSystemIndentationValue` (`:2115-2118`).
        let system_measure = atoms
            .first()
            .and_then(|staff| staff.get(system.first))
            .map_or(system.first, |atom| atom.ordinal);
        let indent =
            crate::decor::system_left_indent_at(spec, staffs, system.first_system, system_measure);
        let left = spec.margin_left + indent;
        // Instrument names may be wider than a very narrow page.
        let staff_width = (spec.printable_width - indent).max(0);
        // A leading horizontal frame pushes the staves, brackets and initial
        // bar line right (`setBracketsXPosition(measure->x())`,
        // `systemlayout.cpp:420-442`); instrument names stay.
        let music_left = left + grids.first().map_or(0, |grid| grid.lead);
        let system_measure_xs: Vec<i32> = {
            let mut xs = Vec::with_capacity(system.count);
            let mut x = left;
            for grid in grids.iter().take(system.count) {
                x += grid.lead;
                xs.push(x);
                x += grid.end();
            }
            xs
        };
        // The start-repeat bar line follows the widest header of the system:
        // `HorizontalSpacing::minHorizontalDistance` (`horizontalspacing.cpp:
        // 1348-1362`) uses `f->minRight()`, the largest shape of every staff,
        // so all staves draw their dots at that common left edge. This one
        // value is also the open-end anchor of `open_ends`.
        let start_repeat_style = crate::start_repeat::StartRepeatStyle::from_page(spec);
        let common_start_repeat = if visible.iter().any(|&staff_index| {
            atoms
                .get(staff_index)
                .and_then(|all| all.get(system.first))
                .is_some_and(|atom| atom.start_bar.0 == 4)
        }) {
            let mut header_end = 0;
            let mut time_sig = false;
            for &staff_index in visible {
                if let Some(atom) = atoms.get(staff_index).and_then(|all| all.get(system.first)) {
                    let (end, is_time) =
                        crate::start_repeat::header_end(atom, &HeaderStyle::from_page(spec));
                    header_end = header_end.max(end);
                    time_sig |= is_time;
                }
            }
            Some(crate::start_repeat::start_repeat_x(
                music_left + header_end,
                time_sig,
                start_repeat_style,
            ))
        } else {
            None
        };
        let open_ends = crate::open_ends::for_system(
            &crate::open_ends::Context {
                atoms,
                visible,
                system,
                grids: &grids,
                measure_xs: &system_measure_xs,
                start_repeat_left: common_start_repeat,
            },
            spec,
        );
        // // Port of `Measure::showMeasureNumber` (`measure.cpp:556-625`)
        // and `MeasureNumberLayout` (`measurelayout.cpp:1323-1353`,
        // `measurenumberlayout.cpp:33-118`): style rules select every shown
        // measure of the system; each staff's numbers are placed during its
        // own pass, after its text lines (`systemlayout.cpp:1278-1287`).
        let measure_numbers = crate::measure_number::MeasureNumberLayout {
            atoms: &atoms[0],
            system,
            grids: &grids,
            spec,
            staffs,
            visible,
            left,
            system_index,
            start_repeat_left: common_start_repeat,
        };
        // Decor is defined on the score's staves, not on this system's
        // visible subset: a bracket or spanning bar line whose carrier staff
        // is condensed still belongs to the group of the remaining staves.
        let groups = crate::decor::barline_groups(staffs);
        crate::decor::place_brackets(&mut out, staffs, visible, system_for_decor, music_left);
        // `longNames` (`systemlayout.cpp:133`) is `firstSystem() ?
        // startWithLongNames() : subsSysLongName`; our model takes the
        // `LayoutBreak` defaults `startWithLongNames = true` and
        // `firstSystemIndentation = true` (`layoutbreak.cpp:207-212`)
        // because it does not keep the per-break flags.
        crate::decor::place_instrument_names_at(
            &mut out,
            spec,
            staffs,
            visible,
            system_for_decor,
            left,
            system.first_system,
            system_measure,
        );
        crate::decor::place_initial_barline(
            &mut out,
            staffs,
            visible,
            system_for_decor,
            music_left,
        );
        crate::frames::place_restart_decor(
            &mut out,
            atoms,
            system,
            staffs,
            visible,
            system_for_decor,
            &grids,
            left,
        );
        let mut start_repeat_x = alloc::vec![None; visible.len()];
        // // Port of `SystemLayout::layoutSystem` (`systemlayout.cpp:2477-2582`):
        // each visible staff of the system is laid out in turn, with its own
        // clef/key/time and its own events at the shared segment x positions.
        for (position, &staff_index) in visible.iter().enumerate() {
            let placed = crate::cross_staff::place_offsets(
                &atoms[staff_index],
                staffs,
                staff_index,
                position,
                visible,
                staff_offsets_local,
                system,
            );
            let staff_atoms: &[MeasureAtom] = placed.as_deref().unwrap_or(&atoms[staff_index]);
            let span = groups
                .iter()
                .find(|&&(first, last)| position >= first && position <= last);
            let (bar_height, draw_bar_strokes) = match span {
                Some(&(first, last)) => {
                    let top = staff_offsets_local.get(first).copied().unwrap_or(0);
                    let bottom = staff_offsets_local.get(last).copied().unwrap_or(0)
                        + visible
                            .get(last)
                            .and_then(|&index| staffs.get(index))
                            .map_or(STAFF_HEIGHT, StaffInfo::height);
                    (bottom - top, position == first)
                }
                None => (
                    staffs
                        .get(staff_index)
                        .map_or(STAFF_HEIGHT, StaffInfo::height),
                    true,
                ),
            };
            let multi_staff = span.is_some_and(|&(first, last)| last > first);
            let y = sy
                + staff_offsets_local
                    .get(position)
                    .copied()
                    .or_else(|| staff_y.get(staff_index).copied())
                    .unwrap_or(0);
            let staff_start = out.items.len();
            let info = staffs.get(staff_index);
            let lines = info.map_or(5, |info| info.lines);
            let part = info.map_or(staff_index, |info| info.part);
            let mm_rest_number =
                mm_rest_number_placement(spec, staffs, visible, staff_offsets_local, sy, position);
            // Note ids and `data-staff` use the **model** staff index: the
            // visible-staff position is only an offset into `staff_offsets`.
            // With an excluded or condensed staff they differ, and the SVG
            // would otherwise carry an id that `convertWithTimeline` never
            // emits (`identity.rs::SourceRef::xml_id`).
            out.set_staff(
                system_index,
                info.map_or(staff_index, |info| info.index),
                part,
            );
            staff_starts.push(staff_start);
            // // Port of `SystemLayout`/`tdraw.cpp`: the staff lines end at the
            // system's last bar line. A short final system (below
            // `lastSystemFillLimit`, `systemlayout.cpp:459-489`) is not
            // stretched to the right margin.
            let mut end_x = left;
            for grid in &grids {
                end_x += grid.lead + grid.end();
            }
            let right = (end_x - left).clamp(0, staff_width);
            // // Port of `tdraw.cpp`'s staff-line drawing: five pixel-snapped
            // rectangles, thickness `staffLineWidth`. A zero-line carrier
            // keeps the horizontal grid but has no lines to draw.
            if lines > 0 {
                for line in 0..5 {
                    // No staff line under a horizontal frame.
                    for &(from, to) in &crate::frames::staff_runs(&grids, left, left + right) {
                        out.push(DisplayItem::rect(
                            ItemKind::StaffLine,
                            from,
                            y + line * SP - spec.strokes.staff_line_width / 2,
                            to - from,
                            spec.strokes.staff_line_width,
                        ));
                    }
                }
            }
            let events = system_events(staff_atoms, system, left, &grids);
            if staff_atoms[system.first].start_bar.0 == 4 {
                start_repeat_x[position] = common_start_repeat.or_else(|| {
                    Some(
                        measure_header_end(
                            &staff_atoms[system.first],
                            &events,
                            0,
                            music_left,
                            &HeaderStyle::from_page(spec),
                        )
                        .max(music_left),
                    )
                });
            }
            let staff_mag = staffs.get(staff_index).map_or(1024, |staff| staff.mag);
            let plan = plan_beams(&events, y, staff_mag, spec.syllabic_beams, spec.strokes);
            // Only two staves adjacent on the page constrain each other.
            for floor in &plan.floors {
                let index = |offset: i8| staff_index.checked_add_signed(offset.into());
                if let Some(upper) = visible.windows(2).position(|pair| {
                    Some(pair[0]) == index(floor.upper) && Some(pair[1]) == index(floor.lower)
                }) {
                    floors.push((upper, floor.distance));
                }
            }
            // `RestLayout::computeVoiceOffset` (`restlayout.cpp:694-765`) is
            // decided per rest: a second voice elsewhere in the system does
            // not offset a rest whose own measure is monophonic.
            let mut offset_voices = crate::rests::plan_voice_offsets(&events);
            let merge_matching = staffs
                .get(staff_index)
                .is_some_and(|staff| staff.merge_matching_rests);
            let skip_rests = plan_rest_merges(&events, &mut offset_voices, merge_matching);
            let mut rest_offsets = plan_rest_offsets(
                &events,
                &offset_voices,
                &plan.stems,
                &skip_rests,
                spec.strokes,
                spec.dot_note_distance,
                spec.dot_dot_distance,
            );
            let beam_start = out.items.len();
            for item in &plan.items {
                out.push(*item);
            }
            for entry in &plan.moved {
                moved.push(entry.shifted(beam_start, position, staff_index, visible));
            }
            let mut x = left;
            let mut event_offset = 0;
            for (measure, atom) in staff_atoms[system.first..system.first + system.count]
                .iter()
                .enumerate()
            {
                out.set_measure(atom.ordinal, part);
                x += grids[measure].lead;
                // A start repeat after a frame has no preceding bar line to
                // merge with: draw it at the measure's left edge.
                if measure > 0 && grids[measure].lead > 0 && atom.start_bar.0 > 1 {
                    crate::barline_types::place_barline(
                        &mut out,
                        atom.start_bar,
                        x - THIN_BARLINE_WIDTH / 2
                            + crate::barline_width::width(atom.start_bar, &atom.bar_style),
                        y,
                        bar_height,
                        draw_bar_strokes,
                        atom.start_bar_span,
                        multi_staff,
                        &atom.bar_style,
                    );
                }
                if atom.mm_rest_count <= 1 && !atom.mm_rest_one {
                    crate::rests::plan_full_measure_rest(
                        &events,
                        event_offset..event_offset + atom.events.len(),
                        measure_header_end(
                            atom,
                            &events,
                            event_offset,
                            x,
                            &HeaderStyle::from_page(spec),
                        ),
                        x + grids[measure].end() - grids[measure].bar,
                        &offset_voices,
                        &plan.stems,
                        &skip_rests,
                        &mut rest_offsets,
                        spec.strokes,
                        spec.dot_note_distance,
                        spec.dot_dot_distance,
                    );
                }
                place_measure(
                    &mut out,
                    atom,
                    x,
                    y,
                    &events,
                    event_offset,
                    &plan,
                    bar_height,
                    draw_bar_strokes,
                    lines,
                    lyrics_em,
                    spec,
                    &grids[measure],
                    &offset_voices,
                    &rest_offsets,
                    &skip_rests,
                    staff_mag,
                    staff_atoms
                        .get(system.first + measure + 1)
                        .filter(|_| measure + 1 < system.count)
                        .filter(|next| next.frame_lead == 0)
                        .map_or(crate::atoms::BarCode(0), |next| next.start_bar),
                    staff_atoms
                        .get(system.first + measure + 1)
                        .filter(|_| measure + 1 < system.count)
                        .filter(|next| next.frame_lead == 0)
                        .map_or(crate::barline_types::BarSpan::FULL, |next| {
                            next.start_bar_span
                        }),
                    multi_staff,
                    mm_rest_number,
                );
                x += grids[measure].end();
                event_offset += atom.events.len();
            }
            // Moved chords are drawn after their staff's measures, on the
            // staff they are shown on.
            let moved_start = out.items.len();
            for (index, &(event_x, event)) in events.iter().enumerate() {
                let Some(chord) = event.chord.as_ref().filter(|_| event.dy != 0) else {
                    continue;
                };
                let start = out.items.len();
                out.set_measure(event.id.measure as usize, part);
                place_chord(
                    &mut out,
                    chord,
                    event_x,
                    y + event.dy,
                    plan.stems.get(index).copied().flatten(),
                    plan.beam_axes.get(index).copied().flatten(),
                    plan.beam_ends
                        .get(index)
                        .copied()
                        .flatten()
                        .is_none_or(|(first, _)| first),
                    staff_mag,
                    spec,
                );
                if let Some(cue) = &event.trill_cue {
                    crate::trill_cue_note::place(
                        &mut out,
                        cue,
                        event_x,
                        y + event.dy,
                        staff_mag,
                        spec.bracketed_accidental_padding,
                        spec.strokes,
                    );
                }
                moved.push(
                    crate::cross_staff::Moved {
                        items: 0..out.items.len() - start,
                        move_by: Some(event.staff_move),
                    }
                    .shifted(start, position, staff_index, visible),
                );
            }
            if out.items.len() > moved_start {
                out.set_measure(staff_atoms[system.first + system.count - 1].ordinal, part);
            }
            // Ties and slurs are chord-level items: they are placed after
            // every measure of the staff, on the same absolute grid as the
            // noteheads they join, and before the skylines so directions and
            // lyrics clear them. With articulations on the staff, ties come
            // first and slurs last (`SystemLayout::layoutSystemElements`,
            // `systemlayout.cpp:1225-1250`).
            let system_atoms = &staff_atoms[system.first..system.first + system.count];
            let signed = events
                .iter()
                .any(|(_, event)| !event.articulations.is_empty() || !event.ornaments.is_empty());
            let fingered = events.iter().any(|(_, event)| !event.fingerings.is_empty());
            let draw_curves = |out: &mut DisplayList, only, signs: &[_]| {
                crate::curves::place_system(
                    out,
                    system_atoms,
                    &events,
                    &plan.stems,
                    &plan.beam_ends,
                    y,
                    music_left,
                    open_ends.start,
                    open_ends.end,
                    part,
                    only,
                    signs,
                    staff_index,
                    i32::from(lines),
                    spec.strokes,
                )
            };
            // The bars of a tremolo, part of the chord shape too.
            crate::tremolos::place_system(
                &mut out,
                &events,
                &plan.stems,
                &plan.beam_ends,
                y,
                i32::from(lines),
                staff_mag,
                part,
                spec.strokes,
            );
            // Before the skylines: the arpeggio is part of its chord's shape.
            crate::arpeggios::place_system(
                &mut out,
                &events,
                &plan.stems,
                y,
                i32::from(lines),
                staff_mag,
                part,
                spec.bracketed_accidental_padding,
                spec.strokes,
            );
            // A chord line is a child of the chord and joins its shape
            // (`chordlayout.cpp:299-310`, `fillShape :3431`), hence the skyline.
            crate::chord_lines::place_system(
                &mut out,
                &events,
                &plan.stems,
                y,
                staff_mag,
                part,
                spec.bracketed_accidental_padding,
                spec.dot_note_distance,
                spec.dot_dot_distance,
                spec.spatium_mm,
                spec.strokes,
            );
            if signed || fingered {
                draw_curves(&mut out, Some(crate::curves::CurveKind::Tie), &[]);
                let context = crate::articulations::StaffContext {
                    atoms: system_atoms,
                    events: &events,
                    stems: &plan.stems,
                    beam_ends: &plan.beam_ends,
                    y,
                    lines: i32::from(lines),
                    mag: staff_mag,
                    part,
                    staff_start,
                    strokes: spec.strokes,
                };
                let signs = crate::articulations::place_system(&mut out, &context);
                if fingered {
                    let of_part = |staff: &&StaffInfo| staff.part == part;
                    let last_of_part = staffs.iter().filter(of_part).count() > 1
                        && staffs.iter().rfind(of_part).map(|staff| staff.index)
                            == Some(staff_index);
                    crate::fingerings::place_system(&mut out, &context, spec, last_of_part);
                }
                let slurs = draw_curves(&mut out, Some(crate::curves::CurveKind::Slur), &signs);
                crate::articulations::clear_slurs(&mut out, &signs, &slurs);
            } else {
                draw_curves(&mut out, None, &[]);
            }
            // Horizon at `SystemLayout::layoutSystemElements`
            // (`systemlayout.cpp:1221-1236`): the staff skyline after staff
            // lines, chords, beams, articulations, ties and fingerings, before
            // slurs (`processLines`, `:1242`) and tuplets (`layoutTuplets`).
            let mut tuplet_horizon = crate::tuplet_autoplace::horizon(
                &out,
                staff_start..out.items.len(),
                &moved,
                position,
                y,
                spec,
            );
            crate::tuplet::place_system(
                &mut out,
                &events,
                &plan.stems,
                y,
                lines,
                spec,
                part,
                staff_mag,
                &mut tuplet_horizon,
            );
            // // Port of `Segment::annotations()` / `DynamicsLayout`: a
            // direction is laid out against the notation's skyline, before
            // lyrics are placed: a dynamic below the staff then leaves the
            // space between the staff and the first lyric line, and the
            // lyrics move down through their own autoplace if they need it.
            // Even a system with no direction of its own may need the
            // `chordChanges` label carried over from the previous system.
            let mut base = skyline_from_items(
                &crate::cross_staff::own_items(&out.items, staff_start..out.items.len(), &moved),
                &out,
                y,
                spec,
                false,
            );
            crate::cross_staff::merge_moved(&mut base, &out, &moved, position, y, spec, false);
            // Staff ink without the system prefix, for text lines: MuseScore
            // lays them out before the measure numbers (`systemlayout.cpp:1278`).
            let ink_base = base.clone();
            // Items emitted before the first staff (brackets, instrument
            // names, initial bar line) join its skyline; measure numbers are
            // now placed on their own staff with it, after the text lines.
            if position == 0 {
                base.merge(skyline_from_items(
                    &out.items[system_start..staff_start],
                    &out,
                    y,
                    spec,
                    false,
                ));
            }
            let has_volta = position == 0
                && atoms[0][system.first..system.first + system.count]
                    .iter()
                    .any(|atom| !atom.voltas.is_empty());
            let number_target = crate::measure_number::target_for_staff(spec, visible, position)
                .map(|below| crate::measure_number_placement::StaffTarget { position, below });
            let nodes = place_directions(
                &mut out,
                staff_atoms,
                system,
                &events,
                &grids,
                left,
                open_ends,
                y,
                part,
                spec,
                &base,
                &ink_base,
                staff_mag,
                staff_start,
                if has_volta {
                    DirectionPhase::BeforeVolta
                } else {
                    DirectionPhase::All
                },
                number_target.map(|target| (&measure_numbers, target)),
            );
            staff_nodes.push(nodes);
            // // Port of `LyricsLayout::layout` (`lyricslayout.cpp:515-535`):
            // lyrics are attached after the notation and its annotations,
            // so the staff skyline used for autoplace contains both. One
            // offset per verse keeps its syllables on one baseline.
            let mut base = skyline_from_items(
                &crate::cross_staff::own_items(&out.items, staff_start..out.items.len(), &moved),
                &out,
                y,
                spec,
                false,
            );
            crate::cross_staff::merge_moved(&mut base, &out, &moved, position, y, spec, false);
            let below_offsets = lyric_verse_moves(&events, lyrics_em, y, &base, spec, false);
            let max_verse_above = events
                .iter()
                .flat_map(|(_, event)| event.lyrics.iter())
                .filter(|lyric| lyric.placement == Placement::Above)
                .map(|lyric| lyric.verse)
                .max()
                .unwrap_or(0);
            let above_offsets = lyric_verse_moves(&events, lyrics_em, y, &base, spec, true);
            // A stanza label is printed only where the source carries one,
            // on that line's first syllable: the model puts it on one lyric
            // only, so nothing is repeated on later systems or syllables.
            for (event_x, event) in &events {
                // `place_lyrics` adds `SP / 2` itself to centre the run under
                // the notehead; passing `event_x + SP / 2` here moved every
                // syllable half a space right of its segment (and of the
                // hyphen/ melisma lines planned from `event_x`).
                // A syllable is a note-level item: it carries the identity
                // of the chord/rest it is attached to. Lyrics are drawn after
                // every measure of the staff, so the measure must also be
                // reset from the syllable's own identity.
                out.set_measure(event.id.measure as usize, part);
                out.set_note(Some(event.id));
                place_lyrics(
                    &mut out,
                    &event.lyrics,
                    *event_x,
                    y,
                    lyrics_em,
                    spec,
                    &below_offsets,
                    &above_offsets,
                    max_verse_above,
                    staff_mag,
                );
                out.set_note(None);
                for lyric in &event.lyrics {
                    if lyric.text.is_empty() || lyric.stanza.is_none() {
                        continue;
                    }
                    place_stanza(
                        &mut out,
                        lyric,
                        *event_x,
                        y,
                        lyrics_em,
                        spec,
                        &below_offsets,
                        &above_offsets,
                        max_verse_above,
                        staff_mag,
                    );
                }
            }
            let open_lyrics = open_lyric_lines_before(staff_atoms, system.first);
            plan_lyric_lines(
                &mut out,
                &events,
                y,
                music_left,
                left + right,
                lyrics_em,
                spec,
                &below_offsets,
                &above_offsets,
                max_verse_above,
                part,
                staff_mag,
                &open_lyrics,
            );
            // Volta brackets (`SystemLayout::layoutVoltas`,
            // `systemlayout.cpp:952-983`, called at `:1328` before rehearsal
            // marks and tempo texts). `volta.rs` owns the geometry.
            if has_volta {
                let page = crate::volta::VoltaPage {
                    atoms: &staff_atoms[system.first..system.first + system.count],
                    grids: &grids,
                    measure_xs: &system_measure_xs,
                    y,
                    part,
                    staff_mag,
                    spec,
                    open: open_ends,
                };
                crate::volta::place_system(&mut out, &page, staff_start, Some(system_start));
            }
            // Rehearsal marks and tempo texts follow the volta brackets
            // (`SystemLayout::layoutSystemElements`, `systemlayout.cpp:1328-1338`):
            // they autoplace against a skyline that contains the voltas.
            // Repeating the main directions here would draw them twice, so
            // this pass only handles tempo and rehearsal marks.
            let has_late_directions = has_volta
                && staff_atoms[system.first..system.first + system.count]
                    .iter()
                    .any(|atom| {
                        atom.directions.iter().any(|direction| {
                            in_direction_phase(&direction.kind, DirectionPhase::AfterVolta)
                        })
                    });
            if has_late_directions {
                let mut late_base = skyline_from_items(
                    &crate::cross_staff::own_items(
                        &out.items,
                        staff_start..out.items.len(),
                        &moved,
                    ),
                    &out,
                    y,
                    spec,
                    true,
                );
                crate::cross_staff::merge_moved(
                    &mut late_base,
                    &out,
                    &moved,
                    position,
                    y,
                    spec,
                    true,
                );
                if position == 0 {
                    late_base.merge(skyline_from_items(
                        &out.items[system_start..staff_start],
                        &out,
                        y,
                        spec,
                        false,
                    ));
                }
                let late_nodes = place_directions(
                    &mut out,
                    staff_atoms,
                    system,
                    &events,
                    &grids,
                    left,
                    open_ends,
                    y,
                    part,
                    spec,
                    &late_base,
                    &ink_base,
                    staff_mag,
                    staff_start,
                    DirectionPhase::AfterVolta,
                    None,
                );
                if let Some(nodes) = staff_nodes.last_mut() {
                    nodes.extend(late_nodes);
                }
            }
            // // Port of `MarkerLayout`/`TLayout::layoutJump`: repeat marks
            // are system decorations drawn above the top staff, after the
            // notation and lyrics they must clear. Their shapes then enter
            // the staff skyline below.
            if position == 0
                && atoms[0][system.first..system.first + system.count]
                    .iter()
                    .any(|atom| !atom.repeat_marks.is_empty())
            {
                let base = skyline_from_items(&out.items[system_start..], &out, y, spec, true);
                let mut mark_x = left;
                for (measure, atom) in atoms[0][system.first..system.first + system.count]
                    .iter()
                    .enumerate()
                {
                    mark_x += grids[measure].lead;
                    if !atom.repeat_marks.is_empty() {
                        place_repeat_marks(
                            &mut out,
                            atom,
                            &grids[measure],
                            mark_x,
                            mark_x + grids[measure].end()
                                - atom.trailer.map_or(0, |trailer| trailer.width),
                            y,
                            part,
                            spec,
                            &base,
                            staff_mag,
                        );
                    }
                    mark_x += grids[measure].end();
                }
            }
            // // Port of `EngravingItem::mag()` (`engravingitem.cpp:2911-2918`)
            // and `Staff::staffMag` (`staff.cpp:991-1004`): one staff's
            // spatium is the score spatium times its mag. Scale its ink
            // around its own top line after all items are emitted, so the
            // shared segment grid and every other staff stay untouched.
            out.scale_staff_range(
                staff_start,
                out.items.len(),
                y,
                staffs.get(staff_index).map_or(1024, |staff| staff.mag),
            );
            crate::glissandos::collect(
                &out,
                &crate::glissandos::StaffLines {
                    atoms: &staff_atoms[system.first..system.first + system.count],
                    events: &events,
                    items: staff_start..out.items.len(),
                    staff: info.map_or(staff_index, |info| info.index),
                    part,
                    system: system_index,
                    y,
                    mag: staff_mag,
                    open_end: open_ends.end,
                    continuation: open_ends.start,
                    strokes: spec.strokes,
                },
                &mut glissandos,
            );
            // `plan_lyric_lines` stamps each dash with its syllable's measure;
            // restore the staff's last measure for the end bar line.
            out.set_measure(staff_atoms[system.first + system.count - 1].ordinal, part);
            // // Port of `measurelayout.cpp` / `tdraw.cpp`: a plain start bar
            // line is not drawn at the beginning of a system (the 4.7.4 SVG
            // has none). Repeats and double/final start bar lines are drawn.
            let start_bar = staff_atoms[system.first].start_bar;
            if start_bar.0 > 1 {
                // MuseScore's first segment of a repeating system is the
                // header (clef/key/time), then the StartRepeatBarLine: in
                // `repeat65`'s 4.7.4 SVG the clef is at 1187 and the `|:` at
                // 3124. Drawing the sign at the bare staff edge put its dots
                // on top of the clef glyph. The group shares the first
                // staff's x, then each staff draws its own pair of dots.
                // `start_repeat_x` is the left edge of the bar line (the
                // thick stroke of `|:`), shared by the widest header of the
                // system (`horizontalspacing.cpp:1348-1362`); the other start
                // bars stay at the staff edge.
                let group_first = span.map_or(position, |&(first, _)| first);
                let start_x = if start_bar.0 == 4 {
                    start_repeat_x[group_first]
                        .or(start_repeat_x[position])
                        .unwrap_or(music_left)
                } else {
                    music_left
                };
                let bar_start = out.items.len();
                crate::barline_types::place_barline(
                    &mut out,
                    start_bar,
                    if start_bar.0 == 4 {
                        start_x
                            + crate::barline_width::width(
                                start_bar,
                                &staff_atoms[system.first].bar_style,
                            )
                    } else {
                        start_x - THIN_BARLINE_WIDTH / 2
                            + crate::barline_width::width(
                                start_bar,
                                &staff_atoms[system.first].bar_style,
                            )
                    },
                    y,
                    bar_height,
                    draw_bar_strokes,
                    staff_atoms[system.first].start_bar_span,
                    multi_staff,
                    &staff_atoms[system.first].bar_style,
                );
                // These items are emitted after the staff-wide magnitude
                // pass, so apply it here as for the measure's other bars.
                out.scale_staff_range(bar_start, out.items.len(), y, staff_mag);
            }
        }
        let system_end = out.items.len();
        for (position, &start) in staff_starts.iter().enumerate() {
            let end = staff_starts
                .get(position + 1)
                .copied()
                .unwrap_or(system_end);
            let staff_y = sy + staff_offsets_local.get(position).copied().unwrap_or(0);
            // The skyline now includes the verse-aligned lyrics with their
            // `lyricsMinBottomDistance` padding (`lyricslayout.cpp:704-742`).
            skylines[system_index][position] = skyline_from_items(
                &crate::cross_staff::own_items(&out.items, start..end, &moved),
                &out,
                staff_y,
                spec,
                true,
            );
            crate::cross_staff::merge_moved(
                &mut skylines[system_index][position],
                &out,
                &moved,
                position,
                staff_y,
                spec,
                true,
            );
        }
        if let (Some(&first_start), Some(first)) =
            (staff_starts.first(), skylines[system_index].first_mut())
        {
            let decorations =
                skyline_from_items(&out.items[system_start..first_start], &out, sy, spec, true);
            first.merge(decorations);
        }
        for &(position, distance) in &floors {
            skylines[system_index][position].require_next_staff(distance);
        }
        // After the skylines: centring changes neither the staff distances
        // nor the pagination (`pagelayout.cpp:401`).
        let centring: Vec<crate::centering::CentringStaff> = visible
            .iter()
            .zip(staff_nodes)
            .enumerate()
            .map(|(position, (&index, nodes))| {
                let info = staffs.get(index);
                let end = staff_starts.get(position + 1).copied();
                crate::centering::CentringStaff {
                    items: staff_starts[position]..end.unwrap_or(system_end),
                    y: sy + staff_offsets_local.get(position).copied().unwrap_or(0),
                    part: info.map_or(index, |info| info.part),
                    mag: info.map_or(1024, |info| info.mag),
                    nodes,
                }
            })
            .collect();
        crate::centering::center_between_staves(&mut out, spec, centring);
    }
    let glissando_em = text_font_em(spec, crate::glissandos::FONT_SIZE, true);
    crate::glissandos::place(&mut out, &glissandos, glissando_em);
    // Headers/footers are page-level texts, after the systems in
    // `Page::scanElements` (`dom/page.cpp:95-110`).
    crate::header_footer::draw(&mut out, spec, page);
    (out, skylines)
}

/// Builds the display list of one page range from the atoms and the
/// precomputed breaking plan. `page(n)` only reads that range.
pub fn build_page(
    atoms: &[Vec<MeasureAtom>],
    spec: &PageSpec,
    systems: &[crate::breaking::SystemPlan],
    staffs: &[crate::staffs::StaffInfo],
    credits: &[Credit],
    range: &crate::breaking::PageRange,
) -> DisplayList {
    build_page_with_skylines(atoms, spec, systems, staffs, credits, range).0
}

/// Skylines of every system of every page, keyed by `(system index on page,
/// staff index)` within each page's slice. Used once when an engraver is
/// built, so `page(n)` never rebuilds geometry.
pub fn all_skylines(
    atoms: &[Vec<MeasureAtom>],
    spec: &PageSpec,
    systems: &[crate::breaking::SystemPlan],
    staffs: &[crate::staffs::StaffInfo],
    credits: &[Credit],
    ranges: &[crate::breaking::PageRange],
) -> Vec<Vec<Vec<Skyline>>> {
    ranges
        .iter()
        .map(|range| build_page_with_skylines(atoms, spec, systems, staffs, credits, range).1)
        .collect()
}

/// Iterates over all items of a page in deterministic order (used by tests
/// and the oracles). Callers that own an `Engraver` use `Engraver::page`.
pub fn items(
    atoms: &[Vec<MeasureAtom>],
    spec: &PageSpec,
    systems: &[crate::breaking::SystemPlan],
    staffs: &[crate::staffs::StaffInfo],
    page: usize,
) -> Vec<DisplayItem> {
    let ranges = crate::breaking::page_ranges(systems, spec, 0);
    ranges
        .get(page)
        .map(|range| build_page(atoms, spec, systems, staffs, &[], range).items)
        .unwrap_or_default()
}

/// Exposed for the raster backend: the quadratic outline of a display item.
pub fn geometry_of(item: &DisplayItem) -> Geometry {
    item.geometry
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::String;
    use alloc::vec;

    use crate::atoms::NoteAtom;
    use crate::identity::NoteIdentity;
    use crate::rests::{chord_shape, plan_voice_offsets, rest_shape};
    use scoretk_core::model::{CreditJustify, CreditStyle, LyricsSyllabic};

    fn lyric_atom(syllabic: LyricsSyllabic) -> crate::atoms::LyricAtom {
        crate::atoms::LyricAtom {
            verse: 0,
            text: "la".into(),
            stanza: None,
            syllabic,
            placement: scoretk_core::model::Placement::Below,
            melisma: false,
            melisma_end: None,
        }
    }

    fn chord_eighth(
        tick: i32,
        mode: BeamMode,
        lyrics: alloc::vec::Vec<crate::atoms::LyricAtom>,
    ) -> Atom {
        let mut atom = Atom::simple(0, AtomKind::Chord);
        atom.beams = 1;
        atom.beam_mode = mode;
        atom.tick = tick;
        atom.ticks = 240;
        atom.lyrics = lyrics;
        atom
    }

    #[test]
    fn syllabic_beams_break_between_syllables_keep_melisma() {
        // Two eighths on two different syllables (Begin, Single): must NOT beam.
        let events = [
            (
                0,
                chord_eighth(0, BeamMode::Begin, vec![lyric_atom(LyricsSyllabic::Begin)]),
            ),
            (
                SP,
                chord_eighth(240, BeamMode::End, vec![lyric_atom(LyricsSyllabic::Single)]),
            ),
        ];
        let groups = beam_groups(
            &events.iter().map(|(x, a)| (*x, a)).collect::<Vec<_>>(),
            0,
            true,
        );
        assert!(
            groups.is_empty(),
            "different syllables must not be beamed: {groups:?}"
        );

        // Melisma: Begin then a note with no lyric (extension) -> beamed together.
        let events = [
            (
                0,
                chord_eighth(0, BeamMode::Begin, vec![lyric_atom(LyricsSyllabic::Begin)]),
            ),
            (SP, chord_eighth(240, BeamMode::End, vec![])),
        ];
        let groups = beam_groups(
            &events.iter().map(|(x, a)| (*x, a)).collect::<Vec<_>>(),
            0,
            true,
        );
        assert_eq!(groups, vec![vec![0, 1]], "melisma notes must stay beamed");

        // No lyrics on staff: grouping unchanged (beamed as before).
        let events = [
            (0, chord_eighth(0, BeamMode::Begin, vec![])),
            (SP, chord_eighth(240, BeamMode::End, vec![])),
        ];
        let groups = beam_groups(
            &events.iter().map(|(x, a)| (*x, a)).collect::<Vec<_>>(),
            0,
            true,
        );
        assert_eq!(groups, vec![vec![0, 1]], "no-lyric staff keeps beaming");

        // Option disabled: syllables beamed like before.
        let events = [
            (
                0,
                chord_eighth(0, BeamMode::Begin, vec![lyric_atom(LyricsSyllabic::Begin)]),
            ),
            (
                SP,
                chord_eighth(240, BeamMode::End, vec![lyric_atom(LyricsSyllabic::Single)]),
            ),
        ];
        let groups = beam_groups(
            &events.iter().map(|(x, a)| (*x, a)).collect::<Vec<_>>(),
            0,
            false,
        );
        assert_eq!(
            groups,
            vec![vec![0, 1]],
            "disabled option keeps old grouping"
        );
    }

    #[test]
    fn cross_voice_syllabic_breaks_from_lyrics_on_one_voice() {
        // Voice 0 has beamed eighths 0..240 with no lyrics. A cross-voice
        // syllable start at tick 240 is carried by atoms as BeamMode::Begin
        // on that chord (see compute_staff syllabic_break handling).
        let mut a0 = chord_eighth(0, BeamMode::Begin, vec![]);
        a0.voice = 0;
        a0.tick = 0;
        a0.beams = 1;
        let mut a1 = chord_eighth(SP, BeamMode::Begin, vec![]);
        a1.voice = 0;
        a1.tick = 240;
        a1.beams = 1;
        let events = [(0, a0), (SP, a1)];
        let groups = beam_groups(
            &events.iter().map(|(x, a)| (*x, a)).collect::<Vec<_>>(),
            0,
            true,
        );
        assert!(
            !groups.iter().any(|g| g.len() >= 2),
            "voice 0 should not keep a beam across cross-voice syllable start: {groups:?}"
        );
    }

    #[test]
    fn every_text_style_keeps_its_ratio_to_the_effective_lyric_em() {
        // The 4.7.4 style sizes are read from `style.rs`; the explicit
        // `lyricSize` option must scale each of them against the effective
        // lyric em, not against the 12/10 chord-symbol special case.
        let print = PageSpec::default();
        let verovio = PageSpec {
            lyric_em_override: Some(crate::options::lyric_em_mei(4.5)),
            lyric_size_mei: Some(4.5),
            ..PageSpec::default()
        };
        let twice = PageSpec {
            lyric_em_override: Some(crate::options::lyric_em_mei(9.0)),
            lyric_size_mei: Some(9.0),
            ..verovio.clone()
        };
        assert_eq!(lyric_em(&twice), 2 * lyric_em(&verovio));
        for (name, size) in [
            ("dynamics", DYNAMICS_FONT_SIZE),
            ("staff text", STAFF_TEXT_FONT_SIZE),
            ("tempo", TEMPO_FONT_SIZE),
            ("rehearsal mark", REHEARSAL_MARK_FONT_SIZE),
            ("volta", VOLTA_FONT_SIZE),
            ("measure number", MEASURE_NUMBER_FONT_SIZE),
            ("repeat text", REPEAT_TEXT_FONT_SIZE),
            ("repeat symbol", REPEAT_SYMBOL_FONT_SIZE),
            ("harmony", HARMONY_FONT_SIZE),
        ] {
            let expected = (f64::from(lyric_em(&verovio)) * size / LYRIC_FONT_SIZE).round() as i32;
            assert_eq!(
                text_font_em(&verovio, size, true),
                expected,
                "{name} at 4.5"
            );
            assert_eq!(
                text_font_em(&twice, size, true),
                (f64::from(lyric_em(&twice)) * size / LYRIC_FONT_SIZE).round() as i32,
                "{name} at 9"
            );
            assert_eq!(
                text_font_em(&print, size, true),
                text_em(size, print.spatium_mm, true, print.user_text_scale),
                "{name} on print path"
            );
        }
        assert_eq!(
            harmony_em(&verovio),
            text_font_em(&verovio, HARMONY_FONT_SIZE, true)
        );
    }

    #[test]
    fn notation_text_em_is_measured_at_the_default_spatium() {
        // The witness (Adeste) has a 1.25 mm spatium. MuseScore scales a
        // spatium-dependent point size by spatium / 1.75 mm
        // (`TextFragment::calculatedFontSize`, `dom/textbase.cpp:935-947`),
        // so its em is a ratio to the staff: 14 pt at 1.25 mm is 2889 fixed,
        // not the 4045 of the score's own spatium.
        let print = PageSpec::default();
        let small = PageSpec {
            spatium_mm: 1.25,
            ..PageSpec::default()
        };
        for (name, size) in [
            ("dynamics", DYNAMICS_FONT_SIZE),
            ("staff text", STAFF_TEXT_FONT_SIZE),
            ("expression", print.expression_font_size),
            ("system text", SYSTEM_TEXT_FONT_SIZE),
            ("tempo", TEMPO_FONT_SIZE),
            ("tempo symbol", TEMPO_SYMBOL_SIZE),
            ("rehearsal mark", REHEARSAL_MARK_FONT_SIZE),
            ("volta", VOLTA_FONT_SIZE),
            ("repeat symbol", REPEAT_SYMBOL_FONT_SIZE),
            ("harmony", HARMONY_FONT_SIZE),
        ] {
            assert_eq!(
                text_font_em(&small, size, true),
                text_font_em(&print, size, true),
                "{name} must keep its em at any spatium"
            );
        }
        assert_eq!(text_font_em(&small, REHEARSAL_MARK_FONT_SIZE, true), 2889);
        // The metronome figure is a 20 pt `<sym>` of the tempo text, also
        // spatium-dependent: 4128 fixed, the 14.28 pt of the witness PDF.
        assert_eq!(text_font_em(&small, TEMPO_SYMBOL_SIZE, true), 4128);
        assert_eq!(lyric_em(&small), lyric_em(&print));
        // A frame credit is spatium-independent (`titleFontSpatiumDependent`
        // false): its physical point size is divided by the real spatium.
        assert_eq!(
            text_em(REHEARSAL_MARK_FONT_SIZE, small.spatium_mm, false, 1.0),
            4045
        );
    }

    fn page(atoms: &[MeasureAtom], spec: &PageSpec, number: usize) -> DisplayList {
        let systems = crate::breaking::compute(atoms, spec);
        let ranges = crate::breaking::page_ranges(&systems, spec, 0);
        let empty = crate::breaking::PageRange {
            page: number,
            first: 0,
            count: 0,
            ys: Vec::new(),
        };
        let range = ranges.get(number).unwrap_or(&empty);
        build_page(&[atoms.to_vec()], spec, &systems, &[], &[], range)
    }

    fn page_count(atoms: &[MeasureAtom], spec: &PageSpec) -> usize {
        crate::breaking::page_count(&crate::breaking::compute(atoms, spec))
    }

    /// The page pass pushes lyric lines with the starting syllable's source
    /// reference; the geometry-only tests below just read those items back.
    fn plan_lyric_lines_items(
        events: &[(i32, &Atom)],
        staff_y: i32,
        right: i32,
        em: i32,
        spec: &PageSpec,
        offsets: &[i32],
    ) -> Vec<DisplayItem> {
        let mut out = DisplayList::new(0);
        plan_lyric_lines(
            &mut out,
            events,
            staff_y,
            0,
            right,
            em,
            spec,
            offsets,
            &[],
            0,
            0,
            1024,
            &[],
        );
        out.items
    }

    fn atom(line: i32) -> MeasureAtom {
        MeasureAtom {
            number: 0,
            width: 8 * SEGMENT_WIDTH,
            spring: 8 * 1024,
            events: vec![Atom {
                x: 4 * SP,
                kind: AtomKind::Chord,
                chord: Some(ChordAtom {
                    duration: 4,
                    dots: 0,
                    grace: false,
                    slash: false,
                    stem_up: true,
                    stem_len: 3584,
                    notes: vec![NoteAtom {
                        hidden: false,
                        spelling: (14, 60),
                        line,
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
            }],
            start_bar: crate::atoms::BarCode(1),
            end_bar: crate::atoms::BarCode(1),
            line_break: false,
            clef_name: "gClef",
            key_fifths: 0,
            mm_rest_count: 1,
            mm_rest_one: false,
            ..Default::default()
        }
    }

    #[test]
    fn multiline_credits_keep_their_style_alignment() {
        let mut credit = Credit::new(
            scoretk_core::model::RichText::from_markup("Alone<br/>Together"),
            CreditStyle::Composer,
        );
        credit.page = 1;
        credit.justify = CreditJustify::Right;
        let spec = PageSpec::default();
        let mut out = DisplayList::new(0);
        place_credits(&mut out, &[credit], &spec, 0);
        let texts: alloc::vec::Vec<_> = out
            .items
            .iter()
            .filter(|item| item.kind == ItemKind::Text)
            .collect();
        assert!(texts.len() >= 2);
        // Both lines are right-aligned on the same right margin, and the
        // second line sits below the first.
        let first = texts[0].origin();
        let last = texts[texts.len() - 1].origin();
        assert!(last.1 > first.1);
        assert!(first.0 <= spec.margin_left + spec.printable_width);
    }

    #[test]
    fn time_signature_draws_every_digit_of_a_compound_meter() {
        // `tlayout.cpp:6154-6185`: all digits of 12 are emitted above the 8,
        // centred on it and stacked around the middle staff line.
        let mut out = DisplayList::new(0);
        place_time_sig(&mut out, 12, 8, 4 * SP, 5 * SP);
        let time: alloc::vec::Vec<_> = out
            .items
            .iter()
            .filter(|item| item.kind == ItemKind::TimeSig)
            .collect();
        assert_eq!(time.len(), 3);
        let (_, upper_y) = time[0].origin();
        let (_, lower_y) = time[2].origin();
        assert!(
            upper_y > 5 * SP + SP / 2 && upper_y < 5 * SP + 2 * SP,
            "upper={upper_y} lower={lower_y}"
        );
        assert!(lower_y > upper_y + SP);
        let (x1, _) = time[0].origin();
        let (x2, _) = time[1].origin();
        assert!(x2 > x1, "the digits of the numerator must not overlap");
        // 6/8 and 3/2 stay one digit per row.
        for (numerator, denominator) in [(6, 8), (3, 2)] {
            let mut out = DisplayList::new(0);
            place_time_sig(&mut out, numerator, denominator, 4 * SP, 5 * SP);
            assert_eq!(out.count(ItemKind::TimeSig), 2);
        }
    }

    #[test]
    fn lyrics_are_centred_below_the_staff() {
        let mut out = DisplayList::new(0);
        place_lyrics(
            &mut out,
            &[LyricAtom {
                verse: 0,
                text: String::from("Mi"),
                stanza: None,
                syllabic: LyricsSyllabic::Begin,
                melisma: false,
                placement: Placement::Below,
                melisma_end: None,
            }],
            10 * SP,
            5 * SP,
            2 * SP,
            &PageSpec::default(),
            &[],
            &[],
            0,
            1024,
        );
        assert_eq!(out.count(ItemKind::Lyrics), 2); // one Edwin glyph per character
        for item in &out.items {
            let (_, y) = item.origin();
            assert!(y >= 5 * SP + 4 * SP, "lyrics must sit below the staff");
        }
    }

    #[test]
    fn lyrics_above_are_above_the_staff() {
        let mut out = DisplayList::new(0);
        place_lyrics(
            &mut out,
            &[LyricAtom {
                verse: 0,
                text: String::from("Mi"),
                stanza: None,
                syllabic: LyricsSyllabic::Begin,
                melisma: false,
                placement: Placement::Above,
                melisma_end: None,
            }],
            10 * SP,
            5 * SP,
            2 * SP,
            &PageSpec::default(),
            &[],
            &[],
            0,
            1024,
        );
        assert_eq!(out.count(ItemKind::Lyrics), 2);
        for item in &out.items {
            let (_, y) = item.origin();
            assert!(y < 5 * SP, "lyrics must sit above the staff: {y}");
        }
    }

    #[test]
    fn two_verses_get_separate_lyric_lines() {
        // `LyricsLayout::setDefaultPositions` (lyricslayout.cpp:602-613):
        // verse n is `n * lineSpacing() * lyricsLineHeight` below the staff,
        // where the font's line spacing is about 0.906 em, not one spatium.
        // The verse em follows the lyric style (`lyric_em`), so the two lines
        // stay distinct whatever the score's spatium.
        let spec = PageSpec {
            spatium_mm: 1.3,
            ..PageSpec::default()
        };
        let em = lyric_em(&spec);
        let lyric = |verse, text| LyricAtom {
            verse,
            text: String::from(text),
            stanza: None,
            syllabic: LyricsSyllabic::Single,
            melisma: false,
            placement: Placement::Below,
            melisma_end: None,
        };
        let mut out = DisplayList::new(0);
        place_lyrics(
            &mut out,
            &[lyric(0, "Mi"), lyric(1, "Ou")],
            10 * SP,
            5 * SP,
            em,
            &spec,
            &[],
            &[],
            0,
            1024,
        );
        let first_line = 5 * SP + STAFF_HEIGHT + spec.lyrics_pos_below;
        let expected = first_line + em * 906 / 1000;
        let tops: Vec<i32> = out
            .items
            .iter()
            .filter(|item| item.kind == ItemKind::Lyrics)
            .map(|item| item.origin().1)
            .collect();
        // `setDefaultPositions` positions the text baseline, so the drawn
        // origin (the baseline) is the line position itself, not
        // `line + cap height`.
        assert!(tops.contains(&first_line), "verse 0: {tops:?}");
        assert!(
            tops.contains(&expected),
            "verse 1 must sit one font line height lower: {tops:?}"
        );
        assert!(expected - first_line > text_cap_height("M", em, false));
        // The same offset applies to the hyphen of verse 1. A hyphen needs
        // its end syllable in the same system (`lyricslayout.cpp:283-285`).
        let event = Atom {
            lyrics: vec![LyricAtom {
                syllabic: LyricsSyllabic::Begin,
                ..lyric(1, "l'heu")
            }],
            ..Atom::at_segment(0, AtomKind::Chord, 0)
        };
        let end = Atom {
            lyrics: vec![lyric(1, "re")],
            ..Atom::at_segment(0, AtomKind::Chord, 1)
        };
        let events = vec![(10 * SP, &event), (16 * SP, &end)];
        let lines = plan_lyric_lines_items(&events, 5 * SP, 20 * SP, em, &spec, &[]);
        assert_eq!(lines.len(), 1);
        let dash_y = lines[0].bbox(&out).unwrap().1;
        assert!(
            (expected - text_cap_height("M", em, false)..expected).contains(&dash_y),
            "verse 1 dash must sit on its own line: {dash_y} vs {expected}"
        );
    }

    #[test]
    fn lyric_syllables_get_hyphens_and_melisma_lines() {
        let lyric = |text: &str, syllabic, melisma, melisma_end| LyricAtom {
            verse: 0,
            text: String::from(text),
            stanza: None,
            syllabic,
            melisma,
            placement: Placement::Below,
            melisma_end,
        };
        let first = Atom {
            lyrics: vec![lyric("Mi", LyricsSyllabic::Begin, false, None)],
            ..Atom::at_segment(0, AtomKind::Chord, 0)
        };
        let second = Atom {
            // `Lyrics::endTick()` reaches the segment of the next syllable:
            // the line must not run to the system's right edge.
            lyrics: vec![lyric(
                "nuit",
                LyricsSyllabic::End,
                true,
                Some(MelismaEnd::Segment(0, 2)),
            )],
            ..Atom::at_segment(0, AtomKind::Chord, 1)
        };
        let third = Atom {
            lyrics: vec![lyric("chré", LyricsSyllabic::Begin, false, None)],
            ..Atom::at_segment(0, AtomKind::Chord, 2)
        };
        let fourth = Atom {
            lyrics: vec![lyric("tien", LyricsSyllabic::End, false, None)],
            ..Atom::at_segment(0, AtomKind::Chord, 3)
        };
        let events = vec![
            (4 * SP, &first),
            (10 * SP, &second),
            (16 * SP, &third),
            (25 * SP, &fourth),
        ];
        let spec = PageSpec::default();
        let em = 2 * SP;
        let lines = plan_lyric_lines_items(&events, 5 * SP, 30 * SP, em, &spec, &[]);
        // "Mi" gets one hyphen, the melisma of "nuit" one continuous
        // extender (which replaces its hyphen), "chré" one hyphen. Without
        // "tien" the last syllable would have no dash at all.
        assert_eq!(lines.len(), 3);
        for item in &lines {
            let (_, y) = item.origin();
            assert!(y > 5 * SP + 4 * SP, "lyric lines sit below the staff");
        }
        let rect = |item: &DisplayItem| match item.geometry {
            Geometry::Rect { x, y, w, h } => (x, y, w, h),
            _ => panic!("a lyric line is a rectangle"),
        };
        let (_, _, melisma_width, melisma_height) = rect(&lines[1]);
        assert!(melisma_width > 2 * SP, "the extender is one long line");
        assert_eq!(melisma_height, LYRIC_LINE_WIDTH);
        for dash in [&lines[0], &lines[2]] {
            let (_, _, dash_width, dash_height) = rect(dash);
            // `lyricslayout.cpp:318-339`: the dash is capped at
            // `lyricsDashMaxLength` 0.6 sp, not an extender.
            assert!(dash_width <= spec.lyrics_dash_max);
            assert_eq!(dash_height, spec.lyrics_dash_width);
        }
        // A melisma overrides the hyphen even on a `Begin` syllable.
        let melisma_begin = Atom {
            lyrics: vec![lyric(
                "chré",
                LyricsSyllabic::Begin,
                true,
                Some(MelismaEnd::Segment(0, 3)),
            )],
            ..Atom::at_segment(0, AtomKind::Chord, 2)
        };
        let events = vec![(16 * SP, &melisma_begin), (25 * SP, &fourth)];
        let lines = plan_lyric_lines_items(&events, 5 * SP, 30 * SP, em, &spec, &[]);
        assert_eq!(lines.len(), 1);
        assert!(rect(&lines[0]).2 > 2 * SP);
        // A melisma extender sits on the lyrics baseline
        // (LyricsLineSegment / lyricslayout.cpp, lyricsline.cpp), not at
        // the hyphen's mid-x-height.
        let text_baseline = 5 * SP + STAFF_HEIGHT + spec.lyrics_pos_below;
        let expected = text_baseline - LYRIC_LINE_WIDTH / 2;
        assert_eq!(lines[0].origin().1, expected);
    }

    #[test]
    fn lyric_skyline_uses_the_drawn_position_including_the_style_offset() {
        // `LyricsLayout::addToSkyline` (`lyricslayout.cpp:704-742`) translates
        // a lyric's shape by `Lyrics::yRelativeToStaff()`
        // (`lyrics.cpp:521-531`), which reads `EngravingItem::pos()`:
        // `ldata()->pos() + m_offset` (`engravingitem.h:680`). The
        // `lyricsPosBelow` text-style offset is part of that position, so the
        // drawn bbox already is MuseScore's skyline shape.
        let spec = PageSpec::default();
        let em = 2 * SP;
        let baseline = STAFF_HEIGHT + spec.lyrics_pos_below;
        let mut out = DisplayList::new(0);
        out.push(DisplayItem::rect(
            ItemKind::StaffLine,
            0,
            0,
            10 * SP,
            STAFF_HEIGHT,
        ));
        out.push(DisplayItem::text(
            ItemKind::Lyrics,
            u16::from(b'M'),
            SP,
            baseline,
            em,
            false,
        ));
        out.push(DisplayItem::rect(ItemKind::Lyrics, SP, baseline, SP, 100));
        let skyline = skyline_from_items(&out.items, &out, 0, &spec, true);
        let text = out.items[1].bbox(&out).unwrap();
        let line = out.items[2].bbox(&out).unwrap();
        let pad = spec.lyrics_min_bottom_distance - spec.min_vertical_distance;
        let expected = text.3.max(line.3).max(STAFF_HEIGHT) + pad;
        assert_eq!(skyline.south().max(), expected);
        // Nothing pokes above the staff: the north side holds only the staff.
        assert_eq!(skyline.north().max(), 0);
    }

    #[test]
    fn magnified_lyrics_clear_the_next_staff_by_min_vertical_distance() {
        // A 150 % or 200 % staff draws its lyrics bigger and lower; the
        // south skyline must still reach their ink, or the next staff is laid
        // out inside the syllables (Magnificat pages 5-7). `--lyric-size`
        // changes the text height, so try the default and 7 MEI units.
        let spec = PageSpec::default();
        for mag in [1536, 2048] {
            for em in [lyric_em(&spec), crate::options::lyric_em_mei(7.0)] {
                let mut out = DisplayList::new(0);
                out.push(DisplayItem::rect(
                    ItemKind::StaffLine,
                    0,
                    0,
                    20 * SP,
                    STAFF_HEIGHT,
                ));
                let lyric = LyricAtom {
                    verse: 0,
                    text: String::from("Magnificat"),
                    stanza: None,
                    syllabic: LyricsSyllabic::Single,
                    melisma: false,
                    placement: Placement::Below,
                    melisma_end: None,
                };
                place_lyrics(&mut out, &[lyric], 4 * SP, 0, em, &spec, &[], &[], 0, mag);
                out.scale_staff_range(0, out.items.len(), 0, mag);
                let skyline = skyline_from_items(&out.items, &out, 0, &spec, true);
                let ink = out
                    .items
                    .iter()
                    .filter(|item| item.kind == ItemKind::Lyrics)
                    .filter_map(|item| item.bbox(&out))
                    .map(|bbox| bbox.3)
                    .max()
                    .expect("drawn lyrics");
                let mut lower = crate::skyline::Skyline::new();
                lower.add_staff_line(0, 0, 20 * SP, STAFF_HEIGHT);
                let next_top = skyline
                    .south()
                    .min_distance(lower.north(), spec.skyline_clearance)
                    .unwrap_or(0)
                    + spec.min_vertical_distance;
                assert!(
                    next_top - ink >= spec.min_vertical_distance,
                    "mag {mag}, em {em}: lyric ink ends at {ink}, next staff at {next_top}"
                );
            }
        }
    }

    #[test]
    fn melisma_extender_sits_on_the_baseline_not_mid_x_height() {
        // MuseScore draws the melisma extension on the lyrics baseline
        // (LyricsLineSegment / lyricslayout.cpp, lyricsline.cpp), unlike the
        // hyphen which is raised to `lyricsDashYposRatio * xHeight`.
        let lyric = |text: &str, syllabic, melisma, melisma_end| LyricAtom {
            verse: 0,
            text: String::from(text),
            stanza: None,
            syllabic,
            melisma,
            placement: Placement::Below,
            melisma_end,
        };
        let first = Atom {
            lyrics: vec![lyric("en", LyricsSyllabic::Begin, false, None)],
            ..Atom::at_segment(0, AtomKind::Chord, 0)
        };
        let second = Atom {
            lyrics: vec![lyric(
                "fant",
                LyricsSyllabic::End,
                true,
                Some(MelismaEnd::Segment(0, 2)),
            )],
            ..Atom::at_segment(0, AtomKind::Chord, 1)
        };
        let third = Atom {
            lyrics: vec![lyric("que", LyricsSyllabic::Single, false, None)],
            ..Atom::at_segment(0, AtomKind::Chord, 2)
        };
        let events = vec![(4 * SP, &first), (12 * SP, &second), (24 * SP, &third)];
        let spec = PageSpec::default();
        let em = 2 * SP;
        let lines = plan_lyric_lines_items(&events, 5 * SP, 30 * SP, em, &spec, &[]);
        assert_eq!(lines.len(), 2, "one hyphen + one melisma extender");
        let rect = |item: &DisplayItem| match item.geometry {
            Geometry::Rect { x, y, w, h } => (x, y, w, h),
            _ => panic!("a lyric line is a rectangle"),
        };
        let (_, hyphen_y, _, _) = rect(&lines[0]);
        let (_, melisma_y, _, melisma_h) = rect(&lines[1]);
        assert_eq!(melisma_h, LYRIC_LINE_WIDTH);
        let text_baseline =
            5 * SP + STAFF_HEIGHT + spec.lyrics_pos_below + lyric_line_offset(0, em, &spec);
        let expected = text_baseline - LYRIC_LINE_WIDTH / 2;
        assert_eq!(melisma_y, expected, "melisma sits on the baseline");
        assert!(
            melisma_y > hyphen_y,
            "baseline melisma is lower than the mid-x-height hyphen"
        );
    }

    #[test]
    fn melisma_ends_on_the_last_spanned_note_head() {
        let head = staff_len(
            units_to_fixed(glyph("noteheadBlack").unwrap().bbox[2]),
            1024,
        );
        let chord = |x: i32, segment: u16| Atom {
            chord: Some(ChordAtom {
                duration: 4,
                dots: 0,
                grace: false,
                slash: false,
                stem_up: true,
                stem_len: 3584,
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
            ..Atom::at_segment(x, AtomKind::Chord, segment)
        };
        let mut first = chord(4 * SP, 0);
        first.lyrics = vec![LyricAtom {
            verse: 0,
            text: String::from("a"),
            stanza: None,
            syllabic: LyricsSyllabic::Single,
            melisma: true,
            placement: Placement::Below,
            melisma_end: Some(MelismaEnd::Segment(0, 1)),
        }];
        let second = chord(16 * SP, 1);
        let third = chord(25 * SP, 2);
        let events = vec![(4 * SP, &first), (16 * SP, &second), (25 * SP, &third)];
        let spec = PageSpec::default();
        let lines = plan_lyric_lines_items(&events, 5 * SP, 30 * SP, 2 * SP, &spec, &[]);
        let Geometry::Rect { x, w, .. } = lines[0].geometry else {
            panic!("a melisma is a rectangle");
        };
        // `lyricsLineEndX` (`lyricslayout.cpp:823-827`): the right edge of the
        // last spanned chord's head, not the next syllable's segment.
        assert_eq!(x + w, 16 * SP + head);
    }

    #[test]
    fn short_melisma_line_is_dropped_unless_temp() {
        let chord = |x: i32| Atom {
            chord: Some(ChordAtom {
                duration: 4,
                dots: 0,
                grace: false,
                slash: false,
                stem_up: true,
                stem_len: 3584,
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
            ..Atom::at_segment(x, AtomKind::Chord, 0)
        };
        let mut event = chord(10 * SP);
        event.lyrics = vec![LyricAtom {
            verse: 0,
            text: String::from("longsyllable"),
            stanza: None,
            syllabic: LyricsSyllabic::Single,
            melisma: true,
            placement: Placement::Below,
            melisma_end: Some(MelismaEnd::Segment(0, 0)),
        }];
        let spec = PageSpec::default();
        // The head's right edge is left of the syllable's ink: no line.
        {
            let events = vec![(10 * SP, &event)];
            assert!(
                plan_lyric_lines_items(&events, 5 * SP, 30 * SP, 2 * SP, &spec, &[]).is_empty()
            );
        }
        // A TEMP one-chord melisma is forced to `lyricsMelismaMinLength`
        // (`lyricslayout.cpp:243-251`).
        event.lyrics[0].melisma_end = Some(MelismaEnd::Temp(0, 0));
        let events = vec![(10 * SP, &event)];
        let lines = plan_lyric_lines_items(&events, 5 * SP, 30 * SP, 2 * SP, &spec, &[]);
        let Geometry::Rect { w, .. } = lines[0].geometry else {
            panic!("a melisma is a rectangle");
        };
        assert_eq!(w, LYRIC_MELISMA_MIN);
    }

    #[test]
    fn stretch_budget_and_shared_grid_measure_the_same_segments() {
        // The breaking pass budgets one atom per measure, while the page pass
        // advances the widest base of every segment over all staves. If the
        // two disagree, the justified bar line misses the staff line end.
        let chord = |x, segment| Atom::at_segment(x, AtomKind::Chord, segment);
        let rest = Atom::at_segment(
            8 * SP,
            AtomKind::Rest {
                duration: 4,
                dots: 0,
                measure: false,
            },
            2,
        );
        let mut first = atom(0);
        first.segment_bases = vec![0, 4 * SP, 8 * SP];
        first.width = 10 * SP;
        first.events = vec![chord(0, 0), chord(4 * SP, 1), rest.clone()];
        let mut second = first.clone();
        // A staff missing the middle segment still shares its x with the
        // first staff: the spring exists once for the whole system.
        second.events = vec![chord(0, 0), Atom::at_segment(8 * SP, AtomKind::Chord, 2)];
        let merged = MeasureAtom {
            events: vec![
                chord(0, 0),
                chord(4 * SP, 1),
                rest.clone(),
                chord(0, 0),
                Atom::at_segment(8 * SP, AtomKind::Chord, 2),
            ],
            ..first.clone()
        };
        let (fixed, minimum, spring) = stretch_budget(&merged);
        let system = crate::breaking::SystemPlan {
            first: 0,
            count: 1,
            first_system: true,
            scale: 1024,
            min_scale: 1024,
            justify_to: None,
            y: 0,
            page: 0,
            height: 4 * SP,
            min_bottom: 0,
            min_top: 0,
            page_break: false,
            staff_offsets: vec![0, 0],
            visible_staves: vec![0, 1],
        };
        let grids = shared_measures(&[vec![first], vec![second]], &system);
        assert_eq!(minimum, 0);
        assert_eq!(fixed + minimum + spring, grids[0].end() - grids[0].bar);
        assert_eq!(grids[0].end(), 10 * SP + THIN_BARLINE_WIDTH);
    }

    #[test]
    fn a_measure_ends_at_the_right_edge_of_its_bar_line() {
        // `setPositionsAndWidths`: the end bar line is a segment of the
        // measure, rigid under justification; a start repeat of the next
        // measure takes over a plain one.
        let mut first = atom(0);
        first.segment_bases = vec![0];
        first.width = 10 * SP;
        first.events = vec![Atom::at_segment(0, AtomKind::Chord, 0)];
        let mut second = first.clone();
        let system = crate::breaking::SystemPlan {
            first: 0,
            count: 2,
            first_system: true,
            scale: 2048,
            min_scale: 1024,
            justify_to: None,
            y: 0,
            page: 0,
            height: 4 * SP,
            min_bottom: 0,
            min_top: 0,
            page_break: false,
            staff_offsets: vec![0],
            visible_staves: vec![0],
        };
        let grids = shared_measures(&[vec![first.clone(), second.clone()]], &system);
        assert_eq!(grids[0].end(), 20 * SP + THIN_BARLINE_WIDTH);
        second.start_bar = crate::atoms::BarCode(4);
        let grids = shared_measures(&[vec![first, second]], &system);
        assert_eq!(grids[0].end(), 20 * SP);
    }

    #[test]
    fn a_squeezed_grid_never_shrinks_a_span_below_its_minimum() {
        // Compression (scale < 1024) may only eat the duration spring: a
        // span already at its note/lyric demand keeps that demand.
        let chord = |x, segment| Atom::at_segment(x, AtomKind::Chord, segment);
        let mut measure = atom(0);
        measure.segment_bases = vec![0, 4 * SP, 8 * SP];
        measure.width = 10 * SP;
        measure.segment_minima = vec![2 * SP, SP];
        measure.events = vec![chord(0, 0), chord(4 * SP, 1), chord(8 * SP, 2)];
        let system = crate::breaking::SystemPlan {
            first: 0,
            count: 1,
            first_system: true,
            scale: 512,
            min_scale: 1024,
            justify_to: None,
            y: 0,
            page: 0,
            height: 4 * SP,
            min_bottom: 0,
            min_top: 0,
            page_break: false,
            staff_offsets: vec![0],
            visible_staves: vec![0],
        };
        let grid = &shared_measures(&[vec![measure]], &system)[0];
        // span 0: 2 sp + 2 sp * 1/2, span 1: 1 sp + 3 sp * 1/2, span 2: 2 sp * 1/2.
        assert_eq!(grid.xs, vec![0, 3 * SP, 11 * SP / 2, 13 * SP / 2]);
    }

    #[test]
    fn hyphen_sits_between_the_two_syllables_ink() {
        // `LyricsLayout::lyricsLineStartX` (`lyricslayout.cpp:768-770`) uses
        // `startLyrics->shape().right()`, not the advance width. Centring the
        // run with the advance and then adding SP/2 *again* in `place_lyrics`
        // put "No-ël"'s hyphen on top of the "o".
        let spec = PageSpec::default();
        let em = 2 * SP;
        let lyric = |text: &str, syllabic| LyricAtom {
            verse: 0,
            text: String::from(text),
            stanza: None,
            syllabic,
            melisma: false,
            placement: Placement::Below,
            melisma_end: None,
        };
        let first = Atom {
            lyrics: vec![lyric("No", LyricsSyllabic::Begin)],
            ..Atom::at_segment(0, AtomKind::Chord, 0)
        };
        let second = Atom {
            lyrics: vec![lyric("ël", LyricsSyllabic::End)],
            ..Atom::at_segment(0, AtomKind::Chord, 1)
        };
        let events = vec![(10 * SP, &first), (16 * SP, &second)];
        let mut text = DisplayList::new(0);
        // The page pass hands the *segment* x to `place_lyrics`, which adds
        // the half-space centring once.
        for (x, event) in &events {
            place_lyrics(
                &mut text,
                &event.lyrics,
                *x,
                5 * SP,
                em,
                &spec,
                &[],
                &[],
                0,
                1024,
            );
        }
        let glyphs: Vec<_> = text
            .items
            .iter()
            .filter(|item| item.kind == ItemKind::Lyrics)
            .filter_map(|item| item.bbox(&text))
            .collect();
        let no_right = glyphs[..2].iter().map(|box_| box_.2).max().unwrap();
        let el_left = glyphs[2..].iter().map(|box_| box_.0).min().unwrap();
        let lines = plan_lyric_lines_items(&events, 5 * SP, 24 * SP, em, &spec, &[]);
        assert_eq!(lines.len(), 1);
        let (x, _, w, _) = match lines[0].geometry {
            Geometry::Rect { x, y, w, h } => (x, y, w, h),
            _ => panic!("a hyphen is a rectangle"),
        };
        assert!(x >= no_right, "hyphen {x} must clear 'No' ink {no_right}");
        assert!(
            x + w <= el_left,
            "hyphen end {} must clear 'ël' ink {el_left}",
            x + w
        );
        let (_, ink_right) = text_ink_bounds("No", em, false, false);
        assert!(
            ink_right > text_run_width("No", em, false, false) / 2,
            "glyph side bearings are part of the lyric shape"
        );
    }

    #[test]
    fn hyphen_is_centred_between_syllables_and_never_doubled() {
        // `layoutDashes` centres a dash in the gap between the two ink shapes
        // (`lyricslayout.cpp:768-830`, `:341-359`); starting it at the first
        // syllable's edge touched that syllable on the private page.
        let spec = PageSpec::default();
        let em = 2 * SP;
        let lyric = |text: &str, syllabic| LyricAtom {
            verse: 0,
            text: String::from(text),
            stanza: None,
            syllabic,
            melisma: false,
            placement: Placement::Below,
            melisma_end: None,
        };
        let first = Atom {
            lyrics: vec![lyric("Ré", LyricsSyllabic::Begin)],
            ..Atom::at_segment(0, AtomKind::Chord, 0)
        };
        let second = Atom {
            lyrics: vec![lyric("dem", LyricsSyllabic::End)],
            ..Atom::at_segment(0, AtomKind::Chord, 1)
        };
        let events = vec![(10 * SP, &first), (18 * SP, &second)];
        let lines = plan_lyric_lines_items(&events, 5 * SP, 24 * SP, em, &spec, &[]);
        assert_eq!(lines.len(), 1, "one syllable pair gets one hyphen");
        let (x, w) = match lines[0].geometry {
            Geometry::Rect { x, w, .. } => (x, w),
            _ => panic!("a hyphen is a rectangle"),
        };
        let left = events[0].0 + SP / 2 - text_run_width("Ré", em, false, false) / 2
            + text_ink_bounds("Ré", em, false, false).1;
        let right = events[1].0 + SP / 2 - text_run_width("dem", em, false, false) / 2
            + text_ink_bounds("dem", em, false, false).0;
        let centre = x + w / 2;
        assert!(
            (centre - (left + right) / 2).abs() <= SP / 10,
            "dash centre {centre} must sit in the ink-gap centre {}",
            (left + right) / 2
        );
        assert!(
            x >= left && x + w <= right,
            "dash must clear both syllables"
        );

        // A syllable that already carries a printed "-" is its own separator:
        // do not add a second dash before "-ël" (private m.24/25 verse 2).
        let printed = Atom {
            lyrics: vec![lyric("-ël", LyricsSyllabic::End)],
            ..Atom::at_segment(0, AtomKind::Chord, 1)
        };
        let events = vec![(10 * SP, &first), (18 * SP, &printed)];
        let lines = plan_lyric_lines_items(&events, 5 * SP, 24 * SP, em, &spec, &[]);
        assert!(lines.is_empty(), "a literal hyphen must not be drawn twice");
    }

    #[test]
    fn hyphen_never_touches_ink_when_syllables_are_tight() {
        // `lyricslayout.cpp:310-339,745-830`: the dash sits between the two
        // syllables' ink shapes, padded by `lyricsDashPad`. Lyrics are centred
        // on the ink bbox (`place_text_kind`), so the dash must use that same
        // centre (not the advance width) and never borrow the padding.
        // Regression: "bles-sed" (God rest you merry, gentlemen, m.23 soprano)
        // touched the letters when the syllables were tight.
        let spec = PageSpec::default();
        let em = 2 * SP;
        let lyric = |text: &str, syllabic| LyricAtom {
            verse: 0,
            text: String::from(text),
            stanza: None,
            syllabic,
            melisma: false,
            placement: Placement::Below,
            melisma_end: None,
        };
        let first = Atom {
            lyrics: vec![lyric("bles", LyricsSyllabic::Begin)],
            ..Atom::at_segment(0, AtomKind::Chord, 0)
        };
        let second = Atom {
            lyrics: vec![lyric("sed", LyricsSyllabic::End)],
            ..Atom::at_segment(0, AtomKind::Chord, 1)
        };
        let (l1, r1) = text_ink_bounds("bles", em, false, false);
        let (l2, r2) = text_ink_bounds("sed", em, false, false);
        let x1 = 10 * SP;
        let advance_em = em; // mag 1024 in this test
        let pad = advance_em / 4; // visible margin proportional to text size
        let min = spec.lyrics_dash_min;
        // Ink-bounds centre, as place_text_kind does for lyrics.
        let right_ink = x1 + SP / 2 - (l1 + r1) / 2 + r1;
        let left_ink = right_ink + 2 * pad + min / 2; // tight: only min/2 for the dash itself
        let x2 = left_ink - (SP / 2 - (l2 + r2) / 2 + l2);
        let events = vec![(x1, &first), (x2, &second)];
        let lines = plan_lyric_lines_items(&events, 5 * SP, 24 * SP, em, &spec, &[]);
        assert!(
            !lines.is_empty(),
            "a dash fits when the padded gap is positive"
        );
        for item in &lines {
            let Geometry::Rect { x, w, .. } = item.geometry else {
                continue;
            };
            assert!(
                x >= right_ink + pad,
                "hyphen {x} must clear 'bles' ink {right_ink} by pad {pad}"
            );
            assert!(
                x + w <= left_ink - pad,
                "hyphen end {} must clear 'sed' ink {left_ink} by pad {pad}",
                x + w
            );
        }
        // No room for pads: no dash drawn at all.
        let left_ink2 = right_ink + pad / 2;
        let x2b = left_ink2 - (SP / 2 - (l2 + r2) / 2 + l2);
        let lines2 = plan_lyric_lines_items(
            &[(x1, &first), (x2b, &second)],
            5 * SP,
            24 * SP,
            em,
            &spec,
            &[],
        );
        assert!(
            lines2.is_empty(),
            "no dash when the ink gap leaves no padded room"
        );
    }

    #[test]
    fn dash_count_and_length_follow_the_style() {
        // `lyricslayout.cpp:310-359`: a 34 sp gap with `lyricsDashMaxDistance`
        // 16 sp and half end gaps takes ceil(34/16) = 3 dashes; each dash is
        // capped at the score's `lyricsDashMaxLength` (0.8 sp here).
        let begin = Atom {
            lyrics: vec![LyricAtom {
                verse: 0,
                text: String::from("ef"),
                stanza: None,
                syllabic: LyricsSyllabic::Begin,
                melisma: false,
                placement: Placement::Below,
                melisma_end: None,
            }],
            ..Atom::at_segment(0, AtomKind::Chord, 0)
        };
        let end = Atom {
            lyrics: vec![LyricAtom {
                verse: 0,
                text: String::from("cer"),
                stanza: None,
                syllabic: LyricsSyllabic::End,
                melisma: false,
                placement: Placement::Below,
                melisma_end: None,
            }],
            ..Atom::at_segment(0, AtomKind::Chord, 1)
        };
        let events = vec![(4 * SP, &begin), (40 * SP, &end)];
        let spec = PageSpec {
            lyrics_dash_max: 4 * SP / 5,
            ..PageSpec::default()
        };
        let lines = plan_lyric_lines_items(&events, 5 * SP, 44 * SP, 2 * SP, &spec, &[]);
        assert_eq!(lines.len(), 3, "one dash per 16 sp of gap");
        for item in &lines {
            let Geometry::Rect { w, .. } = item.geometry else {
                panic!("a lyric dash is a rectangle");
            };
            assert_eq!(w, 4 * SP / 5);
        }
        let start = lines[0].origin().0;
        let last = lines[2].origin().0;
        assert!(start > 4 * SP && last < 40 * SP, "half gaps at the ends");
    }

    #[test]
    fn a_lyric_line_pushed_down_by_the_staff_skyline() {
        // `LyricsLayout::checkCollisionsWithStaffElements`
        // (`lyricslayout.cpp:616-652`): `lyricsMinTopDistance` 1 sp between
        // the staff's south outline and the first lyric line.
        let spec = PageSpec {
            lyrics_min_top_distance: SP,
            ..PageSpec::default()
        };
        let mut staff = crate::skyline::Skyline::new();
        staff.add_staff_line(0, 0, 20 * SP, STAFF_HEIGHT);
        staff.add(4 * SP, STAFF_HEIGHT, 4 * SP + 100, 7 * SP, STAFF_HEIGHT, 0);
        let lyric = LyricAtom {
            verse: 0,
            text: String::from("Mi"),
            stanza: None,
            syllabic: LyricsSyllabic::Begin,
            melisma: false,
            placement: Placement::Below,
            melisma_end: None,
        };
        let first = Atom {
            lyrics: vec![lyric],
            ..Atom::at_segment(0, AtomKind::Chord, 0)
        };
        let events = [(4 * SP, &first)];
        let moves = lyric_verse_moves(&events, 2 * SP, 10 * SP, &staff, &spec, false);
        // The push lands on the baseline, so it also covers the cap height
        // between the baseline and the top of the text ink.
        assert_eq!(moves, vec![SP + text_cap_height("M", 2 * SP, false)]);
        let mut out = DisplayList::new(0);
        place_lyrics(
            &mut out,
            &first.lyrics,
            3 * SP,
            10 * SP,
            2 * SP,
            &spec,
            &moves,
            &[],
            0,
            1024,
        );
        for item in &out.items {
            assert!(item.origin().1 >= 10 * SP + STAFF_HEIGHT + spec.lyrics_pos_below + SP);
        }
    }

    #[test]
    fn a_lyric_line_above_is_pushed_up_by_the_staff_skyline() {
        // Above lyrics must clear the staff's north outline (a high note or
        // stem) by `lyricsMinTopDistance`, by moving upward.
        let spec = PageSpec {
            lyrics_min_top_distance: SP,
            ..PageSpec::default()
        };
        let mut staff = crate::skyline::Skyline::new();
        staff.add_staff_line(0, 0, 20 * SP, STAFF_HEIGHT);
        // A stem poking 3 sp above the top line.
        staff.add(4 * SP, -3 * SP, 4 * SP + 100, 0, STAFF_HEIGHT, 0);
        let lyric = LyricAtom {
            verse: 0,
            text: String::from("Mi"),
            stanza: None,
            syllabic: LyricsSyllabic::Begin,
            melisma: false,
            placement: Placement::Above,
            melisma_end: None,
        };
        let first = Atom {
            lyrics: vec![lyric],
            ..Atom::at_segment(0, AtomKind::Chord, 0)
        };
        let events = [(4 * SP, &first)];
        let moves = lyric_verse_moves(&events, 2 * SP, 10 * SP, &staff, &spec, true);
        assert!(
            moves.iter().all(|m| *m <= 0),
            "above moves must be upward: {moves:?}"
        );
        assert!(
            moves[0] < 0,
            "the high stem must push the lyric up: {moves:?}"
        );
        let mut out = DisplayList::new(0);
        place_lyrics(
            &mut out,
            &first.lyrics,
            3 * SP,
            10 * SP,
            2 * SP,
            &spec,
            &[],
            &moves,
            0,
            1024,
        );
        for item in &out.items {
            let (_, y) = item.origin();
            // bottom of the text must sit above the stem's top outline
            assert!(
                y < 10 * SP - 3 * SP,
                "lyric not pushed above the high stem: y={y} moves={moves:?}"
            );
        }
    }

    #[test]
    fn all_syllables_of_a_verse_share_one_baseline() {
        // The capital in "Minuit" must not put its glyphs on another line
        // from the lowercase "nuit" (`lyricslayout.cpp:602-613`).
        let mut out = DisplayList::new(0);
        let spec = PageSpec::default();
        for (index, text) in ["Minuit", "nuit"].iter().enumerate() {
            place_lyrics(
                &mut out,
                &[LyricAtom {
                    verse: 0,
                    text: String::from(*text),
                    stanza: None,
                    syllabic: LyricsSyllabic::Single,
                    melisma: false,
                    placement: Placement::Below,
                    melisma_end: None,
                }],
                (4 + index as i32 * 10) * SP,
                5 * SP,
                2 * SP,
                &spec,
                &[0],
                &[],
                0,
                1024,
            );
        }
        let baselines: Vec<i32> = out
            .items
            .iter()
            .map(|item| match item.geometry {
                Geometry::Text { y, .. } => y,
                _ => 0,
            })
            .collect();
        assert!(baselines.iter().all(|y| *y == baselines[0]));
        assert!(baselines.len() > 6);
    }

    #[test]
    fn page_has_five_staff_lines_and_the_event_items() {
        let spec = PageSpec::default();
        let list = page(&[atom(4)], &spec, 0);
        assert_eq!(list.count(ItemKind::StaffLine), 5);
        assert_eq!(list.count(ItemKind::Notehead), 1);
        assert_eq!(list.count(ItemKind::Stem), 1);
        // A plain start bar line is implicit in MuseScore; only the end bar
        // line of the measure is drawn.
        assert_eq!(list.count(ItemKind::BarLine), 1);
    }

    #[test]
    fn matching_full_measure_rests_merge_into_one() {
        // `Staff::shouldMergeMatchingRests()` is set on the private score's
        // choir staves; `RestLayout::computeVoiceOffset`
        // (`restlayout.cpp:724-753`) then cancels the voice offset and draws
        // one centred rest instead of two stacked ones. The merge loop breaks
        // on the first voice that does not match, so one different rest in
        // the segment prevents every merge.
        let rest = |voice, duration| Atom {
            voice,
            ..Atom::at_segment(
                0,
                AtomKind::Rest {
                    duration,
                    dots: 0,
                    measure: true,
                },
                0,
            )
        };
        let voice_zero = rest(0, 1);
        let voice_one = rest(1, 1);
        let other = rest(2, 2);
        let events = vec![
            (4 * SP, &voice_zero),
            (4 * SP, &voice_one),
            (4 * SP, &other),
        ];
        let mut offsets = vec![true; events.len()];
        let skip = plan_rest_merges(&events, &mut offsets, true);
        assert_eq!(skip, vec![false, false, false]);
        assert_eq!(offsets, vec![true, true, true]);
        // All three matching: a single glyph, and no voice offset left.
        let third = rest(2, 1);
        let events = vec![
            (4 * SP, &voice_zero),
            (4 * SP, &voice_one),
            (4 * SP, &third),
        ];
        let mut offsets = vec![true; events.len()];
        let skip = plan_rest_merges(&events, &mut offsets, true);
        assert_eq!(skip, vec![false, true, true]);
        assert_eq!(offsets, vec![false, false, false]);
    }

    #[test]
    fn a_full_measure_rest_clears_the_chords_of_another_voice() {
        // `RestLayout::checkFullMeasureRestCollisions`
        // (`restlayout.cpp:582-669`): the rest of voice 1 moves up by whole
        // lines until 0.75 sp clear of the notes within 4 sp of it.
        let rest_y = |line| {
            let mut measure = atom(line);
            measure.events[0].voice = 1;
            measure.events[0].ticks = 1920;
            measure.events.insert(
                0,
                Atom {
                    voice: 0,
                    tick: 0,
                    ticks: 1920,
                    ..Atom::at_segment(
                        4 * SP,
                        AtomKind::Rest {
                            duration: 1,
                            dots: 0,
                            measure: true,
                        },
                        0,
                    )
                },
            );
            // A narrow measure: the centred rest is within 4 sp of the chord.
            measure.width = 8 * SP;
            let list = page(&[measure], &PageSpec::default(), 0);
            let item = list.items.iter().find(|item| item.kind == ItemKind::Rest);
            item.unwrap().origin().1
        };
        let (low, high) = (rest_y(8), rest_y(-4));
        assert!(high < low, "rest under high notes: {high} against {low}");
        assert_eq!((low - high) % SP, 0, "whole lines only");
    }

    #[test]
    fn identical_rests_merge_only_with_the_staff_property() {
        // Two voices hold the same dotted half rest. `RestLayout::
        // computeVoiceOffset` (`restlayout.cpp:724-753`) merges them only
        // under `Staff::shouldMergeMatchingRests()` (`<mergeMatchingRests>`,
        // the `Merge_rests_engraver` of a LilyPond staff): without it both
        // glyphs stay, each on its voice's side of the middle line.
        let measure = |voices: &[u32]| {
            let mut measure = atom(4);
            measure.events = voices
                .iter()
                .map(|&voice| Atom {
                    voice,
                    tick: 0,
                    ticks: 480,
                    ..Atom::at_segment(
                        4 * SP,
                        AtomKind::Rest {
                            duration: 2,
                            dots: 1,
                            measure: false,
                        },
                        0,
                    )
                })
                .collect();
            measure
        };
        let spec = PageSpec::default();
        let unmerged = page(&[measure(&[0, 1])], &spec, 0);
        assert_eq!(unmerged.count(ItemKind::Rest), 2, "no property: no merge");
        // With the property, the matching rests superpose on the neutral
        // line and only one glyph (and one dot) is drawn.
        let measure = measure(&[0, 1]);
        let events: Vec<(i32, &Atom)> = measure.events.iter().map(|e| (e.x, e)).collect();
        let mut offsets = plan_voice_offsets(&events);
        assert_eq!(offsets, vec![true, true]);
        let skip = plan_rest_merges(&events, &mut offsets, true);
        assert_eq!(skip, vec![false, true]);
        assert_eq!(offsets, vec![false, false]);
    }

    #[test]
    fn different_rest_durations_stay_in_their_voices() {
        // Only matching rests merge: a half and a quarter rest keep their
        // two glyphs and their opposite voice offsets.
        let rest = |voice, duration| Atom {
            voice,
            tick: 0,
            ticks: 480,
            ..Atom::at_segment(
                4 * SP,
                AtomKind::Rest {
                    duration,
                    dots: 0,
                    measure: false,
                },
                0,
            )
        };
        let mut measure = atom(4);
        measure.events = vec![rest(0, 2), rest(1, 3)];
        let list = page(&[measure], &PageSpec::default(), 0);
        assert_eq!(list.count(ItemKind::Rest), 2);
    }

    #[test]
    fn a_rest_moves_away_from_the_other_voices_chord() {
        // `RestLayout::resolveRestVSChord` (`restlayout.cpp:201-270`): a rest
        // above a chord of a higher voice moves up in whole-space steps until
        // `minRestToChordClearance` (0.35 sp) is met. The organ's two-voice
        // measures put a voice-2 rest on the voice-1 chord otherwise.
        let note = |line| crate::atoms::NoteAtom {
            hidden: false,
            spelling: (14, 60),
            line,
            head: "noteheadBlack",
            accidental: None,
            accidental_bracket: Default::default(),
            accidental_x: None,
            id: NoteIdentity::default(),
            parentheses: false,
            dot_offset: 0,
        };
        let chord_atom = ChordAtom {
            duration: 4,
            dots: 0,
            grace: false,
            slash: false,
            stem_up: true,
            stem_len: 0,
            notes: alloc::vec![note(2), note(4)],
            shared_head: false,
            note_parens: Vec::new(),
        };
        let rest = Atom {
            voice: 0,
            ..Atom::at_segment(
                0,
                AtomKind::Rest {
                    duration: 4,
                    dots: 0,
                    measure: false,
                },
                0,
            )
        };
        let chord = Atom {
            voice: 1,
            chord: Some(chord_atom),
            ..Atom::at_segment(0, AtomKind::Chord, 0)
        };
        let events = vec![(4 * SP, &rest), (4 * SP, &chord)];
        let offsets = plan_rest_offsets(
            &events,
            &[true, true],
            &[None, None],
            &[],
            PageSpec::default().strokes,
            PageSpec::default().dot_note_distance,
            PageSpec::default().dot_dot_distance,
        );
        // Voice 1 of a quarter rest: middle line (2 sp) one line up.
        let (_, rest_shape) = rest_shape(
            &rest,
            5 * SP + 2 * SP - SP + offsets[0],
            PageSpec::default().dot_note_distance,
            PageSpec::default().dot_dot_distance,
        )
        .unwrap();
        let (chord_top, _) =
            chord_shape(&chord, 5 * SP, None, PageSpec::default().strokes).unwrap();
        assert!(
            offsets[0] < 0,
            "the upper voice's rest must move up, got {}",
            offsets[0]
        );
        assert!(
            chord_top - rest_shape >= 35 * SP / 100,
            "rest and chord must clear each other by 0.35 sp"
        );
        // With one voice only, no collision correction is applied.
        let offsets = plan_rest_offsets(
            &events[..1],
            &[false],
            &[None],
            &[],
            PageSpec::default().strokes,
            PageSpec::default().dot_note_distance,
            PageSpec::default().dot_dot_distance,
        );
        assert_eq!(offsets, vec![0]);
    }

    #[test]
    fn a_rest_moves_away_from_an_overlapping_chord_of_another_segment() {
        // `collectChordsOverlappingRests` (`utils.cpp:1222-1256`): a chord of
        // an earlier segment that still sounds under the rest joins the
        // collision pass. Only its extreme notehead is then used, with no
        // minimum clearance (`restlayout.cpp:242-249`).
        let note = |line| crate::atoms::NoteAtom {
            hidden: false,
            spelling: (14, 60),
            line,
            head: "noteheadBlack",
            accidental: None,
            accidental_bracket: Default::default(),
            accidental_x: None,
            id: NoteIdentity::default(),
            parentheses: false,
            dot_offset: 0,
        };
        let chord = Atom {
            voice: 1,
            tick: 0,
            ticks: 1920,
            chord: Some(ChordAtom {
                duration: 2,
                dots: 0,
                grace: false,
                slash: false,
                stem_up: true,
                stem_len: 0,
                notes: alloc::vec![note(0), note(8)],
                shared_head: false,
                note_parens: Vec::new(),
            }),
            ..Atom::at_segment(0, AtomKind::Chord, 0)
        };
        let rest = Atom {
            voice: 0,
            tick: 480,
            ticks: 480,
            ..Atom::at_segment(
                4 * SP,
                AtomKind::Rest {
                    duration: 4,
                    dots: 0,
                    measure: false,
                },
                1,
            )
        };
        let events = vec![(4 * SP, &chord), (4 * SP, &rest)];
        let offsets = plan_rest_offsets(
            &events,
            &[true, true],
            &[None, None],
            &[],
            PageSpec::default().strokes,
            PageSpec::default().dot_note_distance,
            PageSpec::default().dot_dot_distance,
        );
        // The chord's top head (line 0) sits above the rest: the rest moves up.
        assert!(
            offsets[1] <= -SP,
            "overlapping chord must push the rest up, got {}",
            offsets[1]
        );
    }

    #[test]
    fn two_rests_of_one_segment_move_apart() {
        // `RestLayout::resolveRestVSRest` (`restlayout.cpp:278-362`): with no
        // voice offset the two rests superpose. A quarter rest is about
        // 2.93 sp tall, so the margin is about -3.48 sp and the two rests
        // move apart by ceil(3.48) = 4 steps: floor(4 / 2) = 2 each.
        let rest = |voice| Atom {
            voice,
            tick: 0,
            ticks: 480,
            ..Atom::at_segment(
                4 * SP,
                AtomKind::Rest {
                    duration: 4,
                    dots: 0,
                    measure: false,
                },
                0,
            )
        };
        let first = rest(0);
        let second = rest(1);
        let events = vec![(4 * SP, &first), (4 * SP, &second)];
        let offsets = plan_rest_offsets(
            &events,
            &[false, false],
            &[None, None],
            &[],
            PageSpec::default().strokes,
            PageSpec::default().dot_note_distance,
            PageSpec::default().dot_dot_distance,
        );
        assert_eq!(offsets, vec![-2 * SP, 2 * SP]);
    }

    #[test]
    fn multi_voice_rests_move_in_opposite_directions() {
        // `RestLayout::computeVoiceOffset` (`restlayout.cpp:694-765`):
        // voices 0/2 move one line up, voices 1/3 one line down, and a
        // monophonic measure keeps the rest at its natural line.
        // A quarter rest's natural line is the middle one
        // (`computeNaturalLine(5)` = 2, `restlayout.cpp:157-160`), so the
        // three cases are y + 1 sp, y + 3 sp and y + 2 sp.
        let rest = |voice| Atom {
            voice,
            ..Atom::at_segment(
                0,
                AtomKind::Rest {
                    duration: 4,
                    dots: 0,
                    measure: false,
                },
                0,
            )
        };
        let y = 5 * SP;
        let mut out = DisplayList::new(0);
        place_event(
            &mut out,
            &rest(0),
            SP,
            2 * SP,
            0,
            2 * SP,
            y,
            1,
            false,
            0,
            MmRestNumber::Above,
            None,
            None,
            true,
            0,
            &PageSpec::default(),
            true,
            0,
            false,
            1024,
        );
        place_event(
            &mut out,
            &rest(1),
            3 * SP,
            4 * SP,
            0,
            4 * SP,
            y,
            1,
            false,
            0,
            MmRestNumber::Above,
            None,
            None,
            true,
            0,
            &PageSpec::default(),
            true,
            0,
            false,
            1024,
        );
        let first = out.items[0].origin().1;
        let second = out.items[1].origin().1;
        assert_eq!(first, y + SP, "voice 1: middle line, one line up");
        assert_eq!(second, y + 3 * SP, "voice 2: middle line, one line down");
        let mut mono = DisplayList::new(0);
        place_event(
            &mut mono,
            &rest(0),
            0,
            SP,
            0,
            SP,
            y,
            1,
            false,
            0,
            MmRestNumber::Above,
            None,
            None,
            true,
            0,
            &PageSpec::default(),
            false,
            0,
            false,
            1024,
        );
        assert_eq!(
            mono.items[0].origin().1,
            y + 2 * SP,
            "no voice offset: the rest stays on the middle line"
        );
    }

    /// Places one rest event and returns the rest and dot origins.
    fn place_one_rest(
        duration: u8,
        dots: u8,
        measure: bool,
        offset_voices: bool,
        voice: u32,
    ) -> (i32, i32, Option<(i32, i32)>) {
        let event = Atom {
            kind: AtomKind::Rest {
                duration,
                dots,
                measure,
            },
            voice,
            ..Atom::at_segment(0, AtomKind::Chord, 0)
        };
        let mut out = DisplayList::new(0);
        place_event(
            &mut out,
            &event,
            2 * SP,
            4 * SP,
            0,
            4 * SP,
            5 * SP,
            1,
            false,
            0,
            MmRestNumber::Above,
            None,
            None,
            true,
            0,
            &PageSpec::default(),
            offset_voices,
            0,
            false,
            1024,
        );
        let rest = out.items[0].origin();
        let dot = out
            .items
            .iter()
            .find(|item| item.kind == ItemKind::Dot)
            .map(DisplayItem::origin);
        (rest.0, rest.1, dot)
    }

    #[test]
    fn single_voice_rest_lines_follow_the_cpp() {
        // `RestLayout::layoutRest` (`restlayout.cpp:157-162`): the natural
        // line of a five-line staff is the middle one (`computeNaturalLine`,
        // `:770-774`), a quarter rest stays there, and a whole rest moves one
        // line up (`computeWholeOrBreveRestOffset`, `:767-782`).
        let (_, quarter, _) = place_one_rest(4, 0, false, false, 0);
        let (_, whole, _) = place_one_rest(2, 0, false, false, 0);
        assert_eq!(quarter, 5 * SP + 2 * SP);
        assert_eq!(whole, 5 * SP + SP);
    }

    #[test]
    fn a_rest_off_the_staff_gets_the_ledger_line_glyph() {
        // `Rest::getSymbol` (`rest.cpp:246-284`) picks the `*LegerLine`
        // variant when the final line is outside `0..lines`;
        // `symWidthNoLedgerLines` (`:286-299`) keeps the plain glyph width.
        let whole = Atom::at_segment(
            0,
            AtomKind::Rest {
                duration: 2,
                dots: 0,
                measure: false,
            },
            0,
        );
        assert_eq!(crate::rests::rest_glyph(&whole, 4 * SP), "restWhole");
        assert_eq!(
            crate::rests::rest_glyph(&whole, 5 * SP),
            "restWholeLegerLine"
        );
        assert_eq!(crate::rests::rest_glyph(&whole, -SP), "restWholeLegerLine");
        assert_eq!(
            crate::rests::rest_no_ledger_width(&whole),
            units_to_fixed(
                glyph("restWhole").unwrap().bbox[2] - glyph("restWhole").unwrap().bbox[0]
            )
        );
        let half = Atom::at_segment(
            0,
            AtomKind::Rest {
                duration: 3,
                dots: 0,
                measure: false,
            },
            0,
        );
        assert_eq!(crate::rests::rest_glyph(&half, 5 * SP), "restHalfLegerLine");
    }

    #[test]
    fn rest_dots_follow_dotline_and_the_no_ledger_width() {
        // `Rest::getDotline` (`rest.cpp:339-361`): -1 for a quarter rest, -3
        // for a 32nd; x = `symWidthNoLedgerLines + dotNoteDistance`
        // (`restlayout.cpp:167-176`).
        let (rest_x, rest_y, dot) = place_one_rest(4, 1, false, false, 0);
        let (dot_x, dot_y) = dot.unwrap();
        assert_eq!(dot_y, rest_y - HALF_SP);
        assert_eq!(
            dot_x,
            rest_x
                + units_to_fixed(
                    glyph("restQuarter").unwrap().bbox[2] - glyph("restQuarter").unwrap().bbox[0]
                )
                + PageSpec::default().dot_note_distance
        );
        let (_, rest_y, dot) = place_one_rest(7, 1, false, false, 0);
        assert_eq!(dot.unwrap().1, rest_y - 3 * HALF_SP);
    }

    #[test]
    fn whole_rest_voice_offsets_follow_the_cpp() {
        // `computeWholeOrBreveRestOffset` (`restlayout.cpp:767-782`): a whole
        // rest sits one line above the middle line, except when the voice
        // offset is +1. Voice 1 up: 2 - 1 - 1 = 0; voice 2 down: 2 + 1 = 3.
        let (_, first, _) = place_one_rest(2, 0, false, true, 0);
        let (_, second, _) = place_one_rest(2, 0, false, true, 1);
        assert_eq!(first, 5 * SP);
        assert_eq!(second, 5 * SP + 3 * SP);
    }

    #[test]
    fn rest_voice_offset_follows_its_own_measure() {
        // `Measure::hasVoices` (`measure.cpp:2360-2419`) only scans the
        // rest's own measure, and its ticks are measure-relative: a second
        // voice in another measure of the same system must not offset it.
        let rest = |voice, measure, tick, ticks| Atom {
            voice,
            measure,
            tick,
            ticks,
            ..Atom::at_segment(
                tick,
                AtomKind::Rest {
                    duration: 4,
                    dots: 0,
                    measure: false,
                },
                0,
            )
        };
        let first = rest(0, 0, 0, 480);
        let elsewhere = rest(1, 1, 0, 480);
        let events = vec![(SP, &first), (2 * SP, &elsewhere)];
        assert_eq!(plan_voice_offsets(&events), vec![false, true]);
        // A voice-2 event overlapping the same measure does offset it.
        let overlapping = rest(1, 0, 240, 480);
        let events = vec![(SP, &first), (2 * SP, &overlapping)];
        assert_eq!(plan_voice_offsets(&events), vec![true, true]);
        // N-olet ratio: 480 nominal ticks in a 3:2 triplet last 320; a voice-2
        // event starting at 320 does not overlap (Atom::ticks ignores it).
        let mut triplet = rest(0, 0, 0, 480);
        triplet.tuplets = vec![crate::atoms::TupletAtom {
            id: 0,
            ratio_num: 3,
            ratio_den: 2,
            number_type: scoretk_core::model::TupletNumberType::Number,
            bracket: None,
            placement: None,
            user_p1: Default::default(),
            user_p2: Default::default(),
            autoplace: true,
            hooks: 1,
            first: true,
            last: true,
        }];
        let after = rest(1, 0, 320, 480);
        let events = vec![(SP, &triplet), (2 * SP, &after)];
        assert_eq!(plan_voice_offsets(&events), vec![false, true]);
    }

    #[test]
    fn full_measure_rest_is_centred_and_mmrest_is_a_bar() {
        let spec = PageSpec {
            printable_width: 1000 * SP,
            ..PageSpec::default()
        };
        let mut rest = atom(4);
        rest.events = vec![Atom {
            x: 4 * SP,
            kind: AtomKind::Rest {
                duration: 2,
                dots: 0,
                measure: true,
            },
            chord: None,
            voice: 0,
            measure: 0,
            beams: 0,
            beam_mode: BeamMode::Auto,
            beam_start: false,
            beam_dir: None,
            grace: false,
            ..Default::default()
        }];
        rest.width = 40 * SP;
        let list = page(&[rest.clone()], &spec, 0);
        let glyph = list
            .items
            .iter()
            .find(|item| item.kind == ItemKind::Rest)
            .unwrap();
        let (x0, _, x1, _) = glyph.bbox(&list).unwrap();
        let bar = list
            .items
            .iter()
            .find(|item| item.kind == ItemKind::BarLine)
            .unwrap()
            .origin()
            .0;
        // With no header, `getMeasureStartEndPos` starts the free space at
        // the measure's left edge, not at `rest.x - barNoteDistance`.
        assert!(
            ((x0 + x1) / 2 - (spec.margin_left + bar) / 2).abs() <= SP / 10,
            "measure rest is not centred in its measure"
        );
        // An MMRest is drawn as a centred bar plus two vertical end strokes.
        rest.mm_rest_count = 3;
        let list = page(&[rest], &spec, 0);
        let bars: Vec<_> = list
            .items
            .iter()
            .filter(|item| item.kind == ItemKind::Rest)
            .collect();
        assert_eq!(bars.len(), 3);
        let Geometry::Rect { x, w, .. } = bars[0].geometry else {
            panic!("MMRest bar must be a rectangle");
        };
        assert!(w > 10 * SP, "the MMRest bar spans the measure");
        assert_eq!(
            x,
            spec.margin_left + 4 * SP - BAR_NOTE_DISTANCE + 5 * SP / 4
        );
    }

    #[test]
    fn measure_number_follows_numbering_not_the_source_index() {
        // `Measure::no() + 1` (`measurelayout.cpp:1327`): a measure excluded
        // from numbering (the anacrusis) does not consume a number, so the
        // witness's second system is "10" although its source index is 10.
        let spec = PageSpec {
            printable_width: 1000 * SP,
            ..PageSpec::default()
        };
        let mut measure = atom(4);
        measure.number = 10;
        measure.numbering = 9;
        measure.width = 40 * SP;
        let list = page(&[measure], &spec, 0);
        let mut digits: Vec<(i32, char)> = list
            .items
            .iter()
            .filter_map(|item| match item.geometry {
                Geometry::Text { codepoint, x, .. } => {
                    Some((x, char::from_u32(u32::from(codepoint)).unwrap_or('?')))
                }
                _ => None,
            })
            .collect();
        digits.sort();
        let text: String = digits.iter().map(|(_, character)| *character).collect();
        assert_eq!(text, "10", "the anacrusis must not consume a number");
    }

    #[test]
    fn negative_measure_number_is_drawn_with_its_sign() {
        // A negative `Measure::noOffset` makes `Measure::no() + 1` negative;
        // the label is still that value, not a wrapped `usize`.
        let spec = PageSpec {
            printable_width: 1000 * SP,
            ..PageSpec::default()
        };
        let mut measure = atom(4);
        measure.numbering = -3;
        measure.width = 40 * SP;
        let list = page(&[measure], &spec, 0);
        let mut digits: Vec<(i32, char)> = list
            .items
            .iter()
            .filter_map(|item| match item.geometry {
                Geometry::Text { codepoint, x, .. } => {
                    Some((x, char::from_u32(u32::from(codepoint)).unwrap_or('?')))
                }
                _ => None,
            })
            .collect();
        digits.sort();
        let text: String = digits.iter().map(|(_, character)| *character).collect();
        assert_eq!(text, "-2");
    }

    #[test]
    fn measure_number_font_style_follows_the_style() {
        // `measureNumberFontStyle` (`styledef.cpp:1214`, 4.7.4 default
        // italic): bit 1 of the FontStyle mask.
        let mut measure = atom(4);
        measure.number = 10;
        measure.numbering = 9;
        measure.width = 40 * SP;
        let italic_flags = |spec: &PageSpec| {
            let list = page(&[measure.clone()], spec, 0);
            list.items
                .iter()
                .filter_map(|item| match item.geometry {
                    Geometry::Text {
                        codepoint, italic, ..
                    } if char::from_u32(u32::from(codepoint))
                        .is_some_and(|c| c.is_ascii_digit()) =>
                    {
                        Some(italic)
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let spec = PageSpec {
            printable_width: 1000 * SP,
            ..PageSpec::default()
        };
        assert_eq!(italic_flags(&spec), vec![true, true]); // "10"
        let mut plain = spec;
        plain.measure_number_font_italic = false;
        assert_eq!(italic_flags(&plain), vec![false, false]);
    }

    #[test]
    fn irregular_system_start_shifts_number_to_next_measure() {
        // Port of Measure::showsMeasureNumber / MeasureLayout
        // (measure.cpp, measurelayout.cpp:1327): an irregular measure is
        // excluded from numbering and does not display a number. When it opens
        // a system, the system-start number is shown at the first *numbered*
        // measure's x, not above the irregular pickup.
        let spec = PageSpec {
            printable_width: 1000 * SP,
            ..PageSpec::default()
        };
        let mut pickup = atom(4);
        pickup.number = 20;
        pickup.numbering = 20;
        pickup.exclude_from_numbering = true;
        pickup.width = 20 * SP;
        pickup.spring = 20 * 1024;
        let pickup_width = pickup.width;

        let mut real = atom(4);
        real.number = 21;
        real.numbering = 20; // same numbering: the pickup consumed no number
        real.exclude_from_numbering = false;
        real.width = 40 * SP;
        real.spring = 40 * 1024;

        let list = page(&[pickup, real], &spec, 0);
        let mut digits: Vec<(i32, i32, char)> = list
            .items
            .iter()
            .filter_map(|item| match item.geometry {
                Geometry::Text {
                    codepoint, x, y, ..
                } => Some((x, y, char::from_u32(u32::from(codepoint)).unwrap_or('?'))),
                _ => None,
            })
            .collect();
        digits.sort();
        let text: String = digits.iter().map(|(_, _, c)| *c).collect();
        assert_eq!(text, "21", "number belongs to the real measure");

        let left = spec.margin_left;
        let first_x = digits[0].0;
        // The irregular pickup occupies at least its natural width; the number
        // must be anchored at the second measure, not at the system left edge.
        assert!(
            first_x > left + pickup_width / 2,
            "number must sit over the numbered measure, not the irregular pickup: x={first_x}, left={left}, pickup_width={pickup_width}"
        );
    }

    #[test]
    fn irregular_at_nonfirst_system_start_places_number_on_next() {
        // Same rule at a later system (the reported case: "Strophe 2/3/4/5").
        let spec = PageSpec {
            printable_width: 200 * SP,
            ..PageSpec::default()
        };
        let mut m1 = atom(4);
        m1.number = 1;
        m1.numbering = 0;
        m1.width = 40 * SP;
        m1.spring = 40 * 1024;
        m1.line_break = true;

        let mut pickup = atom(4);
        pickup.number = 20;
        pickup.numbering = 19;
        pickup.exclude_from_numbering = true;
        pickup.width = 20 * SP;
        pickup.spring = 20 * 1024;
        let pickup_width = pickup.width;

        let mut real = atom(4);
        real.number = 21;
        real.numbering = 19; // pickup did not consume a number
        real.exclude_from_numbering = false;
        real.width = 40 * SP;
        real.spring = 40 * 1024;

        let list = page(&[m1, pickup, real], &spec, 0);
        let mut digits: Vec<(i32, i32, char)> = list
            .items
            .iter()
            .filter_map(|item| match item.geometry {
                Geometry::Text {
                    codepoint, x, y, ..
                } => Some((x, y, char::from_u32(u32::from(codepoint)).unwrap_or('?'))),
                _ => None,
            })
            .collect();
        digits.sort_by_key(|(x, y, _)| (*y, *x));
        // No "1" (showMeasureNumberOne false) and no number on the irregular
        // pickup itself; only "20" on the real measure of system 2.
        let text: String = digits.iter().map(|(_, _, c)| *c).collect();
        assert_eq!(text, "20", "only the numbered measure carries the number");

        let left = spec.margin_left;
        let number_x = digits[0].0;
        assert!(
            number_x > left + pickup_width / 2,
            "system-2 number must be over the real measure: x={number_x}, left={left}"
        );
    }

    #[test]
    fn mmrest_number_is_drawn_centred_above_the_bar() {
        // `TLayout::layoutMMRest` (tlayout.cpp:3981-3988) builds the digit
        // symbols from the measure's `mmRestCount`; `MMRest::numberPos`
        // (`src/engraving/dom/mmrest.cpp:82-98`) centres them on the bar and
        // puts their ink centre `mmRestNumberPos` (-0.5 sp) above the item's
        // middle-line origin. Leland's `timeSig0..9` are in the embedded
        // subset, so nothing is dropped by `DisplayList::glyph`.
        let spec = PageSpec {
            printable_width: 1000 * SP,
            ..PageSpec::default()
        };
        let mut rest = atom(4);
        rest.events = vec![Atom {
            x: 4 * SP,
            kind: AtomKind::Rest {
                duration: 2,
                dots: 0,
                measure: true,
            },
            chord: None,
            voice: 0,
            measure: 0,
            beams: 0,
            beam_mode: BeamMode::Auto,
            beam_start: false,
            beam_dir: None,
            grace: false,
            ..Default::default()
        }];
        rest.width = 40 * SP;
        rest.mm_rest_count = 30;
        let list = page(&[rest], &spec, 0);
        let digits: Vec<_> = list
            .items
            .iter()
            .filter(|item| {
                list.glyph_name(item)
                    .is_some_and(|name| name.starts_with("timeSig"))
            })
            .collect();
        assert_eq!(digits.len(), 2, "the MMRest number must be engraved");
        assert_eq!(list.glyph_name(digits[0]), Some("timeSig3"));
        assert_eq!(list.glyph_name(digits[1]), Some("timeSig0"));
        let bar = list
            .items
            .iter()
            .find(|item| item.kind == ItemKind::Rest)
            .unwrap();
        let Geometry::Rect { x, y, w, .. } = bar.geometry else {
            panic!("MMRest bar must be a rectangle");
        };
        let digit_boxes: Vec<_> = digits
            .iter()
            .map(|item| item.bbox(&list).unwrap())
            .collect();
        let ink_left = digit_boxes[0].0;
        let ink_right = digit_boxes[1].2;
        let ink_top = digit_boxes.iter().map(|b| b.1).min().unwrap();
        let ink_bottom = digit_boxes.iter().map(|b| b.3).max().unwrap();
        assert!(
            (((ink_left + ink_right) / 2) - (x + w / 2)).abs() <= SP / 10,
            "the number must be centred on the MMRest bar"
        );
        let middle_line = y + 7 * SP / 20;
        // `numberPos()` is the glyph run's *origin*: its ink centre is half a
        // digit height below that origin (`mmrest.cpp:69-72`).
        let expected = middle_line - 2 * SP - SP / 2 - time_sig_rect(30).1 / 2;
        assert!(
            (((ink_top + ink_bottom) / 2) - expected).abs() <= SP / 10,
            "the number's ink centre must sit at mmRestNumberPos above the middle line (centre {}, expected {}, boxes {:?})",
            (ink_top + ink_bottom) / 2,
            expected,
            digit_boxes
        );
    }

    #[test]
    fn mmrest_number_interrupts_the_bar_when_it_overlaps() {
        // `mmRestNumberMaskHBar` (`tdraw.cpp:2288-2296`): a score may put the
        // number on the bar (`mmRestNumberPos` >= 2 sp here); the bar is then
        // two strokes with a gap around the digits. The default -0.5 sp
        // leaves the bar whole.
        let spec = PageSpec {
            printable_width: 1000 * SP,
            mm_rest_number_pos: 2 * SP,
            ..PageSpec::default()
        };
        let mut rest = atom(4);
        rest.events = vec![Atom {
            x: 4 * SP,
            kind: AtomKind::Rest {
                duration: 2,
                dots: 0,
                measure: true,
            },
            ..Atom::at_segment(
                0,
                AtomKind::Rest {
                    duration: 2,
                    dots: 0,
                    measure: true,
                },
                0,
            )
        }];
        rest.width = 40 * SP;
        rest.mm_rest_count = 4;
        let list = page(&[rest], &spec, 0);
        let bars: Vec<_> = list
            .items
            .iter()
            .filter(|item| item.kind == ItemKind::Rest)
            .collect();
        assert_eq!(bars.len(), 4, "two bar strokes plus two end strokes");
        let Geometry::Rect {
            x: first_x,
            w: first_w,
            ..
        } = bars[0].geometry
        else {
            panic!("MMRest bar must be a rectangle");
        };
        let Geometry::Rect { x: second_x, .. } = bars[1].geometry else {
            panic!("MMRest bar must be a rectangle");
        };
        assert!(
            first_x + first_w < second_x,
            "the bar must clear the number"
        );
    }

    #[test]
    fn mmrest_range_hidden_when_style_disables_it() {
        // The Magnificat mss sets `mmRestShowMeasureNumberRange` to 0 and the
        // MuseScore 4.7.4 PDF shows no "[1-30]" range: the range is only drawn
        // when the style enables it (`MeasureLayout::layoutMMRestRange`).
        let spec = PageSpec {
            printable_width: 1000 * SP,
            mm_rest_show_measure_number_range: false,
            ..PageSpec::default()
        };
        let mut rest = atom(4);
        rest.numbering = 0;
        rest.events = vec![Atom::at_segment(
            0,
            AtomKind::Rest {
                duration: 2,
                dots: 0,
                measure: true,
            },
            0,
        )];
        rest.width = 40 * SP;
        rest.mm_rest_count = 30;
        let list = page(&[rest], &spec, 0);
        let has_range_text = list.items.iter().any(|item| {
            matches!(
                item.geometry,
                Geometry::Text { y, .. } if y > STAFF_HEIGHT
            )
        });
        assert!(
            !has_range_text,
            "mmRest range must not be drawn when mmRestShowMeasureNumberRange is 0"
        );
    }

    #[test]
    fn mmrest_range_is_written_below_the_staff() {
        // `MeasureLayout::layoutMMRestRange` (`measurelayout.cpp:1352-1395`):
        // the covered measures are written `first–last` (en dash) in the 8 pt
        // range style, centred on the bar and placed below the staff
        // (`mmRestRangeVPlacement` BELOW, `styledef.cpp:1261`), when
        // `mmRestShowMeasureNumberRange` is on.
        let spec = PageSpec {
            printable_width: 1000 * SP,
            mm_rest_show_measure_number_range: true,
            ..PageSpec::default()
        };
        let mut rest = atom(4);
        // An anacrusis before the rest is excluded from numbering.
        rest.numbering = 0;
        rest.events = vec![Atom {
            x: 4 * SP,
            kind: AtomKind::Rest {
                duration: 2,
                dots: 0,
                measure: true,
            },
            ..Atom::at_segment(
                0,
                AtomKind::Rest {
                    duration: 2,
                    dots: 0,
                    measure: true,
                },
                0,
            )
        }];
        rest.width = 40 * SP;
        rest.mm_rest_count = 3;
        let list = page(&[rest], &spec, 0);
        let mut range: Vec<(i32, i32, char)> = list
            .items
            .iter()
            .filter_map(|item| match item.geometry {
                Geometry::Text {
                    codepoint,
                    x,
                    y,
                    italic,
                    ..
                } if y > STAFF_HEIGHT => {
                    assert!(italic, "mmRestRangeFontStyle is italic");
                    Some((x, y, char::from_u32(u32::from(codepoint)).unwrap_or('?')))
                }
                _ => None,
            })
            .collect();
        range.sort();
        let text: String = range.iter().map(|(_, _, character)| *character).collect();
        assert_eq!(
            text, "[1–3]",
            "the range is first–last measure numbers, bracketed by default"
        );
        let baseline = range[0].1;
        assert!(
            baseline > STAFF_HEIGHT + MM_REST_RANGE_POS_BELOW,
            "the range baseline sits below the staff and its position"
        );
        let bar = list
            .items
            .iter()
            .find(|item| item.kind == ItemKind::Rest)
            .and_then(|item| item.bbox(&list))
            .unwrap();
        let ink_left = range[0].0;
        let ink_right = range[range.len() - 1].0;
        assert!(
            ink_left >= bar.0 && ink_right <= bar.2,
            "the range stays inside the MMRest bar: {bar:?} vs {ink_left}..{ink_right}"
        );
        let centre = (ink_left + ink_right) / 2;
        assert!(
            (centre - (bar.0 + bar.2) / 2).abs() <= SP / 2,
            "the range is centred on the bar: {centre} vs {}",
            (bar.0 + bar.2) / 2
        );
    }

    #[test]
    fn full_measure_rest_starts_after_the_header() {
        // `MeasureLayout::getMeasureStartEndPos` (`measurelayout.cpp:
        // 1396-1443`) centres a full-measure rest between the header's right
        // edge and the measure end. In measure 1 of the private score the
        // 12/8 signature used to touch the rest.
        let spec = PageSpec {
            printable_width: 1000 * SP,
            ..PageSpec::default()
        };
        let header_end = 8 * SP;
        let rest = Atom {
            x: header_end + 2 * SP,
            kind: AtomKind::Rest {
                duration: 2,
                dots: 0,
                measure: true,
            },
            ..Atom::at_segment(
                0,
                AtomKind::Rest {
                    duration: 2,
                    dots: 0,
                    measure: true,
                },
                0,
            )
        };
        let mut with_header = atom(4);
        with_header.events = vec![
            Atom::simple(
                SP,
                AtomKind::Clef {
                    name: "clefG",
                    clef: ClefType::G,
                    small: false,
                },
            ),
            Atom::simple(
                4 * SP,
                AtomKind::TimeSig {
                    numerator: 12,
                    denominator: 8,
                    time_type: scoretk_core::model::TimeSigType::Normal,
                },
            ),
            rest,
        ];
        with_header.width = 40 * SP;
        let list = page(&[with_header], &spec, 0);
        let rest = list
            .items
            .iter()
            .find(|item| item.kind == ItemKind::Rest)
            .unwrap();
        let (rest_left, _, rest_right, _) = rest.bbox(&list).unwrap();
        let time_right = list
            .items
            .iter()
            .filter(|item| item.kind == ItemKind::TimeSig)
            .map(|item| item.bbox(&list).unwrap().2)
            .max()
            .unwrap();
        let bar = list
            .items
            .iter()
            .find(|item| item.kind == ItemKind::BarLine)
            .unwrap()
            .origin()
            .0;
        assert!(
            rest_left > time_right + SP / 4,
            "the rest must not touch the time signature: {rest_left} vs {time_right}"
        );
        assert!(
            ((rest_left + rest_right) / 2 - (spec.margin_left + header_end + bar) / 2).abs() < SP,
            "the rest is centred after the header"
        );
    }

    #[test]
    fn staff_lines_stop_at_the_last_bar_line() {
        // A short final system is left unstretched (`shouldBeJustified`,
        // `systemlayout.cpp:459-489`). Its staff lines must stop at the final
        // bar line, not run to the printable margin.
        let spec = PageSpec {
            printable_width: 1000 * SP,
            ..PageSpec::default()
        };
        let list = page(&[atom(4)], &spec, 0);
        let staff = list
            .items
            .iter()
            .find(|item| item.kind == ItemKind::StaffLine)
            .unwrap();
        let Geometry::Rect { x, w, .. } = staff.geometry else {
            panic!("staff line must be a rectangle");
        };
        let bars: Vec<_> = list
            .items
            .iter()
            .filter(|item| item.kind == ItemKind::BarLine)
            .collect();
        let last_bar = bars
            .last()
            .and_then(|item| match item.geometry {
                Geometry::Rect { x, w, .. } => Some(x + w),
                _ => None,
            })
            .unwrap();
        assert!(x + w < spec.margin_left + spec.printable_width);
        assert!((x + w - last_bar).abs() <= THICK_BARLINE_WIDTH);
    }

    #[test]
    fn high_note_gets_ledger_lines_only_outside_the_staff() {
        let spec = PageSpec::default();
        let inside = page(&[atom(4)], &spec, 0);
        assert_eq!(inside.count(ItemKind::LedgerLine), 0);
        let outside = page(&[atom(-2)], &spec, 0);
        assert_eq!(outside.count(ItemKind::LedgerLine), 1);
        let low = page(&[atom(12)], &spec, 0);
        assert_eq!(low.count(ItemKind::LedgerLine), 2);
    }

    #[test]
    fn page_count_and_empty_pages_are_stable() {
        let spec = PageSpec::default();
        let atoms: Vec<_> = (0..9).map(|i| atom(i % 8)).collect();
        assert_eq!(page_count(&atoms, &spec), 1);
        let many: Vec<_> = (0..200).map(|i| atom(i % 8)).collect();
        assert!(page_count(&many, &spec) >= 2);
        assert!(page(&atoms, &spec, 1).items.is_empty());
    }

    #[test]
    fn header_segments_and_first_note_do_not_overlap() {
        // Same spacing as the atoms stage; the test catches a regression of
        // the clef/key/time widths against the 4.7.4 style defaults. Values
        // follow the padding table: clef → key uses `clefKeyDistance` 0.75 sp,
        // key → time `keyTimesigDistance` 1.0 sp, time → first chord the
        // header exception `systemHeaderTimeSigDistance` 2.0 sp
        // (`paddingtable.cpp:124,147`, `horizontalspacing.cpp:1349-1354`).
        let spec = PageSpec::default();
        let style = HeaderStyle::from_page(&spec);
        let width = |name: &str| {
            let g = scoretk_smufl::glyph(name).unwrap();
            units_to_fixed(g.bbox[2] - g.bbox[0])
        };
        let clef_x = style.clef_left_margin;
        let key_x = clef_x + width("gClef") + style.clef_key_distance;
        let key_width = style.key_width(4, 4, crate::key_naturals::KeyNaturals::NONE, ClefType::G);
        let time_x = key_x + key_width + style.key_timesig_distance;
        let note_x = time_x + width("timeSig4") + style.system_header_time_sig_distance;
        let atom = MeasureAtom {
            number: 0,
            width: note_x + SEGMENT_WIDTH,
            spring: 1024,
            events: vec![
                Atom::simple(
                    clef_x,
                    AtomKind::Clef {
                        name: "gClef",
                        clef: ClefType::G,
                        small: false,
                    },
                ),
                Atom::simple(
                    key_x,
                    AtomKind::KeySig {
                        fifths: 4,
                        prev_fifths: 4,
                        naturals: crate::key_naturals::KeyNaturals::NONE,
                        clef: ClefType::G,
                    },
                ),
                Atom::simple(
                    time_x,
                    AtomKind::TimeSig {
                        numerator: 4,
                        denominator: 4,
                        time_type: scoretk_core::model::TimeSigType::Normal,
                    },
                ),
                Atom {
                    x: note_x,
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
            start_bar: crate::atoms::BarCode(1),
            end_bar: crate::atoms::BarCode(1),
            line_break: false,
            clef_name: "gClef",
            key_fifths: 0,
            mm_rest_count: 1,
            mm_rest_one: false,
            ..Default::default()
        };
        let list = page(&[atom], &spec, 0);
        let header: Vec<_> = list
            .items
            .iter()
            .filter(|item| {
                matches!(
                    item.kind,
                    ItemKind::Clef | ItemKind::Accidental | ItemKind::TimeSig | ItemKind::Notehead
                )
            })
            .collect();
        for (index, left) in header.iter().enumerate() {
            for right in header.iter().skip(index + 1) {
                let (ax0, ay0, ax1, ay1) = left.bbox(&list).unwrap();
                let (bx0, by0, bx1, by1) = right.bbox(&list).unwrap();
                let overlap_x = ax1.min(bx1) - ax0.max(bx0);
                let overlap_y = ay1.min(by1) - ay0.max(by0);
                assert!(
                    overlap_x <= 0 || overlap_y <= 0,
                    "{:?} and {:?} overlap by {overlap_x},{overlap_y}",
                    left.kind,
                    right.kind
                );
            }
        }
    }

    #[test]
    fn accidental_bbox_is_left_of_its_notehead() {
        // `accidentalslayout.cpp:286-305`: the accidental must clear the head
        // by `accidentalDistance` (0.25 sp). A regression here used to put the
        // sharp 3.5 sp to the left, i.e. after the preceding notehead.
        let atom = MeasureAtom {
            number: 0,
            width: 8 * SEGMENT_WIDTH,
            spring: 1024,
            events: vec![Atom {
                x: 4 * SP,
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
                        accidental: Some("accidentalSharp"),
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
            }],
            start_bar: crate::atoms::BarCode(1),
            end_bar: crate::atoms::BarCode(1),
            line_break: false,
            clef_name: "gClef",
            key_fifths: 0,
            mm_rest_count: 1,
            mm_rest_one: false,
            ..Default::default()
        };
        let list = page(&[atom], &PageSpec::default(), 0);
        let accidental = list
            .items
            .iter()
            .find(|item| item.kind == ItemKind::Accidental)
            .unwrap();
        let head = list
            .items
            .iter()
            .find(|item| item.kind == ItemKind::Notehead)
            .unwrap();
        let (ax0, _, ax1, _) = accidental.bbox(&list).unwrap();
        let (hx0, _, hx1, _) = head.bbox(&list).unwrap();
        assert!(
            ax1 <= hx0,
            "accidental bbox {ax0}..{ax1} overlaps head {hx0}..{hx1}"
        );
        assert_eq!(hx0 - ax1, ACCIDENTAL_DISTANCE);
        // The accidental is emitted before its head in the display list.
        let accidental_index = list
            .items
            .iter()
            .position(|item| item.kind == ItemKind::Accidental)
            .unwrap();
        let head_index = list
            .items
            .iter()
            .position(|item| item.kind == ItemKind::Notehead)
            .unwrap();
        assert!(accidental_index < head_index);
    }

    #[test]
    fn an_augmentation_dot_clears_the_following_notehead() {
        // `chordlayout.cpp:2490-2562` (`placeDots`) and `paddingtable.cpp:94`
        // (`dotNoteDistance`, `dotDotDistance`): the dot sits after the head
        // and must not overlap the next segment's head.
        let first = atom(4);
        let mut second = atom(4);
        second.events[0].x = 8 * SP;
        second.events[0].chord.as_mut().unwrap().dots = 1;
        let mut atom = first;
        atom.events[0].chord.as_mut().unwrap().dots = 1;
        let list = page(&[atom, second], &PageSpec::default(), 0);
        let dots: Vec<_> = list
            .items
            .iter()
            .filter(|item| item.kind == ItemKind::Dot)
            .collect();
        assert_eq!(dots.len(), 2);
        let dot = dots[0].bbox(&list).unwrap();
        let heads: Vec<_> = list
            .items
            .iter()
            .filter(|item| item.kind == ItemKind::Notehead)
            .collect();
        for head in &heads[1..] {
            let box_head = head.bbox(&list).unwrap();
            let overlap_x = dot.2.min(box_head.2) - dot.0.max(box_head.0);
            let overlap_y = dot.3.min(box_head.3) - dot.1.max(box_head.1);
            assert!(
                overlap_x <= 0 || overlap_y <= 0,
                "dot overlaps the next head by {overlap_x},{overlap_y}"
            );
        }
    }

    #[test]
    fn seconds_heads_do_not_overlap_after_mirroring() {
        // `layoutChords2` (`chordlayout.cpp:2316-2415`) mirrors a head on the
        // same or an adjacent step. Three `moonlight` pairs overlapped by
        // 0.3 sp because the mirror used the glyph's right bearing instead
        // of its full width.
        let mut atom = atom(4);
        let mut second = atom.events[0].chord.as_ref().unwrap().notes[0].clone();
        second.line = 5;
        atom.events[0].chord.as_mut().unwrap().notes.push(second);
        let list = page(&[atom], &PageSpec::default(), 0);
        let heads: Vec<_> = list
            .items
            .iter()
            .filter(|item| item.kind == ItemKind::Notehead)
            .collect();
        assert_eq!(heads.len(), 2);
        let boxes: Vec<_> = heads.iter().map(|head| head.bbox(&list).unwrap()).collect();
        let overlap_x = boxes[0].2.min(boxes[1].2) - boxes[0].0.max(boxes[1].0);
        let overlap_y = boxes[0].3.min(boxes[1].3) - boxes[0].1.max(boxes[1].1);
        // The two heads share the stem, and only the stem
        // (`chordlayout.cpp:2710-2741`).
        assert!(
            overlap_x <= Strokes::default().stem_width || overlap_y <= 0,
            "mirrored seconds overlap by {overlap_x},{overlap_y}"
        );
    }

    #[test]
    fn an_explicit_beam_extends_both_stems_to_its_centre() {
        // `beamlayout.cpp:1262-1307`: a beam anchored by `<Beam>` extends
        // each stem to the beam line; the beam is drawn around that line
        // (`tdraw.cpp:920-936`) with `beamWidth` thickness.
        let mut first = atom(6);
        let mut second = atom(6);
        first.events[0].beams = 1;
        first.events[0].beam_start = true;
        second.events[0].beams = 1;
        first.events[0].x = 4 * SP;
        second.events[0].x = 12 * SP;
        let mut score_atoms = vec![first, second];
        score_atoms[1].events[0].x = 12 * SP;
        let list = page(&score_atoms, &PageSpec::default(), 0);
        assert_eq!(list.count(ItemKind::Beam), 1);
        let beam = list
            .items
            .iter()
            .find(|item| item.kind == ItemKind::Beam)
            .unwrap();
        let Geometry::Beam { y1, y2, width, .. } = beam.geometry else {
            panic!("beam must be a slanted rectangle");
        };
        assert_eq!(width, Strokes::default().beam_width);
        // The notes are level, so the beam is horizontal and sits above the
        // staff (up stem) with its centre on the stem tips.
        assert_eq!(y1, y2);
        let stems: Vec<_> = list
            .items
            .iter()
            .filter(|item| item.kind == ItemKind::Stem)
            .collect();
        assert_eq!(stems.len(), 2);
        for stem in stems {
            let Geometry::Rect { y, h, .. } = stem.geometry else {
                panic!("stem must be a rectangle");
            };
            assert_eq!(y, y1 + Strokes::default().beam_width / 2);
            assert!(h > 0);
        }
        // The slur anchor needs the ends of the drawn beam (`slurPos`,
        // `slurtielayout.cpp:459-462, 1400-1426`): the first chord is the
        // group's first element, the second its last.
        let events: Vec<(i32, &Atom)> = score_atoms
            .iter()
            .flat_map(|measure| measure.events.iter().map(|event| (event.x, event)))
            .collect();
        let plan = plan_beams(&events, 0, 1024, false, Strokes::default());
        assert_eq!(
            plan.beam_ends,
            vec![Some((true, false)), Some((false, true))]
        );
    }

    #[test]
    fn every_beamed_stem_end_lies_on_its_beam_line() {
        // Geometric guard for `Beam-CrossM1`: `tdraw.cpp:920-936` draws the
        // slab symmetrically around the beam segment, and
        // `beamlayout.cpp:1262-1307` extends every stem to that segment. A
        // stem that stops short (or overshoots) used to be invisible at page
        // scale; here the far end must sit on the interpolated centre line.
        let lines = [6, 5, 4, 5, 3, 5, 3, 4, 6];
        let mut atoms: Vec<_> = lines.iter().map(|&line| atom(line)).collect();
        for (index, measure) in atoms.iter_mut().enumerate() {
            measure.events[0].beams = 1;
            measure.events[0].beam_dir = Some(StemDirection::Up);
            if index == 0 || index == 5 {
                measure.events[0].beam_start = true;
            }
        }
        // One wide system: every stem on the page belongs to one of the two
        // groups, so the x-interval test cannot pick up an unrelated stem.
        let spec = PageSpec {
            printable_width: 1000 * SP,
            ..PageSpec::default()
        };
        let list = page(&atoms, &spec, 0);
        let beams: Vec<_> = list
            .items
            .iter()
            .filter(|item| item.kind == ItemKind::Beam)
            .collect();
        assert_eq!(beams.len(), 2, "one slab per explicit beam group");
        let stems: Vec<_> = list
            .items
            .iter()
            .filter(|item| item.kind == ItemKind::Stem)
            .collect();
        assert_eq!(stems.len(), lines.len());
        for beam in beams {
            let Geometry::Beam {
                x1,
                y1,
                x2,
                y2,
                width,
            } = beam.geometry
            else {
                panic!("beam must be a slanted rectangle");
            };
            let mut ends = 0;
            let mut lo = i32::MAX;
            let mut hi = i32::MIN;
            for stem in &stems {
                let Geometry::Rect { x, y, w, h } = stem.geometry else {
                    panic!("stem must be a rectangle");
                };
                let centre = x + w / 2;
                if centre < x1 - 64 || centre > x2 + 64 {
                    continue;
                }
                ends += 1;
                lo = lo.min(centre);
                hi = hi.max(centre);
                let expected = y1
                    + width / 2
                    + (i64::from(y2 - y1) * i64::from(centre - x1) / i64::from(x2 - x1)) as i32;
                // Up stems end at the top of the rectangle; down stems at
                // its bottom. Tolerance is 1/16 sp for integer rounding.
                let far_end = y.min(y + h);
                assert!(
                    (far_end - expected).abs() <= 64,
                    "stem far end {far_end} is off the beam line {expected}"
                );
            }
            assert!(ends >= 2, "a beam must cover at least two stems");
            // The slab starts and ends on the outermost stems (within half a
            // stem width), not on their notehead origins.
            assert!((x1 - lo).abs() <= 64, "beam start {x1} vs stem {lo}");
            assert!((x2 - hi).abs() <= 64, "beam end {x2} vs stem {hi}");
        }
    }

    #[test]
    fn an_explicit_down_beam_extends_its_stems_below_the_heads() {
        // `Beam::layout1` (`beamlayout.cpp:169-199`) applies one direction to
        // the whole group. A `<Beam><StemDirection>down</StemDirection>` on
        // high notes used to anchor the slab *above* the heads while the
        // stems were drawn down: `far_end - note_y` was clamped to zero and
        // every stem disappeared at page scale (`moonlight`, 234 stems).
        let mut first = atom(0);
        let mut second = atom(1);
        for measure in [&mut first, &mut second] {
            measure.events[0].beams = 1;
            measure.events[0].beam_dir = Some(StemDirection::Down);
        }
        first.events[0].beam_start = true;
        let list = page(&[first, second], &PageSpec::default(), 0);
        assert_eq!(list.count(ItemKind::Beam), 1);
        let beam = list
            .items
            .iter()
            .find(|item| item.kind == ItemKind::Beam)
            .unwrap();
        let Geometry::Beam { y1, y2, .. } = beam.geometry else {
            panic!("beam must be a slanted rectangle");
        };
        assert!(y1 > 0 && y2 > 0, "a down beam sits below the top line");
        let stems: Vec<_> = list
            .items
            .iter()
            .filter(|item| item.kind == ItemKind::Stem)
            .collect();
        assert_eq!(stems.len(), 2);
        for stem in stems {
            let Geometry::Rect { y, h, .. } = stem.geometry else {
                panic!("stem must be a rectangle");
            };
            assert!(h > 0, "an explicit down beam must keep visible stems");
            assert!(y >= 0, "a down stem starts at (or below) the head");
        }
    }

    /// Top staff line of the only staff of a one-staff page, in page units.
    fn staff_top(list: &DisplayList) -> i32 {
        list.items
            .iter()
            .filter(|item| item.kind == ItemKind::StaffLine)
            .filter_map(|item| item.bbox(list))
            .map(|bbox| bbox.1)
            .min()
            .expect("staff lines")
    }

    #[test]
    fn a_beam_follows_the_whole_group_not_its_first_chord() {
        // `Beam::layout1` (`beamlayout.cpp:253-270`): an automatic beam takes
        // `ChordLayout::computeAutoStemDirection` over the sorted note
        // positions of *every* chord, not the first chord's own direction.
        // A4-D5-C5-B4 pairs to a net downward direction; following A4's up
        // stem lifted the slab 2.4 sp above the staff and widened the
        // Magnificat A-T gap by 1.65 sp.
        let lines = [5, 2, 3, 4];
        let mut atoms: Vec<_> = lines.iter().map(|&line| atom(line)).collect();
        for (index, measure) in atoms.iter_mut().enumerate() {
            measure.events[0].beams = 2;
            // The atoms pass already resolved each chord's own direction.
            measure.events[0].chord.as_mut().unwrap().stem_up =
                crate::atoms::auto_stem_up(&[lines[index]]);
            if index == 0 {
                measure.events[0].beam_start = true;
            }
        }
        let list = page(&atoms, &PageSpec::default(), 0);
        let top = staff_top(&list);
        let beams: Vec<_> = list
            .items
            .iter()
            .filter(|item| item.kind == ItemKind::Beam)
            .collect();
        assert!(!beams.is_empty());
        for beam in beams {
            let Geometry::Beam { y1, y2, .. } = beam.geometry else {
                panic!("beam must be a slanted rectangle");
            };
            assert!(
                y1 > top && y2 > top,
                "a net downward group keeps its beam below the top line: {y1}, {y2} vs {top}"
            );
        }
    }

    #[test]
    fn a_beam_from_the_middle_line_follows_its_lower_notes() {
        // The same rule with the first chord on the middle line (its own
        // automatic direction is down) and the rest below it: {4,5,6} nets
        // upward, so the slab must sit above the staff.
        let lines = [4, 5, 6];
        let mut atoms: Vec<_> = lines.iter().map(|&line| atom(line)).collect();
        for (index, measure) in atoms.iter_mut().enumerate() {
            measure.events[0].beams = 1;
            measure.events[0].chord.as_mut().unwrap().stem_up =
                crate::atoms::auto_stem_up(&[lines[index]]);
            if index == 0 {
                measure.events[0].beam_start = true;
            }
        }
        let list = page(&atoms, &PageSpec::default(), 0);
        let top = staff_top(&list);
        let beams: Vec<_> = list
            .items
            .iter()
            .filter(|item| item.kind == ItemKind::Beam)
            .collect();
        assert!(!beams.is_empty());
        for beam in beams {
            let Geometry::Beam { y1, y2, .. } = beam.geometry else {
                panic!("beam must be a slanted rectangle");
            };
            assert!(
                y1 < top && y2 < top,
                "a net upward group keeps its beam above the top line: {y1}, {y2} vs {top}"
            );
        }
    }

    #[test]
    fn a_beam_follows_the_voices_of_its_own_measure() {
        // `Measure::hasVoices(staffIdx, tick, len)` (`measure.cpp:2360-2419`)
        // never counts voice 0 but does count the group's own voice 1-3: the
        // first measure keeps its automatic up stems, the second is forced
        // down. The slab must follow, or the stems collapse to zero length.
        let voice_measure = |voice: u32| {
            let mut measure = atom(8);
            measure.events[0].beams = 1;
            measure.events[0].beam_start = true;
            measure.events[0].voice = voice;
            measure.events[0].ticks = 240;
            let mut second = measure.events[0].clone();
            second.x = 12 * SP;
            second.tick = 240;
            second.beam_start = false;
            measure.events.push(second);
            measure.width = 20 * SP;
            measure
        };
        let mut atoms = [voice_measure(0), voice_measure(1)];
        for event in &mut atoms[1].events {
            event.measure = 1;
        }
        let spec = PageSpec {
            printable_width: 1000 * SP,
            ..PageSpec::default()
        };
        let list = page(&atoms, &spec, 0);
        assert_eq!(list.count(ItemKind::Beam), 2);
        let stems: Vec<_> = list
            .items
            .iter()
            .filter(|item| item.kind == ItemKind::Stem)
            .collect();
        assert_eq!(stems.len(), 4);
        for (index, stem) in stems.iter().enumerate() {
            let Geometry::Rect { y, h, .. } = stem.geometry else {
                panic!("stem must be a rectangle");
            };
            assert!(h > 0, "both voices must keep visible stems");
            assert_eq!(
                y < spec.margin_top + spec.staff_upper_border + 8 * HALF_SP,
                index < 2,
                "voice 0 stems up, voice 1 stems down"
            );
        }
    }

    /// An eighth on `line` for the beam direction tests.
    fn beam_event(line: i32, voice: u32, measure: usize, tick: i32) -> Atom {
        let mut event = atom(line).events.remove(0);
        event.voice = voice;
        event.measure = measure;
        event.tick = tick;
        event.ticks = 240;
        event.beams = 1;
        event.beam_mode = BeamMode::Auto;
        event.beam_start = false;
        // `atom` always points up; a mismatch would read as a custom stem.
        let chord = event.chord.as_mut().unwrap();
        chord.stem_up = crate::atoms::auto_stem_up(&[line]);
        event
    }

    /// Stem directions (`true` is up) planned for `events`.
    fn planned_up(events: &[Atom]) -> Vec<Option<bool>> {
        let events: Vec<(i32, &Atom)> = events
            .iter()
            .enumerate()
            .map(|(index, event)| (index as i32 * 4 * SP, event))
            .collect();
        let plan = plan_beams(&events, 0, 1024, false, Strokes::default());
        plan.stems.iter().map(|stem| stem.map(|s| s.0)).collect()
    }

    #[test]
    fn beam_direction_ignores_voices_of_other_measures_and_times() {
        // High notes: automatically stems down, up when voices force parity.
        let group = |second: Atom| {
            let mut first = beam_event(0, 0, 0, 0);
            first.beam_start = true;
            [first, beam_event(0, 0, 0, 240), second]
        };
        let other_measure = group(beam_event(0, 1, 1, 0));
        assert_eq!(planned_up(&other_measure)[..2], [Some(false); 2]);
        let same_time = group(beam_event(0, 1, 0, 0));
        assert_eq!(planned_up(&same_time)[..2], [Some(true); 2]);
        let other_time = group(beam_event(0, 1, 0, 480));
        assert_eq!(planned_up(&other_time)[..2], [Some(false); 2]);
    }

    #[test]
    fn a_beam_across_a_barline_only_looks_at_its_first_measure() {
        // `beamlayout.cpp:237-238` asks the measure of the first element.
        let group = |voice_measure: usize| {
            let mut first = beam_event(0, 0, 0, 1680);
            first.beam_start = true;
            let mut second = beam_event(0, 0, 1, 0);
            second.beam_mode = BeamMode::Mid;
            second.beam_explicit = true;
            [
                first,
                second,
                beam_event(0, 1, voice_measure, 1680 * (1 - voice_measure as i32)),
            ]
        };
        assert_eq!(planned_up(&group(0))[..2], [Some(true); 2]);
        assert_eq!(planned_up(&group(1))[..2], [Some(false); 2]);
    }

    #[test]
    fn vertical_geometry_uses_fixed_point_staff_spaces() {
        let spec = PageSpec::default();
        let list = page(&[atom(8)], &spec, 0);
        let head = list
            .items
            .iter()
            .find(|item| item.kind == ItemKind::Notehead)
            .unwrap();
        let (_, y) = head.origin();
        assert_eq!(y, spec.margin_top + spec.staff_upper_border + 8 * HALF_SP);
    }

    #[test]
    fn all_lyric_syllabics_break_beams() {
        // A syllable boundary (any lyric, not a melisma extension) breaks the
        // beam: Begin/Single and also Middle/End (a new syllable of the same
        // word). Only a note with no lyric at all continues a melisma.
        // Source: LilyPond lily/auto-beam-engraver.cc set_beaming breaks at a
        // lyric event.
        use scoretk_core::model::LyricsSyllabic::*;
        assert!(syllable_breaks_beam(Begin));
        assert!(syllable_breaks_beam(Single));
        assert!(syllable_breaks_beam(Middle));
        assert!(syllable_breaks_beam(End));
    }

    #[test]
    fn syllabic_break_on_middle_syllable_splits_beam() {
        // "ré"(Begin) + "son"(Middle) at beat 4: two eighths carrying two
        // syllables of the same word must not be beamed together.
        let events = [
            (0u8, BeamMode::Auto, false, 1usize, false, false), // quarter
            (1, BeamMode::Auto, false, 1, false, true),         // ré (Begin) - breaks
            (1, BeamMode::Auto, false, 1, false, true),         // son (Middle) - breaks
        ];
        assert_eq!(beamed_flags(&events), vec![false, false, false]);
    }

    #[test]
    fn named_entities_are_drawn_as_characters() {
        let glyphs = |text: &str| {
            let mut list = DisplayList::new(0);
            place_text(&mut list, text, 0, 0, 1024, false, 0, 1024);
            list.items
                .iter()
                .filter_map(|item| match item.geometry {
                    Geometry::Text { codepoint, .. } => Some(codepoint),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let encoded = glyphs("a &quot;b&quot; &amp; c");
        assert!(encoded.contains(&(b'"' as u16)), "the quotes must be drawn");
        assert!(
            encoded.contains(&(b'&' as u16)),
            "the ampersand must be drawn"
        );
        assert!(
            !encoded.contains(&(b'q' as u16)),
            "&quot; must not be spelled out"
        );
        assert_eq!(encoded, glyphs("a \"b\" & c"));
    }
}
