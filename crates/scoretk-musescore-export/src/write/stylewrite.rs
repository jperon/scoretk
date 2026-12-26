// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/style/style.cpp` (`MStyle::save`) et des noms de
// `<Style>` de `engraving/style/styledef.cpp` de MuseScore Studio, Copyright
// (C) MuseScore Limited and others, modifié (réécrit en Rust) en 2026 :
// propriétés de `<Style>` restantes.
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

//! Remaining `<Style>` properties.
//!
//! Port of the `MStyle::save(xml, optimize)` loop
//! (`engraving/style/style.cpp:716-782`): with `optimize` it skips every value
//! equal to its default (`:725-727`), so only non-default values are written.
//! The property names and order follow `StyleDef::styleValues`
//! (`engraving/style/styledef.cpp`). This module only writes the keys that
//! [`super::staffwrite::write_style`] does not handle.

use scoretk_core::model::{Placement, StyleSettings};

use crate::text::number;
use crate::xmlwriter::XmlWriter;

/// Writes the `<Style>` properties still missing from `staffwrite::write_style`.
///
/// The comparison defaults are [`StyleSettings::for_version`]`(4)`: the writer
/// emits `<museScore version="4.70">` (`writer.rs:37`, `container.rs:99`) and
/// the 4.x reader starts from `for_version(version.major())` =
/// `for_version(4)` (`read4xx/mod.rs:280`). A value equal to that default is
/// omitted, as `MStyle::save` does with `optimize` (`style/style.cpp:725-727`).
///
/// `musicalTextFont` is deliberately not written: the model keeps only
/// `musical_text_font_is_leland` (`style.rs:270,628-630`), and the other font
/// names (`MScore Text`, `Bravura Text`…) are not recoverable from it.
/// `musicalSymbolFont` is not rewritten either (a loss predating this batch):
/// only `musical_symbol_font_is_leland` is kept.
pub(crate) fn write_style_properties(xml: &mut XmlWriter, style: &StyleSettings) {
    let defaults = StyleSettings::for_version(4);

    // `styledef.cpp:43`.
    number_if_changed(
        xml,
        "pagePrintableWidth",
        style.page_printable_width_in,
        defaults.page_printable_width_in,
    );
    // `styledef.cpp:483-487`.
    bool_if_changed(
        xml,
        "genCourtesyTimesig",
        style.gen_courtesy_timesig,
        defaults.gen_courtesy_timesig,
    );
    bool_if_changed(
        xml,
        "genCourtesyKeysig",
        style.gen_courtesy_keysig,
        defaults.gen_courtesy_keysig,
    );
    bool_if_changed(
        xml,
        "genCourtesyClef",
        style.gen_courtesy_clef,
        defaults.gen_courtesy_clef,
    );
    int_if_changed(
        xml,
        "keySigCourtesyBarlineMode",
        style.keysig_courtesy_barline_mode,
        defaults.keysig_courtesy_barline_mode,
    );
    int_if_changed(
        xml,
        "timeSigCourtesyBarlineMode",
        style.timesig_courtesy_barline_mode,
        defaults.timesig_courtesy_barline_mode,
    );
    // `styledef.cpp:711-712`.
    int_if_changed(
        xml,
        "keySigNaturals",
        style.keysig_naturals.value(),
        defaults.keysig_naturals.value(),
    );
    bool_if_changed(
        xml,
        "keySigShowNaturalsChangingSharpsFlats",
        style.keysig_show_naturals_changing_sharps_flats,
        defaults.keysig_show_naturals_changing_sharps_flats,
    );
    // `styledef.cpp:52-59`.
    number_if_changed(
        xml,
        "staffUpperBorder",
        style.staff_upper_border_sp,
        defaults.staff_upper_border_sp,
    );
    number_if_changed(
        xml,
        "staffLowerBorder",
        style.staff_lower_border_sp,
        defaults.staff_lower_border_sp,
    );
    number_if_changed(
        xml,
        "staffDistance",
        style.staff_distance_sp,
        defaults.staff_distance_sp,
    );
    number_if_changed(
        xml,
        "instrumentNameOffset",
        style.instrument_name_offset_sp,
        defaults.instrument_name_offset_sp,
    );
    number_if_changed(
        xml,
        "akkoladeDistance",
        style.akkolade_distance_sp,
        defaults.akkolade_distance_sp,
    );
    number_if_changed(
        xml,
        "minSystemDistance",
        style.min_system_distance_sp,
        defaults.min_system_distance_sp,
    );
    number_if_changed(
        xml,
        "maxSystemDistance",
        style.max_system_distance_sp,
        defaults.max_system_distance_sp,
    );
    // `styledef.cpp:62-71`.
    bool_if_changed(
        xml,
        "enableVerticalSpread",
        style.enable_vertical_spread,
        defaults.enable_vertical_spread,
    );
    number_if_changed(
        xml,
        "spreadSystem",
        style.spread_system,
        defaults.spread_system,
    );
    number_if_changed(
        xml,
        "spreadSquareBracket",
        style.spread_square_bracket,
        defaults.spread_square_bracket,
    );
    number_if_changed(
        xml,
        "spreadCurlyBracket",
        style.spread_curly_bracket,
        defaults.spread_curly_bracket,
    );
    number_if_changed(
        xml,
        "minSystemSpread",
        style.min_system_spread_sp,
        defaults.min_system_spread_sp,
    );
    number_if_changed(
        xml,
        "maxSystemSpread",
        style.max_system_spread_sp,
        defaults.max_system_spread_sp,
    );
    number_if_changed(
        xml,
        "minStaffSpread",
        style.min_staff_spread_sp,
        defaults.min_staff_spread_sp,
    );
    number_if_changed(
        xml,
        "maxStaffSpread",
        style.max_staff_spread_sp,
        defaults.max_staff_spread_sp,
    );
    number_if_changed(
        xml,
        "maxAkkoladeDistance",
        style.max_akkolade_distance_sp,
        defaults.max_akkolade_distance_sp,
    );
    number_if_changed(
        xml,
        "maxPageFillSpread",
        style.max_page_fill_spread_sp,
        defaults.max_page_fill_spread_sp,
    );
    // `styledef.cpp:75-92`.
    point_if_changed(
        xml,
        "lyricsPosBelow",
        style.lyrics_pos_below_sp,
        defaults.lyrics_pos_below_sp,
    );
    number_if_changed(
        xml,
        "lyricsMinTopDistance",
        style.lyrics_min_top_distance_sp,
        defaults.lyrics_min_top_distance_sp,
    );
    number_if_changed(
        xml,
        "lyricsMinBottomDistance",
        style.lyrics_min_bottom_distance_sp,
        defaults.lyrics_min_bottom_distance_sp,
    );
    number_if_changed(
        xml,
        "lyricsMinDistance",
        style.lyrics_min_distance_sp,
        defaults.lyrics_min_distance_sp,
    );
    number_if_changed(
        xml,
        "lyricsLineHeight",
        style.lyrics_line_height,
        defaults.lyrics_line_height,
    );
    number_if_changed(
        xml,
        "lyricsDashMinLength",
        style.lyrics_dash_min_length_sp,
        defaults.lyrics_dash_min_length_sp,
    );
    number_if_changed(
        xml,
        "lyricsDashMaxLength",
        style.lyrics_dash_max_length_sp,
        defaults.lyrics_dash_max_length_sp,
    );
    bool_if_changed(
        xml,
        "lyricsDashForce",
        style.lyrics_dash_force,
        defaults.lyrics_dash_force,
    );
    number_if_changed(
        xml,
        "lyricsMelismaPad",
        style.lyrics_melisma_pad_sp,
        defaults.lyrics_melisma_pad_sp,
    );
    number_if_changed(
        xml,
        "lyricsDashPad",
        style.lyrics_dash_pad_sp,
        defaults.lyrics_dash_pad_sp,
    );
    number_if_changed(
        xml,
        "lyricsDashLineThickness",
        style.lyrics_dash_line_thickness_sp,
        defaults.lyrics_dash_line_thickness_sp,
    );
    number_if_changed(
        xml,
        "lyricsDashYposRatio",
        style.lyrics_dash_y_pos_ratio,
        defaults.lyrics_dash_y_pos_ratio,
    );
    // `styledef.cpp:140,143,186`.
    number_if_changed(
        xml,
        "systemFrameDistance",
        style.system_frame_distance_sp,
        defaults.system_frame_distance_sp,
    );
    number_if_changed(
        xml,
        "frameSystemDistance",
        style.frame_system_distance_sp,
        defaults.frame_system_distance_sp,
    );
    // `styledef.cpp:141-142`.
    number_if_changed(
        xml,
        "paddingToNotationAbove",
        style.padding_to_notation_above_sp,
        defaults.padding_to_notation_above_sp,
    );
    number_if_changed(
        xml,
        "paddingToNotationBelow",
        style.padding_to_notation_below_sp,
        defaults.padding_to_notation_below_sp,
    );
    number_if_changed(
        xml,
        "minMeasureWidth",
        style.min_measure_width_sp,
        defaults.min_measure_width_sp,
    );
    number_if_changed(
        xml,
        "systemHeaderTimeSigDistance",
        style.system_header_time_sig_distance_sp,
        defaults.system_header_time_sig_distance_sp,
    );
    // `styledef.cpp:144,147,149,174-183,185,253-254`.
    number_if_changed(xml, "barWidth", style.bar_width_sp, defaults.bar_width_sp);
    number_if_changed(
        xml,
        "clefLeftMargin",
        style.clef_left_margin_sp,
        defaults.clef_left_margin_sp,
    );
    number_if_changed(
        xml,
        "keysigLeftMargin",
        style.keysig_left_margin_sp,
        defaults.keysig_left_margin_sp,
    );
    number_if_changed(
        xml,
        "timesigLeftMargin",
        style.timesig_left_margin_sp,
        defaults.timesig_left_margin_sp,
    );
    number_if_changed(
        xml,
        "clefKeyRightMargin",
        style.clef_key_right_margin_sp,
        defaults.clef_key_right_margin_sp,
    );
    number_if_changed(
        xml,
        "clefKeyDistance",
        style.clef_key_distance_sp,
        defaults.clef_key_distance_sp,
    );
    number_if_changed(
        xml,
        "clefTimesigDistance",
        style.clef_timesig_distance_sp,
        defaults.clef_timesig_distance_sp,
    );
    number_if_changed(
        xml,
        "clefBarlineDistance",
        style.clef_barline_distance_sp,
        defaults.clef_barline_distance_sp,
    );
    number_if_changed(
        xml,
        "keyTimesigDistance",
        style.key_timesig_distance_sp,
        defaults.key_timesig_distance_sp,
    );
    number_if_changed(
        xml,
        "keysigAccidentalDistance",
        style.keysig_accidental_distance_sp,
        defaults.keysig_accidental_distance_sp,
    );
    number_if_changed(
        xml,
        "keysigNaturalDistance",
        style.keysig_natural_distance_sp,
        defaults.keysig_natural_distance_sp,
    );
    number_if_changed(
        xml,
        "endBarWidth",
        style.end_bar_width_sp,
        defaults.end_bar_width_sp,
    );
    number_if_changed(
        xml,
        "endBarDistance",
        style.end_bar_distance_sp,
        defaults.end_bar_distance_sp,
    );
    number_if_changed(
        xml,
        "doubleBarWidth",
        style.double_bar_width_sp,
        defaults.double_bar_width_sp,
    );
    number_if_changed(
        xml,
        "doubleBarDistance",
        style.double_bar_distance_sp,
        defaults.double_bar_distance_sp,
    );
    number_if_changed(
        xml,
        "repeatBarlineDotSeparation",
        style.repeat_barline_dot_separation_sp,
        defaults.repeat_barline_dot_separation_sp,
    );
    number_if_changed(
        xml,
        "systemHeaderDistance",
        style.system_header_distance_sp,
        defaults.system_header_distance_sp,
    );
    // `styledef.cpp:224-230,244,264,266`.
    number_if_changed(
        xml,
        "minNoteDistance",
        style.min_note_distance_sp,
        defaults.min_note_distance_sp,
    );
    number_if_changed(
        xml,
        "barNoteDistance",
        style.bar_note_distance_sp,
        defaults.bar_note_distance_sp,
    );
    // `styledef.cpp:576-578` (open-ended line margins).
    number_if_changed(
        xml,
        "headerToLineStartDistance",
        style.header_to_line_start_distance_sp,
        defaults.header_to_line_start_distance_sp,
    );
    number_if_changed(
        xml,
        "barlineToLineStartDistance",
        style.barline_to_line_start_distance_sp,
        defaults.barline_to_line_start_distance_sp,
    );
    number_if_changed(
        xml,
        "lineEndToBarlineDistance",
        style.line_end_to_barline_distance_sp,
        defaults.line_end_to_barline_distance_sp,
    );
    number_if_changed(
        xml,
        "barAccidentalDistance",
        style.bar_accidental_distance_sp,
        defaults.bar_accidental_distance_sp,
    );
    number_if_changed(
        xml,
        "noteBarDistance",
        style.note_bar_distance_sp,
        defaults.note_bar_distance_sp,
    );
    number_if_changed(
        xml,
        "spacingDensity",
        style.spacing_density,
        defaults.spacing_density,
    );
    number_if_changed(
        xml,
        "measureSpacing",
        style.measure_spacing,
        defaults.measure_spacing,
    );
    number_if_changed(
        xml,
        "accidentalDistance",
        style.accidental_distance_sp,
        defaults.accidental_distance_sp,
    );
    number_if_changed(
        xml,
        "accidentalNoteDistance",
        style.accidental_note_distance_sp,
        defaults.accidental_note_distance_sp,
    );
    number_if_changed(
        xml,
        "bracketedAccidentalPadding",
        style.bracketed_accidental_padding_sp,
        defaults.bracketed_accidental_padding_sp,
    );
    number_if_changed(
        xml,
        "dotNoteDistance",
        style.dot_note_distance_sp,
        defaults.dot_note_distance_sp,
    );
    number_if_changed(
        xml,
        "dotDotDistance",
        style.dot_dot_distance_sp,
        defaults.dot_dot_distance_sp,
    );
    // `styledef.cpp:217,237-239,258`.
    number_if_changed(
        xml,
        "stemWidth",
        style.stem_width_sp,
        defaults.stem_width_sp,
    );
    number_if_changed(
        xml,
        "staffLineWidth",
        style.staff_line_width_sp,
        defaults.staff_line_width_sp,
    );
    number_if_changed(
        xml,
        "ledgerLineWidth",
        style.ledger_line_width_sp,
        defaults.ledger_line_width_sp,
    );
    number_if_changed(
        xml,
        "ledgerLineLength",
        style.ledger_line_length_sp,
        defaults.ledger_line_length_sp,
    );
    // `styledef.cpp:551`.
    number_if_changed(
        xml,
        "arpeggioNoteDistance",
        style.arpeggio_note_distance_sp,
        defaults.arpeggio_note_distance_sp,
    );
    number_if_changed(
        xml,
        "beamWidth",
        style.beam_width_sp,
        defaults.beam_width_sp,
    );
    number_if_changed(
        xml,
        "beamMinLen",
        style.beam_min_len_sp,
        defaults.beam_min_len_sp,
    );
    // `styledef.cpp:257` (`useWideBeams`).
    bool_if_changed(
        xml,
        "useWideBeams",
        style.use_wide_beams,
        defaults.use_wide_beams,
    );
    // `styledef.cpp:288,562-563`.
    number_if_changed(
        xml,
        "hairpinLineWidth",
        style.hairpin_line_width_sp,
        defaults.hairpin_line_width_sp,
    );
    number_if_changed(
        xml,
        "slurEndWidth",
        style.slur_end_width_sp,
        defaults.slur_end_width_sp,
    );
    number_if_changed(
        xml,
        "slurMidWidth",
        style.slur_mid_width_sp,
        defaults.slur_mid_width_sp,
    );
    // `styledef.cpp:566-567`.
    number_if_changed(
        xml,
        "tieEndWidth",
        style.tie_end_width_sp,
        defaults.tie_end_width_sp,
    );
    number_if_changed(
        xml,
        "tieMidWidth",
        style.tie_mid_width_sp,
        defaults.tie_mid_width_sp,
    );
    // `styledef.cpp:580-582` (`MStyle::save`, `style/style.cpp:744-747`).
    text_if_changed(
        xml,
        "tiePlacementSingleNote",
        style.tie_placement_single_note.as_xml(),
        defaults.tie_placement_single_note.as_xml(),
    );
    text_if_changed(
        xml,
        "tiePlacementChord",
        style.tie_placement_chord.as_xml(),
        defaults.tie_placement_chord.as_xml(),
    );
    text_if_changed(
        xml,
        "tieDotsPlacement",
        style.tie_dots_placement.as_xml(),
        defaults.tie_dots_placement.as_xml(),
    );
    // `styledef.cpp:279,477`.
    number_if_changed(
        xml,
        "lastSystemFillLimit",
        style.last_system_fill_limit,
        defaults.last_system_fill_limit,
    );
    bool_if_changed(
        xml,
        "trillAlwaysShowCueNote",
        style.trill_always_show_cue_note,
        defaults.trill_always_show_cue_note,
    );
    number_if_changed(
        xml,
        "smallStaffMag",
        style.small_staff_mag,
        defaults.small_staff_mag,
    );
    // `styledef.cpp:527-529,539-540`.
    number_if_changed(
        xml,
        "mmRestNumberPos",
        style.mm_rest_number_pos_sp,
        defaults.mm_rest_number_pos_sp,
    );
    bool_if_changed(
        xml,
        "mmRestBetweenStaves",
        style.mm_rest_between_staves,
        defaults.mm_rest_between_staves,
    );
    bool_if_changed(
        xml,
        "mmRestNumberMaskHBar",
        style.mm_rest_number_mask_h_bar,
        defaults.mm_rest_number_mask_h_bar,
    );
    // `styledef.cpp:521-522`.
    bool_if_changed(
        xml,
        "singleMeasureMMRestUseNormalRest",
        style.single_measure_mm_rest_use_normal_rest,
        defaults.single_measure_mm_rest_use_normal_rest,
    );
    bool_if_changed(
        xml,
        "singleMeasureMMRestShowNumber",
        style.single_measure_mm_rest_show_number,
        defaults.single_measure_mm_rest_show_number,
    );
    bool_if_changed(
        xml,
        "enableIndentationOnFirstSystem",
        style.enable_indentation_on_first_system,
        defaults.enable_indentation_on_first_system,
    );
    number_if_changed(
        xml,
        "firstSystemIndentationValue",
        style.first_system_indentation_sp,
        defaults.first_system_indentation_sp,
    );
    // `styledef.cpp:749-750,762-765`.
    number_if_changed(
        xml,
        "minVerticalDistance",
        style.min_vertical_distance_sp,
        defaults.min_vertical_distance_sp,
    );
    number_if_changed(
        xml,
        "skylineMinHorizontalClearance",
        style.skyline_min_horizontal_clearance_sp,
        defaults.skyline_min_horizontal_clearance_sp,
    );
    number_if_changed(
        xml,
        "expressionFontSize",
        style.expression_font_size,
        defaults.expression_font_size,
    );
    if style.dynamics_size != defaults.dynamics_size {
        if let Some(value) = style.dynamics_size {
            xml.tag("dynamicsSize", &number(value));
        }
    }
    point_if_changed(
        xml,
        "dynamicsPosAbove",
        style.dynamics_pos_above_sp,
        defaults.dynamics_pos_above_sp,
    );
    point_if_changed(
        xml,
        "dynamicsPosBelow",
        style.dynamics_pos_below_sp,
        defaults.dynamics_pos_below_sp,
    );
    // `styledef.cpp:1065,1081,1149,1152,1212-1213`.
    number_if_changed(
        xml,
        "longInstrumentFontSize",
        style.long_instrument_font_size,
        defaults.long_instrument_font_size,
    );
    number_if_changed(
        xml,
        "shortInstrumentFontSize",
        style.short_instrument_font_size,
        defaults.short_instrument_font_size,
    );
    number_if_changed(
        xml,
        "tempoFontSize",
        style.tempo_font_size,
        defaults.tempo_font_size,
    );
    int_if_changed(
        xml,
        "tempoFontStyle",
        style.tempo_font_style,
        defaults.tempo_font_style,
    );
    bool_if_changed(
        xml,
        "measureNumberFontSpatiumDependent",
        style.measure_number_font_spatium_dependent,
        defaults.measure_number_font_spatium_dependent,
    );
    int_if_changed(
        xml,
        "measureNumberFontStyle",
        style.measure_number_font_style,
        defaults.measure_number_font_style,
    );
    // `styledef.cpp:467-471, 1215-1231`.
    bool_if_changed(
        xml,
        "showMeasureNumber",
        style.show_measure_number,
        defaults.show_measure_number,
    );
    bool_if_changed(
        xml,
        "showMeasureNumberOne",
        style.show_measure_number_one,
        defaults.show_measure_number_one,
    );
    int_if_changed(
        xml,
        "measureNumberInterval",
        style.measure_number_interval,
        defaults.measure_number_interval,
    );
    bool_if_changed(
        xml,
        "measureNumberSystem",
        style.measure_number_system,
        defaults.measure_number_system,
    );
    if style.measure_number_placement_mode != defaults.measure_number_placement_mode {
        xml.tag(
            "measureNumberPlacementMode",
            style.measure_number_placement_mode.xml_name(),
        );
    }
    if style.measure_number_h_placement != defaults.measure_number_h_placement {
        xml.tag(
            "measureNumberHPlacement",
            style.measure_number_h_placement.xml_name(),
        );
    }
    if style.measure_number_v_placement != defaults.measure_number_v_placement {
        xml.tag(
            "measureNumberVPlacement",
            match style.measure_number_v_placement {
                Placement::Above => "0",
                Placement::Below => "1",
            },
        );
    }
    bool_if_changed(
        xml,
        "measureNumberAlignToBarline",
        style.measure_number_align_to_barline,
        defaults.measure_number_align_to_barline,
    );
    point_if_changed(
        xml,
        "measureNumberPosAbove",
        style.measure_number_pos_above_sp,
        defaults.measure_number_pos_above_sp,
    );
    point_if_changed(
        xml,
        "measureNumberPosBelow",
        style.measure_number_pos_below_sp,
        defaults.measure_number_pos_below_sp,
    );
    number_if_changed(
        xml,
        "measureNumberMinDistance",
        style.measure_number_min_distance_sp,
        defaults.measure_number_min_distance_sp,
    );
    // `styledef.cpp:1250-1251,1256`. `mmRestShowRange` is the legacy alias of
    // `set_value` (`style.rs:691`); styledef.cpp names the key
    // `mmRestShowMeasureNumberRange`.
    bool_if_changed(
        xml,
        "mmRestShowMeasureNumberRange",
        style.mm_rest_show_measure_number_range,
        defaults.mm_rest_show_measure_number_range,
    );
    int_if_changed(
        xml,
        "mmRestRangeBracketType",
        style.mm_rest_range_bracket_type,
        defaults.mm_rest_range_bracket_type,
    );
    int_if_changed(
        xml,
        "mmRestRangeFontStyle",
        style.mm_rest_range_font_style,
        defaults.mm_rest_range_font_style,
    );
    // `styledef.cpp:1363,1366,1370-1371,1379,2074`.
    number_if_changed(
        xml,
        "rehearsalMarkFontSize",
        style.rehearsal_mark_font_size,
        defaults.rehearsal_mark_font_size,
    );
    int_if_changed(
        xml,
        "rehearsalMarkFontStyle",
        style.rehearsal_mark_font_style,
        defaults.rehearsal_mark_font_style,
    );
    number_if_changed(
        xml,
        "rehearsalMarkFramePadding",
        style.rehearsal_mark_frame_padding_sp,
        defaults.rehearsal_mark_frame_padding_sp,
    );
    number_if_changed(
        xml,
        "rehearsalMarkFrameWidth",
        style.rehearsal_mark_frame_width_sp,
        defaults.rehearsal_mark_frame_width_sp,
    );
    number_if_changed(
        xml,
        "rehearsalMarkFrameRound",
        style.rehearsal_mark_frame_round_sp,
        defaults.rehearsal_mark_frame_round_sp,
    );
    number_if_changed(
        xml,
        "rehearsalMarkMinDistance",
        style.rehearsal_mark_min_distance_sp,
        defaults.rehearsal_mark_min_distance_sp,
    );
    number_if_changed(
        xml,
        "tempoMusicalSymbolSize",
        style.tempo_musical_symbol_size,
        defaults.tempo_musical_symbol_size,
    );
    // `styledef.cpp:613-636,1972` (volta bracket style).
    point_if_changed(
        xml,
        "voltaPosAbove",
        style.volta_pos_above_sp,
        defaults.volta_pos_above_sp,
    );
    number_if_changed(
        xml,
        "voltaHook",
        style.volta_hook_sp,
        defaults.volta_hook_sp,
    );
    number_if_changed(
        xml,
        "voltaLineWidth",
        style.volta_line_width_sp,
        defaults.volta_line_width_sp,
    );
    number_if_changed(
        xml,
        "voltaFontSize",
        style.volta_font_size,
        defaults.volta_font_size,
    );
    int_if_changed(
        xml,
        "voltaFontStyle",
        style.volta_font_style,
        defaults.volta_font_style,
    );
    point_xy_if_changed(
        xml,
        "voltaOffset",
        style.volta_offset_x_sp,
        style.volta_offset_y_sp,
        defaults.volta_offset_x_sp,
        defaults.volta_offset_y_sp,
    );
    bool_if_changed(
        xml,
        "voltaAlignStartBeforeKeySig",
        style.volta_align_start_before_key_sig,
        defaults.volta_align_start_before_key_sig,
    );
    bool_if_changed(
        xml,
        "voltaAlignEndLeftOfBarline",
        style.volta_align_end_left_of_barline,
        defaults.volta_align_end_left_of_barline,
    );
    number_if_changed(
        xml,
        "voltaMinDistance",
        style.volta_min_distance_sp,
        defaults.volta_min_distance_sp,
    );

    // Instrument-change text size (`styledef.cpp:1614`).
    number_if_changed(
        xml,
        "instrumentChangeFontSize",
        style.instrument_change_font_size,
        defaults.instrument_change_font_size,
    );
    // Staff-text vertical positions (`styledef.cpp:1319-1320`).
    point_if_changed(
        xml,
        "staffTextPosAbove",
        style.staff_text_pos_above_sp,
        defaults.staff_text_pos_above_sp,
    );
    point_if_changed(
        xml,
        "staffTextPosBelow",
        style.staff_text_pos_below_sp,
        defaults.staff_text_pos_below_sp,
    );

    // Fretboard diagrams and chord symbols (`styledef.cpp:356-357, 440-462,
    // 513, 1330-1360`).
    number_if_changed(
        xml,
        "harmonyFretDist",
        style.harmony_fret_dist_sp,
        defaults.harmony_fret_dist_sp,
    );
    number_if_changed(
        xml,
        "minHarmonyDistance",
        style.min_harmony_distance_sp,
        defaults.min_harmony_distance_sp,
    );
    if style.chord_alignment_to_fretboard != defaults.chord_alignment_to_fretboard {
        xml.tag(
            "chordAlignmentToFretboard",
            style.chord_alignment_to_fretboard.xml_name(),
        );
    }
    number_if_changed(xml, "fretNumMag", style.fret_num_mag, defaults.fret_num_mag);
    int_if_changed(xml, "fretNumPos", style.fret_num_pos, defaults.fret_num_pos);
    if style.fret_placement != defaults.fret_placement {
        xml.tag(
            "fretPlacement",
            match style.fret_placement {
                Placement::Above => "0",
                Placement::Below => "1",
            },
        );
    }
    number_if_changed(xml, "fretY", style.fret_y_sp, defaults.fret_y_sp);
    number_if_changed(
        xml,
        "fretMinDistance",
        style.fret_min_distance_sp,
        defaults.fret_min_distance_sp,
    );
    number_if_changed(xml, "fretMag", style.fret_mag, defaults.fret_mag);
    int_if_changed(
        xml,
        "fretStrings",
        style.fret_strings,
        defaults.fret_strings,
    );
    int_if_changed(xml, "fretFrets", style.fret_frets, defaults.fret_frets);
    bool_if_changed(xml, "fretNut", style.fret_nut, defaults.fret_nut);
    number_if_changed(
        xml,
        "fretDotSpatiumSize",
        style.fret_dot_spatium_size_sp,
        defaults.fret_dot_spatium_size_sp,
    );
    number_if_changed(
        xml,
        "fretStringSpacing",
        style.fret_string_spacing_sp,
        defaults.fret_string_spacing_sp,
    );
    number_if_changed(
        xml,
        "fretFretSpacing",
        style.fret_fret_spacing_sp,
        defaults.fret_fret_spacing_sp,
    );
    int_if_changed(
        xml,
        "fretOrientation",
        style.fret_orientation,
        defaults.fret_orientation,
    );
    number_if_changed(
        xml,
        "fretNutThickness",
        style.fret_nut_thickness_sp,
        defaults.fret_nut_thickness_sp,
    );
    bool_if_changed(
        xml,
        "fretUseCustomSuffix",
        style.fret_use_custom_suffix,
        defaults.fret_use_custom_suffix,
    );
    if style.fret_custom_suffix != defaults.fret_custom_suffix {
        xml.tag("fretCustomSuffix", &style.fret_custom_suffix);
    }
    bool_if_changed(
        xml,
        "barreAppearanceSlur",
        style.barre_appearance_slur,
        defaults.barre_appearance_slur,
    );
    number_if_changed(
        xml,
        "barreLineWidth",
        style.barre_line_width,
        defaults.barre_line_width,
    );
    bool_if_changed(
        xml,
        "fretShowFingerings",
        style.fret_show_fingerings,
        defaults.fret_show_fingerings,
    );
    bool_if_changed(
        xml,
        "fretStyleExtended",
        style.fret_style_extended,
        defaults.fret_style_extended,
    );
    number_if_changed(
        xml,
        "fretDiagramFretNumberFontSize",
        style.fret_num_font_size,
        defaults.fret_num_font_size,
    );
    bool_if_changed(
        xml,
        "fretDiagramFretNumberFontSpatiumDependent",
        style.fret_num_font_spatium_dependent,
        defaults.fret_num_font_spatium_dependent,
    );
    number_if_changed(
        xml,
        "fretDiagramFingeringFontSize",
        style.fret_fingering_font_size,
        defaults.fret_fingering_font_size,
    );
    bool_if_changed(
        xml,
        "fretDiagramFingeringFontSpatiumDependent",
        style.fret_fingering_font_spatium_dependent,
        defaults.fret_fingering_font_spatium_dependent,
    );
    // Stem slash and note-flag style (`styledef.cpp:216,240-242`).
    number_if_changed(
        xml,
        "stemSlashPosition",
        style.stem_slash_position_sp,
        defaults.stem_slash_position_sp,
    );
    number_if_changed(
        xml,
        "stemSlashAngle",
        style.stem_slash_angle_deg,
        defaults.stem_slash_angle_deg,
    );
    number_if_changed(
        xml,
        "stemSlashThickness",
        style.stem_slash_thickness_sp,
        defaults.stem_slash_thickness_sp,
    );
    bool_if_changed(
        xml,
        "useStraightNoteFlags",
        style.use_straight_note_flags,
        defaults.use_straight_note_flags,
    );

    // Header/footer/copyright/page-number styles (`style_header_footer.rs`).
    super::style_header_footer::write_header_footer_properties(xml, style);

    // `musicalTextFont` (`styledef.cpp:591`) is not written: see the function
    // documentation.
}

