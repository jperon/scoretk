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

//! Round trip of the `<Style>` keys written by `write_style_properties`,
//! including the point properties written as `<key x="0" y="…"/>` and read
//! from their `x`/`y` attributes.

use std::fs;
use std::path::Path;

use scoretk_core::model::{
    AlignH, KeySigNatural, MeasureNumberMode, MeasureNumberPlacement, Placement, Score,
    StyleSettings, TieDotsPlacement, TiePlacement,
};
use scoretk_musescore_import::MsczContainer;

const NEW_KEYS: &[&str] = &[
    "genCourtesyTimesig",
    "genCourtesyKeysig",
    "genCourtesyClef",
    "keySigCourtesyBarlineMode",
    "timeSigCourtesyBarlineMode",
    "keySigNaturals",
    "keySigShowNaturalsChangingSharpsFlats",
    "pagePrintableWidth",
    "staffUpperBorder",
    "staffLowerBorder",
    "staffDistance",
    "instrumentNameOffset",
    "akkoladeDistance",
    "minSystemDistance",
    "maxSystemDistance",
    "enableVerticalSpread",
    "spreadSystem",
    "spreadSquareBracket",
    "spreadCurlyBracket",
    "minSystemSpread",
    "maxSystemSpread",
    "minStaffSpread",
    "maxStaffSpread",
    "maxAkkoladeDistance",
    "maxPageFillSpread",
    "lyricsPosBelow",
    "lyricsMinTopDistance",
    "lyricsMinBottomDistance",
    "lyricsMinDistance",
    "lyricsLineHeight",
    "lyricsDashMinLength",
    "lyricsDashMaxLength",
    "lyricsDashForce",
    "lyricsMelismaPad",
    "lyricsDashPad",
    "lyricsDashLineThickness",
    "lyricsDashYposRatio",
    "frameSystemDistance",
    "systemFrameDistance",
    "minMeasureWidth",
    "systemHeaderTimeSigDistance",
    "systemHeaderDistance",
    "barWidth",
    "clefLeftMargin",
    "keysigLeftMargin",
    "timesigLeftMargin",
    "clefKeyRightMargin",
    "clefKeyDistance",
    "clefTimesigDistance",
    "clefBarlineDistance",
    "keyTimesigDistance",
    "keysigAccidentalDistance",
    "keysigNaturalDistance",
    "endBarWidth",
    "endBarDistance",
    "doubleBarWidth",
    "doubleBarDistance",
    "repeatBarlineDotSeparation",
    "minNoteDistance",
    "barNoteDistance",
    "headerToLineStartDistance",
    "lineEndToBarlineDistance",
    "barlineToLineStartDistance",
    "barAccidentalDistance",
    "noteBarDistance",
    "ledgerLineLength",
    "spacingDensity",
    "measureSpacing",
    "accidentalDistance",
    "accidentalNoteDistance",
    "bracketedAccidentalPadding",
    "dotNoteDistance",
    "dotDotDistance",
    "stemWidth",
    "staffLineWidth",
    "ledgerLineWidth",
    "ledgerLineLength",
    "arpeggioNoteDistance",
    "beamWidth",
    "beamMinLen",
    "useWideBeams",
    "hairpinLineWidth",
    "slurEndWidth",
    "slurMidWidth",
    "tieEndWidth",
    "tieMidWidth",
    "tiePlacementSingleNote",
    "tiePlacementChord",
    "tieDotsPlacement",
    "lastSystemFillLimit",
    "trillAlwaysShowCueNote",
    "smallStaffMag",
    "mmRestNumberPos",
    "mmRestBetweenStaves",
    "mmRestNumberMaskHBar",
    "enableIndentationOnFirstSystem",
    "firstSystemIndentationValue",
    "minVerticalDistance",
    "skylineMinHorizontalClearance",
    "dynamicsSize",
    "expressionFontSize",
    "dynamicsPosAbove",
    "dynamicsPosBelow",
    "longInstrumentFontSize",
    "shortInstrumentFontSize",
    "instrumentChangeFontSize",
    "staffTextPosAbove",
    "staffTextPosBelow",
    "tempoFontSize",
    "tempoFontStyle",
    "measureNumberFontSpatiumDependent",
    "measureNumberFontStyle",
    "showMeasureNumber",
    "showMeasureNumberOne",
    "measureNumberInterval",
    "measureNumberSystem",
    "measureNumberPlacementMode",
    "measureNumberHPlacement",
    "measureNumberVPlacement",
    "measureNumberAlignToBarline",
    "measureNumberPosAbove",
    "measureNumberPosBelow",
    "measureNumberMinDistance",
    "mmRestShowMeasureNumberRange",
    "mmRestRangeBracketType",
    "mmRestRangeFontStyle",
    "rehearsalMarkFontSize",
    "rehearsalMarkFontStyle",
    "rehearsalMarkFramePadding",
    "rehearsalMarkFrameWidth",
    "rehearsalMarkFrameRound",
    "rehearsalMarkMinDistance",
    "tempoMusicalSymbolSize",
    "musicalTextFont",
    "voltaPosAbove",
    "voltaHook",
    "voltaLineWidth",
    "voltaFontSize",
    "voltaFontStyle",
    "voltaOffset",
    "voltaAlignStartBeforeKeySig",
    "voltaAlignEndLeftOfBarline",
    "voltaMinDistance",
    "showPageNumber",
    "showPageNumberOne",
    "pageNumberOddEven",
    "showHeader",
    "headerFirstPage",
    "headerOddEven",
    "evenHeaderL",
    "evenHeaderC",
    "evenHeaderR",
    "oddHeaderL",
    "oddHeaderC",
    "oddHeaderR",
    "showFooter",
    "footerFirstPage",
    "footerOddEven",
    "evenFooterL",
    "evenFooterC",
    "evenFooterR",
    "oddFooterL",
    "oddFooterC",
    "oddFooterR",
    "headerFontSize",
    "headerFontStyle",
    "headerLineSpacing",
    "headerFontSpatiumDependent",
    "headerOffset",
    "footerFontStyle",
    "footerLineSpacing",
    "footerFontSpatiumDependent",
    "footerOffset",
    "copyrightFontSize",
    "copyrightFontStyle",
    "copyrightLineSpacing",
    "copyrightFontSpatiumDependent",
    "copyrightOffset",
    "pageNumberFontSize",
    "pageNumberFontStyle",
    "pageNumberLineSpacing",
    "pageNumberFontSpatiumDependent",
    "pageNumberOffset",
    "staffHeaderFooterPadding",
    "harmonyFretDist",
    "minHarmonyDistance",
    "chordAlignmentToFretboard",
    "fretNumMag",
    "fretNumPos",
    "fretPlacement",
    "fretY",
    "fretMinDistance",
    "fretMag",
    "fretStrings",
    "fretFrets",
    "fretNut",
    "fretDotSpatiumSize",
    "fretStringSpacing",
    "fretFretSpacing",
    "fretOrientation",
    "fretNutThickness",
    "fretUseCustomSuffix",
    "fretCustomSuffix",
    "barreAppearanceSlur",
    "barreLineWidth",
    "fretShowFingerings",
    "fretStyleExtended",
    "fretDiagramFretNumberFontSize",
    "fretDiagramFretNumberFontSpatiumDependent",
    "fretDiagramFingeringFontSize",
    "fretDiagramFingeringFontSpatiumDependent",
    "stemSlashPosition",
    "stemSlashAngle",
    "stemSlashThickness",
    "useStraightNoteFlags",
];

