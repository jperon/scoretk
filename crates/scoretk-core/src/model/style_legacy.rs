// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/data/styles/legacy-style-defaults-v{1,2,3,302}.mss` et
// `ReadStyleHook::styleDefaultByMscVersion` (`engraving/rw/compat/readstyle.cpp`)
// de MuseScore Studio 4.7.4, Copyright (C) MuseScore Limited and others,
// modifié (réécrit en Rust) en 2026.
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

//! Style defaults of files written before MuseScore 4.
//!
//! MuseScore loads them before reading the `<Style>` of the file, whose
//! values then win. Only the values the model carries and that differ from
//! [`StyleSettings::for_version`]`(3)` in at least one of the four files are
//! listed.

use super::StyleSettings;

/// Values shared by the 1.x, 2.x and 3.00–3.01 files.
///
/// `musicalTextFont` ("MScore Text" there) is left out: the engraver embeds no
/// outline of that font, and its Leland Text fallback for the default is far
/// closer in size (2.5 sp against 2.7) than the notation glyph (3.5).
const UP_TO_301: &[(&str, &str)] = &[
    ("Spatium", "1.76389"),
    ("pagePrintableWidth", "7.4826"),
    ("enableVerticalSpread", "0"),
    ("dynamicsPosAbove", "0,-3"),
    ("dynamicsPosBelow", "0,4"),
    ("accidentalDistance", "0.22"),
    ("accidentalNoteDistance", "0.22"),
    // `legacy-style-defaults-v1.mss:1127`, `v2.mss:1127`, `v3.mss:1127`;
    // `v302.mss:132` has the 4.x 0.175 sp.
    ("bracketedAccidentalPadding", "0"),
    ("barAccidentalDistance", "0.3"),
    ("barWidth", "0.16"),
    ("timesigLeftMargin", "0.5"),
    ("endBarWidth", "0.5"),
    ("endBarDistance", "0.73"),
    // `legacy-style-defaults-v{1,2,3}.mss:70,72,74`.
    ("doubleBarWidth", "0.16"),
    ("doubleBarDistance", "0.56"),
    ("repeatBarlineDotSeparation", "0.63"),
    ("noteBarDistance", "1"),
    ("dotNoteDistance", "0.35"),
    ("dotDotDistance", "0.5"),
    ("longInstrumentFontSize", "12"),
    ("shortInstrumentFontSize", "12"),
    ("instrumentChangeFontSize", "12"),
    ("staffTextPosAbove", "0,-2"),
    ("staffTextPosBelow", "0,3.5"),
    ("rehearsalMarkFrameWidth", "0.2"),
    // `legacy-style-defaults-v{1,2,3}.mss:738` write raw raster units 20;
    // `CompatUtils::convertPre470FrameRadius` (`rw/compat/compatutils.cpp:
    // 1079-1083`): 20 * (1200/360) / (1.75 * 1200/25.4) / 2 =
    // 0.4031746 sp. v302.mss:841 writes 0 (square).
    ("rehearsalMarkFrameRound", "0.4031746032"),
    ("lyricsOddFontSize", "11"),
    ("expressionFontSize", "11"),
    ("measureNumberFontStyle", "0"),
    ("measureNumberAlign", "center,baseline"),
    ("lyricsMinBottomDistance", "2"),
    ("lyricsDashYposRatio", "0.67"),
    ("lyricsDashLineThickness", "0.15"),
    ("lyricsMelismaPad", "0.1"),
    ("voltaHook", "1.9"),
    ("voltaLineWidth", "0.1"),
    ("voltaOffset", "0.5,1.9"),
    // `legacy-style-defaults-v{1,2,3}.mss:186,263,444`: fretboard-diagram
    // defaults of 3.x and older. `fretFrets` 5 (`:259`) is skipped before
    // 4.60 by `MStyle::read` (`style/style.cpp:599`), so the 4.7.4 default 4
    // stays in force; the v3.01 reference SVG confirms four fret lines.
    ("harmonyFretDist", "1"),
    ("fretFretSpacing", "0.8"),
    ("barreLineWidth", "1"),
];