/// Writes a numeric property only when it differs from the default.
fn number_if_changed(xml: &mut XmlWriter, name: &str, value: f64, default: f64) {
    if value != default {
        xml.tag(name, &number(value));
    }
}

/// Writes a string property only when it differs from the default.
fn text_if_changed(xml: &mut XmlWriter, name: &str, value: &str, default: &str) {
    if value != default {
        xml.tag(name, value);
    }
}

/// Writes a boolean property (`0`/`1`) only when it differs from the default.
fn bool_if_changed(xml: &mut XmlWriter, name: &str, value: bool, default: bool) {
    if value != default {
        xml.tag(name, if value { "1" } else { "0" });
    }
}

/// Writes an integer property only when it differs from the default.
fn int_if_changed<T: PartialEq + ToString>(xml: &mut XmlWriter, name: &str, value: T, default: T) {
    if value != default {
        xml.tag(name, &value.to_string());
    }
}

/// Writes a point property as `<name x="0" y="…"/>`, as `MStyle::save` does
/// through `XmlWriter::tagProperty` (`rw/xmlwriter.cpp:168-171`): the model
/// only keeps the `y` coordinate.
fn point_if_changed(xml: &mut XmlWriter, name: &str, y: f64, default_y: f64) {
    if y != default_y {
        let y = number(y);
        xml.tag_empty(name, &[("x", "0"), ("y", &y)]);
    }
}

/// Writes a point property with a real x coordinate (`voltaOffset`).
fn point_xy_if_changed(
    xml: &mut XmlWriter,
    name: &str,
    x: f64,
    y: f64,
    default_x: f64,
    default_y: f64,
) {
    if x != default_x || y != default_y {
        let x = number(x);
        let y = number(y);
        xml.tag_empty(name, &[("x", &x), ("y", &y)]);
    }
}