fn lire(mscx: &[u8]) -> Score {
    let container = MsczContainer::from_bytes(mscx).expect("conteneur");
    scoretk_musescore_import::read::read_score(&container).expect("lecture")
}

fn corpus(name: &str) -> Vec<u8> {
    let racine = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("tests")
        .join("corpus");
    fs::read(racine.join(name)).expect("corpus")
}

fn partition_4x() -> Score {
    let mscx = br#"<museScore version="4.00">
      <Score>
        <Division>480</Division>
        <Part><Staff id="1"/></Part>
        <Staff id="1"><Measure><voice><Rest>
          <durationType>measure</durationType>
        </Rest></voice></Measure></Staff>
      </Score>
    </museScore>"#;
    lire(mscx)
}

fn contains_tag(xml: &str, name: &str) -> bool {
    xml.contains(&format!("<{name}>")) || xml.contains(&format!("<{name} "))
}

macro_rules! same_f64 {
    ($avant:expr, $apres:expr, $($field:ident),+ $(,)?) => {
        $(
            assert!(
                ($avant.engraving.style.$field - $apres.engraving.style.$field).abs() < 1e-6,
                concat!(stringify!($field), ": {} -> {}"),
                $avant.engraving.style.$field,
                $apres.engraving.style.$field
            );
        )+
    };
}