/// `legacy-style-defaults-v1.mss` (1.14 and older), over [`UP_TO_301`].
const V1: &[(&str, &str)] = &[
    ("barNoteDistance", "1.2"),
    ("clefLeftMargin", "0.5"),
    ("clefKeyRightMargin", "1.75"),
    ("clefKeyDistance", "1"),
    ("clefBarlineDistance", "0.18"),
    ("keySigNaturals", "1"),
    ("minMeasureWidth", "4"),
    ("minNoteDistance", "0.4"),
    ("frameSystemDistance", "1"),
    ("lyricsDashForce", "0"),
    // `legacy-style-defaults-v1.mss:115,119,121`.
    ("ledgerLineWidth", "0.12"),
    ("beamWidth", "0.48"),
    ("beamMinLen", "1.25"),
];

/// `legacy-style-defaults-v2.mss` (1.15–2.06), over [`UP_TO_301`].
const V2: &[(&str, &str)] = &[
    ("barNoteDistance", "1.2"),
    ("clefLeftMargin", "0.64"),
    ("clefKeyRightMargin", "1.75"),
    ("clefKeyDistance", "1"),
    ("endBarDistance", "0.63"),
    // `legacy-style-defaults-v2.mss:72`.
    ("doubleBarDistance", "0.46"),
    ("minMeasureWidth", "5"),
    ("minNoteDistance", "0.25"),
    // `legacy-style-defaults-v2.mss:721` (`-4`, not -2 like v1/v3).
    ("staffTextPosAbove", "0,-4"),
    // `legacy-style-defaults-v2.mss:186` (0.5 sp, unlike 1 sp in v1/v3).
    ("harmonyFretDist", "0.5"),
];

/// `legacy-style-defaults-v3.mss` (2.07–3.01), over [`UP_TO_301`].
const V3: &[(&str, &str)] = &[
    ("barNoteDistance", "1"),
    ("clefLeftMargin", "0.8"),
    ("clefKeyRightMargin", "0.8"),
    ("clefKeyDistance", "1"),
    ("minMeasureWidth", "5"),
    ("minNoteDistance", "0.25"),
];