macro_rules! same_eq {
    ($avant:expr, $apres:expr, $($field:ident),+ $(,)?) => {
        $(
            assert_eq!(
                $avant.engraving.style.$field,
                $apres.engraving.style.$field,
                stringify!($field)
            );
        )+
    };
}

fn set_non_standard(style: &mut StyleSettings) {
    style.page_printable_width_in = 7.2;
    style.staff_upper_border_sp = 7.5;
    style.staff_lower_border_sp = 7.25;
    style.staff_distance_sp = 7.25;
    style.instrument_name_offset_sp = 1.25;
    style.akkolade_distance_sp = 7.5;
    style.min_system_distance_sp = 9.0;
    style.max_system_distance_sp = 16.0;
    style.enable_vertical_spread = false;
    style.spread_system = 2.75;
    style.spread_square_bracket = 1.35;
    style.spread_curly_bracket = 1.25;
    style.min_system_spread_sp = 9.25;
    style.max_system_spread_sp = 30.0;
    style.min_staff_spread_sp = 3.75;
    style.max_staff_spread_sp = 21.0;
    style.max_akkolade_distance_sp = 7.25;
    style.max_page_fill_spread_sp = 6.5;
    style.lyrics_pos_below_sp = 2.5;
    style.lyrics_min_top_distance_sp = 1.25;
    style.lyrics_min_bottom_distance_sp = 1.75;
    style.lyrics_min_distance_sp = 0.3;
    style.lyrics_line_height = 1.2;
    style.lyrics_dash_min_length_sp = 0.45;
    style.lyrics_dash_max_length_sp = 0.7;
    style.lyrics_dash_force = false;
    style.lyrics_melisma_pad_sp = 0.25;
    style.lyrics_dash_pad_sp = 0.08;
    style.lyrics_dash_line_thickness_sp = 0.12;
    style.lyrics_dash_y_pos_ratio = 0.6;
    style.frame_system_distance_sp = 7.5;
    style.system_frame_distance_sp = 6.5;
    style.padding_to_notation_above_sp = 1.75;
    style.padding_to_notation_below_sp = 2.25;
    style.min_measure_width_sp = 9.5;
    style.system_header_time_sig_distance_sp = 2.5;
    style.system_header_distance_sp = 2.75;
    style.bar_width_sp = 0.25;
    style.clef_left_margin_sp = 0.85;
    style.keysig_left_margin_sp = 0.55;
    style.timesig_left_margin_sp = 0.75;
    style.clef_key_right_margin_sp = 0.9;
    style.clef_key_distance_sp = 0.85;
    style.clef_timesig_distance_sp = 1.1;
    style.clef_barline_distance_sp = 0.55;
    style.key_timesig_distance_sp = 1.2;
    style.keysig_accidental_distance_sp = 0.35;
    style.keysig_natural_distance_sp = 0.45;
    style.end_bar_width_sp = 0.6;
    style.end_bar_distance_sp = 0.4;
    style.double_bar_width_sp = 0.2;
    style.double_bar_distance_sp = 0.5;
    style.repeat_barline_dot_separation_sp = 0.6;
    style.min_note_distance_sp = 0.4;
    style.bar_note_distance_sp = 1.4;
    style.header_to_line_start_distance_sp = 1.3;
    style.line_end_to_barline_distance_sp = 0.35;
    style.barline_to_line_start_distance_sp = 0.75;
    style.bar_accidental_distance_sp = 0.8;
    style.note_bar_distance_sp = 1.7;
    style.spacing_density = 1.2;
    style.measure_spacing = 1.7;
    style.accidental_note_distance_sp = 0.3;
    style.bracketed_accidental_padding_sp = 0.22;
    style.dot_note_distance_sp = 0.6;
    style.dot_dot_distance_sp = 0.7;
    style.stem_width_sp = 0.12;
    style.staff_line_width_sp = 0.09;
    style.ledger_line_width_sp = 0.18;
    style.ledger_line_length_sp = 0.4;
    style.arpeggio_note_distance_sp = 0.45;
    style.beam_width_sp = 0.55;
    style.beam_min_len_sp = 1.2;
    style.hairpin_line_width_sp = 0.15;
    style.slur_end_width_sp = 0.08;
    style.slur_mid_width_sp = 0.24;
    style.tie_end_width_sp = 0.07;
    style.tie_mid_width_sp = 0.27;
    style.tie_placement_single_note = TiePlacement::Inside;
    style.tie_placement_chord = TiePlacement::Inside;
    style.tie_dots_placement = TieDotsPlacement::BeforeDots;
    style.last_system_fill_limit = 0.45;
    style.trill_always_show_cue_note = true;
    style.small_staff_mag = 0.85;
    style.mm_rest_number_pos_sp = -0.75;
    style.mm_rest_between_staves = false;
    style.mm_rest_number_mask_h_bar = false;
    style.single_measure_mm_rest_use_normal_rest = false;
    style.single_measure_mm_rest_show_number = false;
    style.enable_indentation_on_first_system = false;
    style.first_system_indentation_sp = 3.5;
    style.min_vertical_distance_sp = 0.6;
    style.skyline_min_horizontal_clearance_sp = 0.3;
    style.dynamics_size = Some(1.25);
    style.expression_font_size = 13.0;
    style.dynamics_pos_above_sp = -1.5;
    style.dynamics_pos_below_sp = 3.5;
    style.long_instrument_font_size = 11.0;
    style.short_instrument_font_size = 9.0;
    style.instrument_change_font_size = 13.0;
    style.staff_text_pos_above_sp = -2.5;
    style.staff_text_pos_below_sp = 3.25;
    style.tempo_font_size = 13.0;
    style.tempo_font_style = 3;
    style.measure_number_font_spatium_dependent = true;
    style.measure_number_font_style = 0;
    style.show_measure_number = false;
    style.show_measure_number_one = true;
    style.measure_number_interval = 3;
    style.measure_number_system = false;
    style.measure_number_placement_mode = MeasureNumberPlacement::OnAllStaves;
    style.measure_number_h_placement = AlignH::HCenter;
    style.measure_number_v_placement = Placement::Below;
    style.measure_number_align_to_barline = false;
    style.measure_number_pos_above_sp = -1.5;
    style.measure_number_pos_below_sp = 3.25;
    style.measure_number_min_distance_sp = 0.75;
    style.mm_rest_show_measure_number_range = true;
    style.mm_rest_range_bracket_type = 1;
    style.mm_rest_range_font_style = 0;
    style.rehearsal_mark_font_size = 15.0;
    style.rehearsal_mark_font_style = 0;
    style.rehearsal_mark_frame_padding_sp = 0.6;
    style.rehearsal_mark_frame_width_sp = 0.2;
    style.rehearsal_mark_frame_round_sp = 0.25;
    style.rehearsal_mark_min_distance_sp = 0.65;
    style.tempo_musical_symbol_size = 18.0;
    style.musical_text_font_is_leland = false;
    style.volta_pos_above_sp = -2.5;
    style.volta_hook_sp = 1.9;
    style.volta_line_width_sp = 0.1;
    style.volta_font_size = 12.0;
    style.volta_font_style = 0;
    style.volta_offset_x_sp = 0.5;
    style.volta_offset_y_sp = 1.9;
    style.volta_align_start_before_key_sig = true;
    style.volta_align_end_left_of_barline = true;
    style.volta_min_distance_sp = 0.8;
    style.keysig_naturals = KeySigNatural::After;
    style.keysig_show_naturals_changing_sharps_flats = false;
    style.show_page_number = false;
    style.show_page_number_one = true;
    style.page_number_odd_even = false;
    style.show_header = false;
    style.header_first_page = true;
    style.header_odd_even = false;
    style.even_header_l = "$P".to_owned();
    style.even_header_c = "centre".to_owned();
    style.even_header_r = "$c".to_owned();
    style.odd_header_l = "$:workTitle:".to_owned();
    style.odd_header_c = "$D".to_owned();
    style.odd_header_r = "$n".to_owned();
    style.show_footer = false;
    style.footer_first_page = false;
    style.footer_odd_even = false;
    style.even_footer_l = "gauche".to_owned();
    style.even_footer_c = "$C".to_owned();
    style.even_footer_r = "$N".to_owned();
    style.odd_footer_l = "$$".to_owned();
    style.odd_footer_c = "droite".to_owned();
    style.odd_footer_r = "$p".to_owned();
    style.header_font_size = 10.0;
    style.header_font_style = 3;
    style.header_line_spacing = 1.2;
    style.header_font_spatium_dependent = true;
    style.header_offset_x_mm = 0.5;
    style.header_offset_y_mm = 1.5;
    style.footer_font_size = 10.5;
    style.footer_font_style = 2;
    style.footer_line_spacing = 1.3;
    style.footer_font_spatium_dependent = true;
    style.footer_offset_x_mm = 0.7;
    style.footer_offset_y_mm = 2.5;
    style.copyright_font_size = 8.5;
    style.copyright_font_style = 3;
    style.copyright_line_spacing = 1.1;
    style.copyright_font_spatium_dependent = true;
    style.copyright_offset_x_mm = 0.25;
    style.copyright_offset_y_mm = 3.0;
    style.page_number_font_size = 12.0;
    style.page_number_font_style = 0;
    style.page_number_line_spacing = 1.05;
    style.page_number_font_spatium_dependent = true;
    style.page_number_offset_x_mm = 0.1;
    style.page_number_offset_y_mm = 2.0;
    style.staff_header_footer_padding_sp = 1.5;
    style.harmony_fret_dist_sp = 1.25;
    style.min_harmony_distance_sp = 0.75;
    style.chord_alignment_to_fretboard = AlignH::Left;
    style.fret_num_mag = 2.5;
    style.fret_num_pos = 1;
    style.fret_placement = Placement::Below;
    style.fret_y_sp = 1.25;
    style.fret_min_distance_sp = 0.75;
    style.fret_mag = 1.2;
    style.fret_strings = 7;
    style.fret_frets = 5;
    style.fret_nut = false;
    style.fret_dot_spatium_size_sp = 0.6;
    style.fret_string_spacing_sp = 0.8;
    style.fret_fret_spacing_sp = 0.9;
    style.fret_orientation = 1;
    style.fret_nut_thickness_sp = 0.4;
    style.fret_use_custom_suffix = true;
    style.fret_custom_suffix = "ème".to_owned();
    style.barre_appearance_slur = true;
    style.barre_line_width = 1.1;
    style.fret_show_fingerings = true;
    style.fret_style_extended = true;
    style.fret_num_font_size = 7.5;
    style.fret_num_font_spatium_dependent = false;
    style.fret_fingering_font_size = 6.5;
    style.fret_fingering_font_spatium_dependent = false;
    style.stem_slash_position_sp = 1.5;
    style.stem_slash_angle_deg = 35.0;
    style.stem_slash_thickness_sp = 0.2;
    style.use_straight_note_flags = true;
    style.use_wide_beams = true;
}

#[test]
fn les_champs_de_style_non_standard_survivent_a_l_aller_retour() {
    let mut avant = partition_4x();
    set_non_standard(&mut avant.engraving.style);

    let ecrit = scoretk_musescore_export::write_mscx(&avant).expect("écriture");
    assert!(ecrit.contains("<lyricsPosBelow x=\"0\" y=\"2.5\"/>"));
    assert!(ecrit.contains("<dynamicsPosAbove x=\"0\" y=\"-1.5\"/>"));
    assert!(ecrit.contains("<dynamicsPosBelow x=\"0\" y=\"3.5\"/>"));
    assert!(ecrit.contains("<voltaPosAbove x=\"0\" y=\"-2.5\"/>"));
    assert!(ecrit.contains("<voltaOffset x=\"0.5\" y=\"1.9\"/>"));
    assert!(ecrit.contains("<instrumentChangeFontSize>13</instrumentChangeFontSize>"));
    assert!(ecrit.contains("<staffTextPosAbove x=\"0\" y=\"-2.5\"/>"));
    assert!(ecrit.contains("<staffTextPosBelow x=\"0\" y=\"3.25\"/>"));
    assert!(ecrit.contains("<headerToLineStartDistance>1.3</headerToLineStartDistance>"));
    assert!(ecrit.contains("<lineEndToBarlineDistance>0.35</lineEndToBarlineDistance>"));
    assert!(ecrit.contains("<barlineToLineStartDistance>0.75</barlineToLineStartDistance>"));
    // No safe font name can be recovered from the boolean field.
    assert!(!ecrit.contains("musicalTextFont"));

    let apres = lire(ecrit.as_bytes());
    same_f64!(
        avant,
        apres,
        page_printable_width_in,
        staff_upper_border_sp,
        staff_lower_border_sp,
        staff_distance_sp,
        instrument_name_offset_sp,
        akkolade_distance_sp,
        min_system_distance_sp,
        max_system_distance_sp,
        spread_system,
        spread_square_bracket,
        spread_curly_bracket,
        min_system_spread_sp,
        max_system_spread_sp,
        min_staff_spread_sp,
        max_staff_spread_sp,
        max_akkolade_distance_sp,
        max_page_fill_spread_sp,
        lyrics_min_top_distance_sp,
        lyrics_min_bottom_distance_sp,
        lyrics_min_distance_sp,
        lyrics_line_height,
        lyrics_dash_min_length_sp,
        lyrics_dash_max_length_sp,
        lyrics_melisma_pad_sp,
        lyrics_dash_pad_sp,
        lyrics_dash_line_thickness_sp,
        lyrics_dash_y_pos_ratio,
        frame_system_distance_sp,
        system_frame_distance_sp,
        padding_to_notation_above_sp,
        padding_to_notation_below_sp,
        min_measure_width_sp,
        system_header_time_sig_distance_sp,
        system_header_distance_sp,
        bar_width_sp,
        clef_left_margin_sp,
        keysig_left_margin_sp,
        timesig_left_margin_sp,
        clef_key_right_margin_sp,
        clef_key_distance_sp,
        clef_timesig_distance_sp,
        clef_barline_distance_sp,
        key_timesig_distance_sp,
        keysig_accidental_distance_sp,
        keysig_natural_distance_sp,
        end_bar_width_sp,
        end_bar_distance_sp,
        double_bar_width_sp,
        double_bar_distance_sp,
        repeat_barline_dot_separation_sp,
        min_note_distance_sp,
        bar_note_distance_sp,
        header_to_line_start_distance_sp,
        line_end_to_barline_distance_sp,
        barline_to_line_start_distance_sp,
        bar_accidental_distance_sp,
        note_bar_distance_sp,
        spacing_density,
        measure_spacing,
        accidental_note_distance_sp,
        bracketed_accidental_padding_sp,
        dot_note_distance_sp,
        dot_dot_distance_sp,
        stem_width_sp,
        staff_line_width_sp,
        ledger_line_width_sp,
        ledger_line_length_sp,
        arpeggio_note_distance_sp,
        beam_width_sp,
        beam_min_len_sp,
        hairpin_line_width_sp,
        slur_end_width_sp,
        slur_mid_width_sp,
        tie_end_width_sp,
        tie_mid_width_sp,
        last_system_fill_limit,
        small_staff_mag,
        mm_rest_number_pos_sp,
        first_system_indentation_sp,
        min_vertical_distance_sp,
        skyline_min_horizontal_clearance_sp,
        long_instrument_font_size,
        short_instrument_font_size,
        instrument_change_font_size,
        staff_text_pos_above_sp,
        staff_text_pos_below_sp,
        tempo_font_size,
        rehearsal_mark_font_size,
        rehearsal_mark_frame_padding_sp,
        rehearsal_mark_frame_width_sp,
        rehearsal_mark_frame_round_sp,
        rehearsal_mark_min_distance_sp,
        tempo_musical_symbol_size,
        volta_pos_above_sp,
        volta_hook_sp,
        volta_line_width_sp,
        volta_font_size,
        volta_offset_x_sp,
        volta_offset_y_sp,
        volta_min_distance_sp,
        measure_number_pos_above_sp,
        measure_number_pos_below_sp,
        measure_number_min_distance_sp,
        header_font_size,
        header_line_spacing,
        header_offset_x_mm,
        header_offset_y_mm,
        footer_font_size,
        footer_line_spacing,
        footer_offset_x_mm,
        footer_offset_y_mm,
        copyright_font_size,
        copyright_line_spacing,
        copyright_offset_x_mm,
        copyright_offset_y_mm,
        page_number_font_size,
        page_number_line_spacing,
        page_number_offset_x_mm,
        page_number_offset_y_mm,
        staff_header_footer_padding_sp,
        harmony_fret_dist_sp,
        min_harmony_distance_sp,
        fret_num_mag,
        fret_y_sp,
        fret_min_distance_sp,
        fret_mag,
        fret_dot_spatium_size_sp,
        fret_string_spacing_sp,
        fret_fret_spacing_sp,
        fret_nut_thickness_sp,
        barre_line_width,
        fret_num_font_size,
        fret_fingering_font_size,
        stem_slash_position_sp,
        stem_slash_angle_deg,
        stem_slash_thickness_sp,
    );
    same_eq!(
        avant,
        apres,
        enable_vertical_spread,
        lyrics_dash_force,
        mm_rest_between_staves,
        mm_rest_number_mask_h_bar,
        single_measure_mm_rest_use_normal_rest,
        single_measure_mm_rest_show_number,
        trill_always_show_cue_note,
        enable_indentation_on_first_system,
        measure_number_font_spatium_dependent,
        mm_rest_show_measure_number_range,
        tempo_font_style,
        measure_number_font_style,
        mm_rest_range_bracket_type,
        mm_rest_range_font_style,
        rehearsal_mark_font_style,
        dynamics_size,
        volta_font_style,
        volta_align_start_before_key_sig,
        volta_align_end_left_of_barline,
        keysig_naturals,
        keysig_show_naturals_changing_sharps_flats,
        tie_placement_single_note,
        tie_placement_chord,
        tie_dots_placement,
        use_straight_note_flags,
        use_wide_beams,
        show_measure_number,
        show_measure_number_one,
        measure_number_interval,
        measure_number_system,
        measure_number_placement_mode,
        measure_number_h_placement,
        measure_number_v_placement,
        measure_number_align_to_barline,
        show_page_number,
        show_page_number_one,
        page_number_odd_even,
        show_header,
        header_first_page,
        header_odd_even,
        even_header_l,
        even_header_c,
        even_header_r,
        odd_header_l,
        odd_header_c,
        odd_header_r,
        show_footer,
        footer_first_page,
        footer_odd_even,
        even_footer_l,
        even_footer_c,
        even_footer_r,
        odd_footer_l,
        odd_footer_c,
        odd_footer_r,
        header_font_style,
        header_font_spatium_dependent,
        footer_font_style,
        footer_font_spatium_dependent,
        copyright_font_style,
        copyright_font_spatium_dependent,
        page_number_font_style,
        page_number_font_spatium_dependent,
        chord_alignment_to_fretboard,
        fret_num_pos,
        fret_placement,
        fret_strings,
        fret_frets,
        fret_nut,
        fret_orientation,
        fret_use_custom_suffix,
        fret_custom_suffix,
        barre_appearance_slur,
        fret_show_fingerings,
        fret_style_extended,
        fret_num_font_spatium_dependent,
        fret_fingering_font_spatium_dependent,
    );
}