/// `legacy-style-defaults-v302.mss` (3.02–3.x).
const V302: &[(&str, &str)] = &[
    // `legacy-style-defaults-v302.mss:352`: Leland (v1–v3 default to
    // Emmentaler, which has no SMuFL cut-out shape).
    ("musicalSymbolFont", "Leland"),
    ("Spatium", "1.74978"),
    ("pageWidth", "8.26772"),
    ("pageHeight", "11.6929"),
    ("pagePrintableWidth", "7.08661"),
    ("pageEvenLeftMargin", "0.590551"),
    ("pageOddLeftMargin", "0.590551"),
    ("pageEvenRightMargin", "0.590551"),
    ("pageOddRightMargin", "0.590551"),
    ("pageEvenTopMargin", "0.590551"),
    ("pageOddTopMargin", "0.590551"),
    ("pageEvenBottomMargin", "0.590551"),
    ("pageOddBottomMargin", "0.590551"),
    ("enableIndentationOnFirstSystem", "1"),
    ("enableVerticalSpread", "0"),
    ("dynamicsPosAbove", "0,-1.5"),
    ("dynamicsPosBelow", "0,2.5"),
    ("titleFontSize", "22"),
    ("composerFontSize", "10"),
    ("lyricistFontSize", "10"),
    ("frameFontSize", "10"),
    ("footerFontSize", "9"),
    // `legacy-style-defaults-v302.mss:355-370,937-992`: unlike v1-v3 the
    // page number is in the header (11 pt bold), the footer keeps only the
    // copyright (9 pt) and both offsets differ.
    ("showHeader", "1"),
    ("headerFirstPage", "0"),
    ("headerOddEven", "1"),
    ("evenHeaderL", "$p"),
    ("evenHeaderC", ""),
    ("evenHeaderR", ""),
    ("oddHeaderL", ""),
    ("oddHeaderC", ""),
    ("oddHeaderR", "$p"),
    ("showFooter", "1"),
    ("footerFirstPage", "1"),
    ("footerOddEven", "1"),
    ("evenFooterL", ""),
    ("evenFooterC", "$:copyright:"),
    ("evenFooterR", ""),
    ("oddFooterL", ""),
    ("oddFooterC", "$:copyright:"),
    ("oddFooterR", ""),
    ("headerFontSize", "11"),
    ("headerFontStyle", "1"),
    ("headerLineSpacing", "1"),
    ("headerFontSpatiumDependent", "0"),
    ("headerOffset", "0,0"),
    ("footerFontStyle", "0"),
    ("footerLineSpacing", "1"),
    ("footerFontSpatiumDependent", "0"),
    ("footerOffset", "0,5"),
    ("copyrightFontSize", "9"),
    ("copyrightFontStyle", "0"),
    ("copyrightLineSpacing", "1"),
    ("copyrightFontSpatiumDependent", "0"),
    ("copyrightOffset", "0,5"),
    ("pageNumberFontSize", "11"),
    ("pageNumberFontStyle", "1"),
    ("pageNumberLineSpacing", "1"),
    ("pageNumberFontSpatiumDependent", "0"),
    ("pageNumberOffset", "0,0"),
    ("hairpinHeight", "1.15"),
    ("barNoteDistance", "1.3"),
    ("barWidth", "0.18"),
    ("clefLeftMargin", "0.8"),
    ("clefKeyRightMargin", "0.8"),
    ("clefKeyDistance", "1"),
    ("endBarDistance", "0.7"),
    // `legacy-style-defaults-v302.mss:85,87`.
    ("doubleBarDistance", "0.55"),
    ("repeatBarlineDotSeparation", "0.7"),
    ("minMeasureWidth", "5"),
    ("minNoteDistance", "0.2"),
    ("measureNumberFontSpatiumDependent", "0"),
    // `legacy-style-defaults-v302.mss:770`: the second
    // `<measureNumberPosBelow>` wins in `MStyle::read`
    // (`style/style.cpp:116-156`); the first (line 751) is overridden.
    ("measureNumberPosBelow", "0,1"),
    ("lyricsMinBottomDistance", "2"),
    ("lyricsMinDistance", "0.25"),
    ("lyricsDashYposRatio", "0.6"),
    ("lyricsDashMaxLength", "0.8"),
    ("lyricsDashLineThickness", "0.15"),
    ("lyricsMelismaPad", "0.1"),
    // `legacy-style-defaults-v302.mss:205,288,477`. `fretFrets` 5
    // (`:284`) is skipped before 4.60 (`style/style.cpp:599`) like v1-v3.
    ("harmonyFretDist", "1"),
    ("fretFretSpacing", "0.8"),
    ("barreLineWidth", "1"),
    // `legacy-style-defaults-v302.mss:117,127,129,136,158,347`.
    ("stemWidth", "0.11"),
    ("staffLineWidth", "0.11"),
    ("ledgerLineLength", "0.35"),
    ("beamMinLen", "1.3"),
    ("hairpinWidth", "0.12"),
    ("slurMidWidth", "0.21"),
    ("tieMidWidth", "0.21"),
];

impl StyleSettings {
    /// `CompatUtils::convertPre470FrameRadius` (`rw/compat/compatutils.cpp:1079-1083`):
    /// pre-4.70 `*FrameRound` values are raster units at 360 dpi, divided by
    /// two at drawing and converted to the 4.7.4 spatium (default 1.75 mm).
    /// `DPI` 1200 (`dom/mscore.h:70`), `PRE_470_DPI` 360, base spatium
    /// `1.75 * DPI / 25.4`.
    pub fn convert_pre470_frame_radius(raw: f64) -> f64 {
        raw * (1200.0 / 360.0) / (1.75 * 1200.0 / 25.4) / 2.0
    }