#[test]
fn les_rappels_de_fin_de_systeme_survivent_a_l_aller_retour() {
    let mut avant = partition_4x();
    let style = &mut avant.engraving.style;
    style.gen_courtesy_timesig = false;
    style.gen_courtesy_keysig = false;
    style.gen_courtesy_clef = false;
    style.keysig_courtesy_barline_mode = 0;
    style.timesig_courtesy_barline_mode = 1;
    let ecrit = scoretk_musescore_export::write_mscx(&avant).expect("écriture");
    let apres = lire(ecrit.as_bytes());
    same_eq!(
        avant,
        apres,
        gen_courtesy_timesig,
        gen_courtesy_keysig,
        gen_courtesy_clef,
        keysig_courtesy_barline_mode,
        timesig_courtesy_barline_mode,
    );
}

#[test]
fn les_points_de_style_survivent_a_l_aller_retour() {
    let mut avant = partition_4x();
    avant.engraving.style.lyrics_pos_below_sp = 2.5;
    avant.engraving.style.dynamics_pos_above_sp = -1.5;
    avant.engraving.style.dynamics_pos_below_sp = 3.5;
    let ecrit = scoretk_musescore_export::write_mscx(&avant).expect("écriture");
    let apres = lire(ecrit.as_bytes());
    same_f64!(
        avant,
        apres,
        lyrics_pos_below_sp,
        dynamics_pos_above_sp,
        dynamics_pos_below_sp,
    );
}

#[test]
fn le_style_par_defaut_n_ecrit_aucune_nouvelle_cle() {
    let mut partition = partition_4x();
    partition.engraving.style = StyleSettings::for_version(4);
    let ecrit = scoretk_musescore_export::write_mscx(&partition).expect("écriture");
    for name in NEW_KEYS {
        assert!(
            !contains_tag(&ecrit, name),
            "clé par défaut écrite : {name}"
        );
    }
}

#[test]
fn barline01_conserve_ses_valeurs_de_style() {
    let source = corpus("v3/barline01.mscx");
    let avant = lire(&source);
    assert!(!avant.engraving.style.enable_vertical_spread);
    assert!((avant.engraving.style.frame_system_distance_sp - 7.0).abs() < 1e-6);
    assert!((avant.engraving.style.dynamics_pos_above_sp - -3.0).abs() < 1e-6);
    assert!((avant.engraving.style.dynamics_pos_below_sp - 4.0).abs() < 1e-6);

    let ecrit = scoretk_musescore_export::write_mscx(&avant).expect("écriture");
    assert!(ecrit.contains("<enableVerticalSpread>0</enableVerticalSpread>"));
    assert!(ecrit.contains("<dynamicsPosAbove x=\"0\" y=\"-3\"/>"));
    assert!(ecrit.contains("<dynamicsPosBelow x=\"0\" y=\"4\"/>"));

    let apres = lire(ecrit.as_bytes());
    assert_eq!(
        apres.engraving.style.enable_vertical_spread,
        avant.engraving.style.enable_vertical_spread
    );
    same_f64!(avant, apres, frame_system_distance_sp);
}