    /// The defaults of the MuseScore version that wrote a file, here
    /// `<museScore version>` without its dot (`301` for 3.01). From 4.00 on
    /// these are the current ones. The hairpin positions are chosen apart,
    /// by [`super::HairpinPositions::for_msc_version`].
    pub fn for_msc_version(version: u32) -> Self {
        let major = version / 100;
        let mut style = if major >= 4 {
            Self::for_version(major)
        } else {
            let layers: &[&[(&str, &str)]] = match version {
                0..=114 => &[UP_TO_301, V1],
                115..=206 => &[UP_TO_301, V2],
                207..=301 => &[UP_TO_301, V3],
                _ => &[V302],
            };
            let mut style = Self::for_version(3);
            for (name, value) in layers.iter().flat_map(|layer| layer.iter()) {
                style.set_value(name, value);
            }
            style
        };
        // Measured on MuseScore 4.7.4 (`sondes/t8gap1`, `v4.00`-`v4.50`,
        // `v46_gap1`, `haut_gap1`): files older than 4.60 keep
        // `paddingToNotationAbove` and `paddingToNotationBelow` at 0, not the
        // 2 sp of the 4.7.4 style defaults (`styledef.cpp:141-142`). The
        // legacy `.mss` files do not write either key.
        if version < 460 {
            style.padding_to_notation_above_sp = 0.0;
            style.padding_to_notation_below_sp = 0.0;
        }
        // `rw/compat/compatutils.cpp:180-181`: before 4.4 the copyright and
        // page-number styles follow the header/footer styles.
        if version < 440 {
            style.map_header_footer_styles();
        }
        style.apply_legacy_page_number_rules(version);
        // `MStyle::read` (`engraving/style/style.cpp:695-699`): this style did
        // not exist before 4.2; older files default chord ties to INSIDE.
        if version < 420 {
            style.tie_placement_chord = crate::model::TiePlacement::Inside;
        }
        style
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::KeySigNatural;

    #[test]
    fn legacy_files_do_not_spread_vertically() {
        for version in [114, 206, 207, 301, 302, 366] {
            assert!(!StyleSettings::for_msc_version(version).enable_vertical_spread);
        }
        for version in [400, 450] {
            assert!(StyleSettings::for_msc_version(version).enable_vertical_spread);
        }
    }

    #[test]
    fn each_generation_has_its_own_defaults() {
        let style = StyleSettings::for_msc_version;
        assert_eq!(style(114).frame_system_distance_sp, 1.0);
        assert_eq!(style(206).frame_system_distance_sp, 7.0);
        assert_eq!(style(206).bar_note_distance_sp, 1.2);
        assert_eq!(style(301).bar_note_distance_sp, 1.0);
        assert_eq!(style(302).bar_note_distance_sp, 1.3);
        // `legacy-style-defaults-v{1,2,3}.mss:864` (12 pt) and
        // `legacy-style-defaults-v302.mss:994` (10 pt).
        for version in [114, 206, 207, 301] {
            assert_eq!(style(version).instrument_change_font_size, 12.0);
        }
        for version in [302, 400, 470] {
            assert_eq!(style(version).instrument_change_font_size, 10.0);
        }
        // `staffPosAbove/Below`: v1 -2/3.5, v2 -4/3.5, v3 -2/3.5, v302
        // -1/2.5; 4.x keeps the v302 values.
        assert_eq!(style(114).staff_text_pos_above_sp, -2.0);
        assert_eq!(style(206).staff_text_pos_above_sp, -4.0);
        assert_eq!(style(301).staff_text_pos_above_sp, -2.0);
        assert_eq!(style(301).staff_text_pos_below_sp, 3.5);
        for version in [302, 400, 470] {
            assert_eq!(style(version).staff_text_pos_above_sp, -1.0);
            assert_eq!(style(version).staff_text_pos_below_sp, 2.5);
        }
        assert_eq!(style(301).end_bar_width_sp, 0.5);
        assert_eq!(style(301).end_bar_distance_sp, 0.73);
        assert_eq!(style(206).end_bar_distance_sp, 0.63);
        assert_eq!(style(302).end_bar_width_sp, 0.55);
        assert_eq!(style(302).end_bar_distance_sp, 0.7);
        assert_eq!(style(400).end_bar_distance_sp, 0.37);
        assert_eq!(style(301).system_header_distance_sp, 2.5);
        assert_eq!(style(301).title_font_size, 24.0);
        assert_eq!(style(302).title_font_size, 22.0);
        for version in [114, 206, 301] {
            assert_eq!(style(version).expression_font_size, 11.0);
        }
        for version in [302, 400, 470] {
            assert_eq!(style(version).expression_font_size, 10.0);
        }
        assert!(!style(302).measure_number_font_spatium_dependent);
        assert!(style(301).measure_number_font_spatium_dependent);
        // `legacy-style-defaults-v{1,2,3}.mss:676` write 2, v302.mss:770
        // writes 1; v302.mss:769 `measureNumberPosAbove` is the pre-4.4 MM
        // rest range (`style/style.cpp:463-464`), its measure-number above
        // offset coming from `measureNumberOffset` (line 750) = -2.
        assert_eq!(style(301).measure_number_pos_above_sp, -2.0);
        assert_eq!(style(301).measure_number_pos_below_sp, 2.0);
        assert_eq!(style(302).measure_number_pos_above_sp, -2.0);
        assert_eq!(style(302).measure_number_pos_below_sp, 1.0);
        assert_eq!(style(301).volta_hook_sp, 1.9);
        assert_eq!(style(301).volta_line_width_sp, 0.1);
        assert_eq!(style(301).volta_offset_x_sp, 0.5);
        assert_eq!(style(301).volta_offset_y_sp, 1.9);
        // Header margins (`legacy-style-defaults-v{1,2,3,302}.mss`).
        assert_eq!(style(114).clef_left_margin_sp, 0.5);
        assert_eq!(style(206).clef_left_margin_sp, 0.64);
        assert_eq!(style(301).clef_left_margin_sp, 0.8);
        assert_eq!(style(302).clef_left_margin_sp, 0.8);
        assert_eq!(style(114).clef_key_right_margin_sp, 1.75);
        assert_eq!(style(301).clef_key_right_margin_sp, 0.8);
        assert_eq!(style(301).clef_key_distance_sp, 1.0);
        assert_eq!(style(302).clef_key_distance_sp, 1.0);
        assert_eq!(style(114).clef_barline_distance_sp, 0.18);
        for version in [206, 207, 301, 302, 400, 470] {
            assert_eq!(style(version).clef_barline_distance_sp, 0.5);
        }
        assert_eq!(style(301).timesig_left_margin_sp, 0.5);
        assert_eq!(style(302).timesig_left_margin_sp, 0.63);
        assert_eq!(style(301).bar_width_sp, 0.16);
        assert_eq!(style(302).bar_width_sp, 0.18);
        for version in [114, 206, 207, 301, 302, 366, 400, 470] {
            let style = style(version);
            assert_eq!(style.keysig_left_margin_sp, 0.5);
            assert_eq!(style.keysig_accidental_distance_sp, 0.3);
            assert_eq!(style.keysig_natural_distance_sp, 0.4);
        }
        assert_eq!(style(302).volta_hook_sp, 2.2);
        assert_eq!(style(302).volta_line_width_sp, 0.11);
        // The legacy files leave the open-line margins unset, so the 4.7.4
        // defaults (`styledef.cpp:576-578`) apply to every generation.
        for version in [114, 206, 207, 301, 302, 366, 400, 470] {
            let style = style(version);
            assert_eq!(style.header_to_line_start_distance_sp, 1.0);
            assert_eq!(style.line_end_to_barline_distance_sp, 0.25);
            assert_eq!(style.barline_to_line_start_distance_sp, 0.65);
        }
        // `legacy-style-defaults-v{1,2,3,302}.mss`: stroke widths and beam
        // lengths (`stemWidth`, `staffLineWidth`, `ledgerLineWidth`,
        // `ledgerLineLength`, `beamWidth`, `beamMinLen`).
        assert_eq!(style(114).stem_width_sp, 0.13);
        assert_eq!(style(301).stem_width_sp, 0.13);
        assert_eq!(style(302).stem_width_sp, 0.11);
        assert_eq!(style(400).stem_width_sp, 0.10);
        assert_eq!(style(301).staff_line_width_sp, 0.08);
        assert_eq!(style(302).staff_line_width_sp, 0.11);
        assert_eq!(style(400).staff_line_width_sp, 0.11);
        assert_eq!(style(114).ledger_line_width_sp, 0.12);
        assert_eq!(style(206).ledger_line_width_sp, 0.16);
        assert_eq!(style(301).ledger_line_width_sp, 0.16);
        assert_eq!(style(302).ledger_line_width_sp, 0.16);
        assert_eq!(style(301).ledger_line_length_sp, 0.38);
        assert_eq!(style(302).ledger_line_length_sp, 0.35);
        assert_eq!(style(400).ledger_line_length_sp, 0.33);
        // `legacy-style-defaults-v{1,2,3,302}.mss` write the pre-4.4 typo
        // `ArpeggioNoteDistance` 0.5 (`v3.mss:315`, `v302.mss:342`).
        assert_eq!(style(114).arpeggio_note_distance_sp, 0.5);
        assert_eq!(style(301).arpeggio_note_distance_sp, 0.5);
        assert_eq!(style(302).arpeggio_note_distance_sp, 0.5);
        assert_eq!(style(400).arpeggio_note_distance_sp, 0.4);
        assert_eq!(style(114).beam_width_sp, 0.48);
        assert_eq!(style(206).beam_width_sp, 0.5);
        assert_eq!(style(302).beam_width_sp, 0.5);
        assert_eq!(style(114).beam_min_len_sp, 1.25);
        assert_eq!(style(301).beam_min_len_sp, 1.32);
        assert_eq!(style(302).beam_min_len_sp, 1.3);
        assert_eq!(style(400).beam_min_len_sp, 1.1);
        assert_eq!(style(301).hairpin_line_width_sp, 0.13);
        assert_eq!(style(302).hairpin_line_width_sp, 0.12);
        assert_eq!(style(400).hairpin_line_width_sp, 0.12);
        assert_eq!(style(301).slur_end_width_sp, 0.07);
        assert_eq!(style(302).slur_end_width_sp, 0.07);
        assert_eq!(style(400).slur_end_width_sp, 0.05);
        assert_eq!(style(301).slur_mid_width_sp, 0.15);
        assert_eq!(style(302).slur_mid_width_sp, 0.21);
        assert_eq!(style(400).slur_mid_width_sp, 0.21);
        assert_eq!(style(301).tie_end_width_sp, 0.07);
        assert_eq!(style(302).tie_end_width_sp, 0.07);
        assert_eq!(style(400).tie_end_width_sp, 0.05);
        assert_eq!(style(301).tie_mid_width_sp, 0.15);
        assert_eq!(style(302).tie_mid_width_sp, 0.21);
        assert_eq!(style(400).tie_mid_width_sp, 0.21);
        // `legacy-style-defaults-v{1,2,3}.mss:1127` write 0; v302.mss:132
        // and the 4.x defaults write 0.175.
        assert_eq!(style(301).bracketed_accidental_padding_sp, 0.0);
        assert_eq!(style(302).bracketed_accidental_padding_sp, 0.175);
        // `legacy-style-defaults-v1.mss:418` writes 1 (BEFORE); v2, v3 and
        // v302 write 0 (NONE). `keySigShowNaturalsChangingSharpsFlats` is
        // absent there and keeps its true default (`styledef.cpp:712`).
        assert_eq!(style(114).keysig_naturals, KeySigNatural::Before);
        for version in [206, 207, 301, 302, 400, 470] {
            let style = style(version);
            assert_eq!(style.keysig_naturals, KeySigNatural::None, "{version}");
            assert!(
                style.keysig_show_naturals_changing_sharps_flats,
                "{version}"
            );
        }
    }

    #[test]
    fn fret_style_defaults_follow_the_legacy_files() {
        let style = StyleSettings::for_msc_version;
        // `legacy-style-defaults-v{1,2,3,302}.mss:186,252-266,443` set
        // `fretFretSpacing` 0.8 and `barreLineWidth` 1; v2 alone has
        // `harmonyFretDist` 0.5. `fretFrets` 5 is skipped before 4.60
        // (`style/style.cpp:599`) and stays at the 4.7.4 default 4.
        for version in [114, 206, 207, 301, 302] {
            let style = style(version);
            assert_eq!(style.fret_frets, 4, "version {version}");
            assert_eq!(style.fret_fret_spacing_sp, 0.8, "version {version}");
            assert_eq!(style.barre_line_width, 1.0, "version {version}");
        }
        assert_eq!(style(206).harmony_fret_dist_sp, 0.5);
        for version in [114, 301, 302, 400, 470] {
            assert_eq!(
                style(version).harmony_fret_dist_sp,
                1.0,
                "version {version}"
            );
        }
    }

    #[test]
    fn measure_number_rules_match_the_legacy_defaults() {
        // `legacy-style-defaults-v{1,2,3,302}.mss` write the same
        // `showMeasureNumber` 1, `showMeasureNumberOne` 0,
        // `measureNumberInterval` 5, `measureNumberSystem` 1 and
        // `measureNumberAllStaffs` 0 as the 4.7.4 defaults
        // (`styledef.cpp:467-471`). Horizontal placement follows
        // `measureNumberAlign`: `center,baseline` in v1/v2/v3
        // (`v1.mss:272`, `v2.mss:272`, `v3.mss:669`) becomes `HCENTER`
        // through the pre-4.60 compatibility (`style/style.cpp:656-664`),
        // while v302 (`:755`) and v450 (`:957`) use `left,baseline`.
        for version in [114, 206, 207, 301] {
            let style = StyleSettings::for_msc_version(version);
            assert_eq!(
                style.measure_number_h_placement,
                super::super::measure_number::AlignH::HCenter,
                "version {version}"
            );
        }
        for version in [302, 366, 400, 470] {
            let style = StyleSettings::for_msc_version(version);
            assert_eq!(
                style.measure_number_h_placement,
                super::super::measure_number::AlignH::Left,
                "version {version}"
            );
        }
        for version in [114, 206, 207, 301, 302, 366, 400, 470] {
            let style = StyleSettings::for_msc_version(version);
            assert!(style.show_measure_number);
            assert!(!style.show_measure_number_one);
            assert_eq!(style.measure_number_interval, 5);
            assert!(style.measure_number_system);
            assert_eq!(
                style.measure_number_placement_mode,
                super::super::measure_number::MeasureNumberPlacement::AboveSystem
            );
        }
    }
    #[test]
    fn tie_placement_defaults_before_and_after_4_2() {
        // `styledef.cpp:580-582`: single-note ties and dots default to
        // OUTSIDE/AUTO; `style.cpp:695-699` forces chord ties INSIDE before
        // 4.2.
        for version in [114, 206, 301, 302, 400, 410] {
            let style = StyleSettings::for_msc_version(version);
            assert_eq!(
                style.tie_placement_single_note,
                super::super::TiePlacement::Outside,
                "{version}"
            );
            assert_eq!(
                style.tie_placement_chord,
                super::super::TiePlacement::Inside,
                "{version}"
            );
            assert_eq!(
                style.tie_dots_placement,
                super::super::TieDotsPlacement::Auto,
                "{version}"
            );
        }
        for version in [420, 450, 470] {
            let style = StyleSettings::for_msc_version(version);
            assert_eq!(
                style.tie_placement_chord,
                super::super::TiePlacement::Outside,
                "{version}"
            );
        }
    }
}