#[test]
fn barline01_conserve_ses_points_de_dynamique() {
    let source = corpus("v3/barline01.mscx");
    let avant = lire(&source);
    let ecrit = scoretk_musescore_export::write_mscx(&avant).expect("écriture");
    let apres = lire(ecrit.as_bytes());
    same_f64!(avant, apres, dynamics_pos_above_sp, dynamics_pos_below_sp);
}

#[test]
fn le_mode_de_numero_de_mesure_survit_a_l_aller_retour() {
    let source = r#"<museScore version="4.70"><Score><Division>480</Division>
        <Part><Staff id="1"/></Part>
        <Staff id="1">
          <Measure><measureNumberMode>1</measureNumberMode><voice><Rest>
            <durationType>measure</durationType></Rest></voice></Measure>
          <Measure><measureNumberMode>2</measureNumberMode><voice><Rest>
            <durationType>measure</durationType></Rest></voice></Measure>
          <Measure><voice><Rest><durationType>measure</durationType></Rest></voice></Measure>
        </Staff></Score></museScore>"#;
    let avant = lire(source.as_bytes());
    assert_eq!(
        avant.measures[0].measure_number_mode,
        MeasureNumberMode::Show
    );
    assert_eq!(
        avant.measures[1].measure_number_mode,
        MeasureNumberMode::Hide
    );
    assert_eq!(
        avant.measures[2].measure_number_mode,
        MeasureNumberMode::Auto
    );
    let ecrit = scoretk_musescore_export::write_mscx(&avant).expect("écriture");
    assert!(ecrit.contains("<measureNumberMode>1</measureNumberMode>"));
    assert!(ecrit.contains("<measureNumberMode>2</measureNumberMode>"));
    let apres = lire(ecrit.as_bytes());
    for (avant, apres) in avant.measures.iter().zip(apres.measures.iter()) {
        assert_eq!(avant.measure_number_mode, apres.measure_number_mode);
    }
}

#[test]
fn un_fichier_301_relu_puis_ecrit_en_4x_garde_le_numero_centre() {
    let source = corpus("v3/repeat01.mscx");
    let avant = lire(&source);
    assert_eq!(
        avant.engraving.style.measure_number_h_placement,
        AlignH::HCenter
    );
    let ecrit = scoretk_musescore_export::write_mscx(&avant).expect("écriture");
    assert!(ecrit.contains("<measureNumberHPlacement>center</measureNumberHPlacement>"));
    let apres = lire(ecrit.as_bytes());
    assert_eq!(
        apres.engraving.style.measure_number_h_placement,
        AlignH::HCenter
    );
}
