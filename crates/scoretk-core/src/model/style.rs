// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/style/style.h` et
// `importexport/musicxml/internal/export/exportmusicxml.cpp` de MuseScore
// Studio, Copyright (C) MuseScore Limited and others, modifié (réécrit en
// Rust) en 2026.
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

//! Réglages de style globaux utiles à l'export MusicXML.
//!
//! Portage partiel de `MStyle` (`engraving/style/style.h`) et des propriétés
//! lues par `ExportMusicXml::defaults`, `writePageFormat` et `credits`
//! (`importexport/musicxml/internal/export/exportmusicxml.cpp`).
//!
//! Le modèle ne fait pas de mise en page : il conserve seulement les valeurs
//! du `<Style>` du fichier `.mscx` dont l'export a besoin (format de page,
//! marges, `lyricsPlacement`, tailles de police des crédits), complétées par
//! les valeurs par défaut de MuseScore pour la version du fichier. Les valeurs
//! de page et de marge sont stockées en pouces, comme dans le `.mscx`, et
//! converties en dixièmes (`tenths`) à l'export, comme le fait `MStyle` avec
//! `getTenthsFromInches`.

use super::annotation::Placement;
use super::measure_number::{AlignH, MeasureNumberPlacement};
use super::text::CreditStyle;

/// Nombre de dixièmes par spatium (`Constants::TENTHS`).
///
/// MuseScore exporte toujours `<tenths>40</tenths>` et une hauteur de page
/// avec quatre espaces par dixième : un spatium vaut donc 10 dixièmes.
pub const TENTHS: u32 = 40;

/// Which systems LilyPond leaves at their natural width.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RaggedLines {
    /// `ragged-right`; `None` when not written.
    pub right: Option<bool>,
    /// `ragged-last`; `None` when not written.
    pub last: Option<bool>,
}

impl RaggedLines {
    /// Whether a system stays at its natural width. `first` and `last` say
    /// where it stands in the score. Unwritten, `ragged-right` is true for a
    /// score of a single system only, unless `ragged-last` is written false
    /// (LilyPond 2.27).
    #[must_use]
    pub fn is_ragged(self, first: bool, last: bool) -> bool {
        let right = self
            .right
            .unwrap_or(first && last && self.last != Some(false));
        right || (last && self.last == Some(true))
    }
}

/// `KeySigNatural` (`types.h:1013-1017`): naturals at a key change.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KeySigNatural {
    /// `NONE = 0`: no naturals, except for a change to C major / A minor.
    #[default]
    None,
    /// `BEFORE = 1`: naturals before the new accidentals.
    Before,
    /// `AFTER = 2`: naturals after them, but always before on a sign change.
    After,
}

impl KeySigNatural {
    /// Numeric value written in `<keySigNaturals>` (`types.h:1013-1017`).
    pub const fn value(self) -> u8 {
        match self {
            Self::None => 0,
            Self::Before => 1,
            Self::After => 2,
        }
    }

    /// Reads a `<keySigNaturals>` value; unknown values keep the default.
    pub fn from_value(value: &str) -> Option<Self> {
        match value.trim() {
            "0" => Some(Self::None),
            "1" => Some(Self::Before),
            "2" => Some(Self::After),
            _ => None,
        }
    }
}

/// `TiePlacement` (`engraving/types/types.h:1213-1217`): placement of a tie
/// relative to the notehead. `Auto` follows the style keys
/// `tiePlacementSingleNote` / `tiePlacementChord` (`style/styledef.cpp:580-581`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TiePlacement {
    #[default]
    Auto,
    Inside,
    Outside,
}

impl TiePlacement {
    /// Reads the XML spelling (`types/typesconv.cpp:769-783`).
    pub fn from_xml(value: &str) -> Self {
        match value.trim() {
            "inside" => Self::Inside,
            "outside" => Self::Outside,
            _ => Self::Auto,
        }
    }

    /// Writes the XML spelling (`types/typesconv.cpp:775-778`).
    pub const fn as_xml(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Inside => "inside",
            Self::Outside => "outside",
        }
    }
}

/// `TieDotsPlacement` (`engraving/types/types.h:1219-1223`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TieDotsPlacement {
    #[default]
    Auto,
    BeforeDots,
    AfterDots,
}

impl TieDotsPlacement {
    /// Reads the XML spelling (`types/typesconv.cpp:785-799`).
    pub fn from_xml(value: &str) -> Self {
        match value.trim() {
            "before" => Self::BeforeDots,
            "after" => Self::AfterDots,
            _ => Self::Auto,
        }
    }

    /// Writes the XML spelling (`types/typesconv.cpp:791-794`).
    pub const fn as_xml(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::BeforeDots => "before",
            Self::AfterDots => "after",
        }
    }
}

/// Réglages globaux d'une partition.
#[derive(Clone, Debug, PartialEq)]
pub struct StyleSettings {
    /// Largeur d'un spatium en millimètres (`Spatium`).
    pub spatium_mm: f64,
    /// Largeur de page en pouces (`pageWidth`).
    pub page_width_in: f64,
    /// Hauteur de page en pouces (`pageHeight`).
    pub page_height_in: f64,
    /// Marge gauche des pages paires (`pageEvenLeftMargin`, pouces).
    pub page_even_left_margin_in: f64,
    /// Marge gauche des pages impaires (`pageOddLeftMargin`, pouces).
    pub page_odd_left_margin_in: f64,
    /// Marge droite des pages paires (`pageEvenRightMargin`, pouces).
    pub page_even_right_margin_in: f64,
    /// Marge droite des pages impaires (`pageOddRightMargin`, pouces).
    pub page_odd_right_margin_in: f64,
    /// Marge haute des pages paires (`pageEvenTopMargin`, pouces).
    pub page_even_top_margin_in: f64,
    /// Marge haute des pages impaires (`pageOddTopMargin`, pouces).
    pub page_odd_top_margin_in: f64,
    /// Marge basse des pages paires (`pageEvenBottomMargin`, pouces).
    pub page_even_bottom_margin_in: f64,
    /// Marge basse des pages impaires (`pageOddBottomMargin`, pouces).
    pub page_odd_bottom_margin_in: f64,
    /// Pages en vis-à-vis (`pageTwosided`).
    pub page_two_sided: bool,
    /// Placement par défaut des paroles (`lyricsPlacement`, défaut `below`).
    pub lyrics_placement: Placement,
    /// Nombre de pages de la partition (les `<credit>` de copyright sont
    /// répétés sur chacune).
    pub page_count: u32,
    /// Taille de police du style « title » (`titleFontSize`).
    pub title_font_size: f64,
    /// Taille de police du style « subtitle » (`subtitleFontSize`).
    pub subtitle_font_size: f64,
    /// Taille de police du style « composer » (`composerFontSize`).
    pub composer_font_size: f64,
    /// Taille de police du style « lyricist » (`lyricistFontSize`).
    pub lyricist_font_size: f64,
    /// Expression text size in points (`expressionFontSize`,
    /// `styledef.cpp:1129`; 11 before MuseScore 3.02).
    pub expression_font_size: f64,
    /// Taille de police du style « frame » (`frameFontSize`).
    pub frame_font_size: f64,
    /// Taille de police du style « instrument_excerpt ».
    pub instrument_excerpt_font_size: f64,
    /// Taille de police du pied de page (`footerFontSize`), utilisée pour le
    /// crédit `rights` du copyright et pour le texte de pied de page
    /// (`styledef.cpp:1564`).
    pub footer_font_size: f64,
    /// Page headers, footers, copyright and page-number styles
    /// (`styledef.cpp:464-466,593-611,1547-1611`).
    // Source: MuseScore 4.7.4 `engraving/style/styledef.cpp:464-466,593-611,
    // 1547-1611` and `engraving/rw/compat/compatutils.cpp:773-818`.
    pub show_header: bool,
    pub header_first_page: bool,
    pub header_odd_even: bool,
    pub even_header_l: String,
    pub even_header_c: String,
    pub even_header_r: String,
    pub odd_header_l: String,
    pub odd_header_c: String,
    pub odd_header_r: String,
    pub header_font_size: f64,
    pub header_font_style: u8,
    pub header_line_spacing: f64,
    pub header_font_spatium_dependent: bool,
    pub header_offset_x_mm: f64,
    pub header_offset_y_mm: f64,
    pub show_footer: bool,
    pub footer_first_page: bool,
    pub footer_odd_even: bool,
    pub even_footer_l: String,
    pub even_footer_c: String,
    pub even_footer_r: String,
    pub odd_footer_l: String,
    pub odd_footer_c: String,
    pub odd_footer_r: String,
    pub footer_font_style: u8,
    pub footer_line_spacing: f64,
    pub footer_font_spatium_dependent: bool,
    pub footer_offset_x_mm: f64,
    pub footer_offset_y_mm: f64,
    pub copyright_font_size: f64,
    pub copyright_font_style: u8,
    pub copyright_line_spacing: f64,
    pub copyright_font_spatium_dependent: bool,
    pub copyright_offset_x_mm: f64,
    pub copyright_offset_y_mm: f64,
    pub page_number_font_size: f64,
    pub page_number_font_style: u8,
    pub page_number_line_spacing: f64,
    pub page_number_font_spatium_dependent: bool,
    pub page_number_offset_x_mm: f64,
    pub page_number_offset_y_mm: f64,
    pub show_page_number: bool,
    pub show_page_number_one: bool,
    pub page_number_odd_even: bool,
    pub staff_header_footer_padding_sp: f64,
    /// `y` of `dynamicsPosAbove`, from the top line.
    pub dynamics_pos_above_sp: f64,
    /// `y` of `dynamicsPosBelow`, from the bottom line.
    pub dynamics_pos_below_sp: f64,
    /// Height of the hairpins, which follows the file's version.
    pub hairpin_positions: HairpinPositions,
    /// Hauteur d'un soufflet en espaces (`hairpinHeight`), exportée en
    /// `spread` (dixièmes) sur les `<wedge>`.
    pub hairpin_height_sp: f64,
    /// Échelle des nuances SMuFL (`dynamicsSize`, 1.0 = taille naturelle).
    /// Defaults to `Some(1.0)` (MuseScore `styledef.cpp` Sid::dynamicsSize):
    /// a source that does not write the value keeps this default, so the SMuFL
    /// glyph is rendered at natural size, not as a text point size.
    // Source: MuseScore 4.7.4 `engraving/style/styledef.cpp` (`Sid::dynamicsSize`,
    // default 1.0) and `dom/dynamic.cpp` (glyph mag = `dynamicsSize`).
    pub dynamics_size: Option<f64>,
    /// Place hairpins/dynamics above vocal staves
    /// (`dynamicsHairpinsAboveForVocalStaves`, default true).
    // Source: MuseScore 4.7.4 `styledef.cpp` Sid::dynamicsHairpinsAboveForVocalStaves.
    pub dynamics_above_vocal_staves: bool,
    /// Masquer les portées vides (`hideEmptyStaves`).
    pub hide_empty_staves: bool,
    /// Ne pas masquer les portées vides du premier système
    /// (`dontHideStavesInFirstSystem`, vrai par défaut).
    pub dont_hide_staves_in_first_system: bool,
    /// Afficher / exporter les hauteurs en sons réels (`Sid::concertPitch`).
    /// MuseScore écrit alors `<concert-score/>` et `pitch2xml` ne soustrait
    /// pas la transposition de l'instrument.
    pub concert_pitch: bool,
    /// Reconstruire les multi-repos à la mise en page (`Sid::createMultiMeasureRests`).
    pub create_multi_measure_rests: bool,
    /// Afficher toujours la note auxiliaire d'un trille (`Sid::trillAlwaysShowCueNote`,
    /// `styledef.cpp:278`, faux par défaut), en plus de la règle d'intervalle.
    pub trill_always_show_cue_note: bool,
    /// Annoncer en fin de système la métrique qui change au système suivant
    /// (`Sid::genCourtesyTimesig`, `styledef.cpp:483`).
    pub gen_courtesy_timesig: bool,
    /// Idem pour l'armure (`Sid::genCourtesyKeysig`, `styledef.cpp:484`).
    pub gen_courtesy_keysig: bool,
    /// Idem pour la clef (`Sid::genCourtesyClef`, `styledef.cpp:485`).
    pub gen_courtesy_clef: bool,
    /// Barre double devant une armure de rappel
    /// (`Sid::keySigCourtesyBarlineMode`, `styledef.cpp:486` ; valeurs de
    /// `CourtesyBarlineMode`, `types.h:1020-1024` : 0 toujours simple, 1
    /// toujours double, 2 double devant un rappel).
    pub keysig_courtesy_barline_mode: u8,
    /// Idem pour la métrique (`Sid::timeSigCourtesyBarlineMode`,
    /// `styledef.cpp:487`).
    pub timesig_courtesy_barline_mode: u8,
    /// `Sid::keySigNaturals` (`styledef.cpp:711`), `KeySigNatural`
    /// (`types.h:1013-1017`): NONE by default.
    pub keysig_naturals: KeySigNatural,
    /// `Sid::keySigShowNaturalsChangingSharpsFlats` (`styledef.cpp:712`),
    /// true by default.
    pub keysig_show_naturals_changing_sharps_flats: bool,
    /// Nombre minimal de mesures vides regroupées en un silence multi-mesures
    /// (`Sid::minEmptyMeasures`).
    ///
    /// MuseScore 4.7.4 vaut 1 (`engraving/style/styledef.cpp:520`), mais les
    /// fichiers 3.x et antérieurs reçoivent 2 par les styles de compatibilité
    /// (`engraving/data/styles/legacy-style-defaults-v302.mss:329`,
    /// `:305` pour v1/v2). Cf. `MeasureLayout::createMultiMeasureRestsIfNeed`
    /// (`engraving/rendering/score/measurelayout.cpp:886-894`).
    pub min_empty_measures: usize,
    /// Agrandissement des portées en petit format (`Sid::smallStaffMag`,
    /// défaut 0.7). `Staff::staffMag` (`staff.cpp:806-809`) le multiplie par
    /// `userMag`, et `writeStaffDetails` (`exportmusicxml.cpp:8139-8144`) en
    /// tire `<staff-size scaling=…>`.
    pub small_staff_mag: f64,
    /// Distance from a bar line (or a system header) to the first chord or
    /// rest, in staff spaces (`Sid::barNoteDistance`, 1.25 sp).
    pub bar_note_distance_sp: f64,
    /// Distance from the last system-header segment to an open line start,
    /// in staff spaces (`Sid::headerToLineStartDistance`, 1 sp,
    /// `styledef.cpp:576`).
    pub header_to_line_start_distance_sp: f64,
    /// Distance from a bar line to the end of an open line, in staff spaces
    /// (`Sid::lineEndToBarlineDistance`, 0.25 sp, `styledef.cpp:577`; named
    /// `lineEndToSystemEndDistance` before 4.5, `style/style.cpp:559-560`).
    pub line_end_to_barline_distance_sp: f64,
    /// Distance from the previous bar line to the start of an open line, in
    /// staff spaces (`Sid::barlineToLineStartDistance`, 0.65 sp,
    /// `styledef.cpp:578`).
    pub barline_to_line_start_distance_sp: f64,
    /// Distance from the rightmost note (or rest) of a measure to its end
    /// bar line, in staff spaces (`Sid::noteBarDistance`, 1.5 sp).
    pub note_bar_distance_sp: f64,
    /// Distance from a bar line to a first chord with accidentals
    /// (`Sid::barAccidentalDistance`, 0.65 sp).
    pub bar_accidental_distance_sp: f64,
    /// Minimum width of a measure (`Sid::minMeasureWidth`, 8 sp).
    pub min_measure_width_sp: f64,
    /// Gap after a time signature at the start of a system
    /// (`Sid::systemHeaderTimeSigDistance`, 2 sp).
    pub system_header_time_sig_distance_sp: f64,
    /// Gap after any other system header element (clef, key signature)
    /// (`Sid::systemHeaderDistance`, 2.5 sp).
    pub system_header_distance_sp: f64,
    /// Width of the thick end/repeat bar-line stroke (`Sid::endBarWidth`,
    /// 0.55 sp).
    pub end_bar_width_sp: f64,
    /// Edge-to-edge gap between the thick bar-line stroke and the thin one
    /// (`Sid::endBarDistance`, 0.37 sp).
    pub end_bar_distance_sp: f64,
    /// Width of each stroke of a double bar line (`Sid::doubleBarWidth`,
    /// 0.18 sp).
    pub double_bar_width_sp: f64,
    /// Gap between the strokes of a double bar line
    /// (`Sid::doubleBarDistance`, 0.37 sp).
    pub double_bar_distance_sp: f64,
    /// Gap between a repeat bar line and its dots
    /// (`Sid::repeatBarlineDotSeparation`, 0.37 sp).
    pub repeat_barline_dot_separation_sp: f64,
    /// Width of a thin bar line (`Sid::barWidth`, 0.18 sp; 0.16 in the
    /// 1.x–3.01 legacy defaults, `legacy-style-defaults-v{1,2,3}.mss:69`).
    pub bar_width_sp: f64,
    /// Left margin of a header clef (`Sid::clefLeftMargin`, 0.75 sp,
    /// `styledef.cpp:174`).
    pub clef_left_margin_sp: f64,
    /// Left margin of a key signature (`Sid::keysigLeftMargin`, 0.5 sp,
    /// `styledef.cpp:175`).
    pub keysig_left_margin_sp: f64,
    /// Left margin of a time signature (`Sid::timesigLeftMargin`, 0.63 sp,
    /// `styledef.cpp:178`).
    pub timesig_left_margin_sp: f64,
    /// Clef → note/rest padding (`Sid::clefKeyRightMargin`, 0.8 sp,
    /// `styledef.cpp:180`, `paddingtable.cpp:116-120`), not clef → key.
    pub clef_key_right_margin_sp: f64,
    /// Clef → key-signature padding (`Sid::clefKeyDistance`, 0.75 sp,
    /// `styledef.cpp:181`, `paddingtable.cpp:124`).
    pub clef_key_distance_sp: f64,
    /// Clef → time-signature padding (`Sid::clefTimesigDistance`, 1.0 sp,
    /// `styledef.cpp:182`, `paddingtable.cpp:125`).
    pub clef_timesig_distance_sp: f64,
    /// Clef → end bar-line padding (`Sid::clefBarlineDistance`, 0.5 sp,
    /// `styledef.cpp:190`, `paddingtable.cpp:123`; 0.18 sp in the 1.x legacy
    /// defaults, `legacy-style-defaults-v1.mss:102`).
    pub clef_barline_distance_sp: f64,
    /// Key signature → time-signature padding (`Sid::keyTimesigDistance`,
    /// 1.0 sp, `styledef.cpp:183`, `paddingtable.cpp:147`).
    pub key_timesig_distance_sp: f64,
    /// Gap between two key-signature accidentals (`Sid::keysigAccidentalDistance`,
    /// 0.3 sp; doubled when the signs differ, `tlayout.cpp:3367-3397`).
    pub keysig_accidental_distance_sp: f64,
    /// Gap between two cancellation naturals (`Sid::keysigNaturalDistance`,
    /// 0.4 sp, `tlayout.cpp:3372-3374`).
    pub keysig_natural_distance_sp: f64,
    /// Printable width in inches (`pagePrintableWidth`, 180 mm by default;
    /// 190 mm with the legacy margins). The pages of some corpus files
    /// override it independently of the margins.
    pub page_printable_width_in: f64,
    /// Indent the first system by `firstSystemIndentationValue` when true
    /// (`Sid::enableIndentationOnFirstSystem`, true in 4.x).
    pub enable_indentation_on_first_system: bool,
    /// Left indent of the first system (`Sid::firstSystemIndentationValue`,
    /// 5 sp).
    pub first_system_indentation_sp: f64,
    /// Fill below which the last system is not justified
    /// (`Sid::lastSystemFillLimit`, 0.3).
    pub last_system_fill_limit: f64,
    /// LilyPond line justification (`ragged-right`, `ragged-last`). `None`,
    /// the value of every other source, keeps MuseScore's rule
    /// (`last_system_fill_limit`); `Some` replaces it. Not written to MSCX.
    pub ragged_lines: Option<RaggedLines>,
    /// Draws a title-frame text in bold when all its runs are. Set by the
    /// LilyPond reader, whose titling markup is bold; other sources keep the
    /// regular face. Not written to MSCX.
    pub credit_bold_runs: bool,
    /// Distance between staves of different parts (`Sid::staffDistance`,
    /// 6.5 sp). // `styledef.cpp:55`.
    pub staff_distance_sp: f64,
    /// Distance between staves of the same part (`Sid::akkoladeDistance`,
    /// 6.5 sp). // `styledef.cpp:57`.
    pub akkolade_distance_sp: f64,
    /// Minimum distance between systems (`Sid::minSystemDistance`, 8.5 sp).
    pub min_system_distance_sp: f64,
    /// Maximum distance between systems when spread is off (15 sp).
    pub max_system_distance_sp: f64,
    /// Minimum distance between systems when spread is on
    /// (`Sid::minSystemSpread`, 8.5 sp). // `styledef.cpp:66`.
    pub min_system_spread_sp: f64,
    /// Whether MuseScore spreads the gaps of a page (`Sid::enableVerticalSpread`).
    pub enable_vertical_spread: bool,
    /// Stretch factor of an inter-system gap (`Sid::spreadSystem`, 2.5).
    pub spread_system: f64,
    /// Stretch factor around a square bracket (`Sid::spreadSquareBracket`, 1.2).
    pub spread_square_bracket: f64,
    /// Stretch factor around a curly brace (`Sid::spreadCurlyBracket`, 1.1).
    pub spread_curly_bracket: f64,
    /// Maximum extra spacing inside a gap (`Sid::maxPageFillSpread`, 6 sp).
    pub max_page_fill_spread_sp: f64,
    /// Spacing bounds used by the vertical spread pass (`styledef.cpp:64-70`).
    pub min_staff_spread_sp: f64,
    pub max_staff_spread_sp: f64,
    pub max_system_spread_sp: f64,
    pub max_akkolade_distance_sp: f64,
    /// Upper/lower borders of the printable area and frame distance
    /// (`styledef.cpp:52-54`, `:139`).
    pub staff_upper_border_sp: f64,
    pub staff_lower_border_sp: f64,
    pub frame_system_distance_sp: f64,
    /// `systemFrameDistance`: the default gap above a vertical frame
    /// (`styledef.cpp:139`, `box.cpp:51`).
    pub system_frame_distance_sp: f64,
    /// Clearance between a system and a following vertical frame
    /// (`paddingToNotationAbove`, `styledef.cpp:141`, 2 sp in 4.7.4; 0 in
    /// files older than 4.60, measured).
    pub padding_to_notation_above_sp: f64,
    /// Clearance between a vertical frame and the following system
    /// (`paddingToNotationBelow`, `styledef.cpp:142`, 2 sp in 4.7.4; 0 in
    /// files older than 4.60, measured).
    pub padding_to_notation_below_sp: f64,
    /// Gap between an instrument name and the staff (`Sid::instrumentNameOffset`).
    pub instrument_name_offset_sp: f64,
    /// Font sizes of the long and short instrument names
    /// (`Sid::longInstrumentFontSize`, `Sid::shortInstrumentFontSize`,
    /// 10 pt each in 4.7.4, `styledef.cpp:1065,1081`).
    pub long_instrument_font_size: f64,
    pub short_instrument_font_size: f64,
    /// Point size of the instrument-change text (`instrumentChangeFontSize`,
    /// 10 pt in 4.7.4, `styledef.cpp:1614`; 12 pt in the 3.x legacy styles,
    /// `legacy-style-defaults-v1/v2/v3.mss:864`).
    pub instrument_change_font_size: f64,
    /// Vertical style position of a free `StaffText` above and below the
    /// staff (`staffTextPosAbove/Below`, `styledef.cpp:1319-1320`; the 3.x
    /// tables write the old names `staffPosAbove/Below`
    /// `-2/3.5` in v1/v3, `-4/3.5` in v2, `-1/2.5` in v302).
    pub staff_text_pos_above_sp: f64,
    pub staff_text_pos_below_sp: f64,
    /// Clearance required between two outlines that share an x range
    /// (`Sid::minVerticalDistance`, 0.5 sp). // `styledef.cpp:749`.
    pub min_vertical_distance_sp: f64,
    /// Minimum horizontal overlap for two outlines to constrain each other
    /// (`Sid::skylineMinHorizontalClearance`, 0.25 sp). // `styledef.cpp:750`.
    pub skyline_min_horizontal_clearance_sp: f64,
    /// Square rehearsal-mark frame: padding around the ink (0.5 sp), pen
    /// width (0.16 sp) and clearance required by autoplace (0.5 sp).
    /// `styledef.cpp:1369-1379` (`rehearsalMarkFrameType` is SQUARE,
    /// `rehearsalMarkFramePadding`, `rehearsalMarkFrameWidth`,
    /// `rehearsalMarkMinDistance`).
    pub rehearsal_mark_frame_padding_sp: f64,
    pub rehearsal_mark_frame_width_sp: f64,
    /// Corner radius of the rehearsal-mark frame (`rehearsalMarkFrameRound`,
    /// 0 sp in 4.7.4, `styledef.cpp:1372`; legacy files wrote it in raster
    /// units, see `style_legacy.rs`).
    pub rehearsal_mark_frame_round_sp: f64,
    pub rehearsal_mark_min_distance_sp: f64,
    /// Point size of the lyric style (`lyricsOddFontSize`, 10 pt) and
    /// whether it follows the staff space (`lyricsOddFontSpatiumDependent`,
    /// true). MuseScore has a second style for even verses
    /// (`lyricsEvenFontSize`); the engraver draws every verse with this one
    /// em, so only the odd style is modelled.
    // Source: MuseScore 4.7.4 `engraving/style/styledef.cpp:104,106`.
    pub lyrics_font_size: f64,
    pub lyrics_font_spatium_dependent: bool,
    /// Tempo style (`tempoFontSize` 12 pt, `tempoFontStyle`, and
    /// `tempoMusicalSymbolSize` 20 pt for the metronome `<sym>`).
    // Source: MuseScore 4.7.4 `engraving/style/styledef.cpp:1149,1152,2181`
    // and `style/textstyle.cpp` (TEMPO maps `MusicalSymbolsSize` to
    // `Pid::MUSIC_SYMBOL_SIZE`).
    pub tempo_font_size: f64,
    pub tempo_font_style: u8,
    pub tempo_musical_symbol_size: f64,
    /// Whether `musicalSymbolFont` is Leland. The engraver always draws the
    /// embedded Leland outlines, but the spacing shape of a mid-measure clef
    /// follows `EngravingFont::shapeWithCutouts` (`engravingfont.cpp:973-1045`):
    /// Leland has SMuFL cut-out anchors, while the legacy 1.x–3.01 default
    /// Emmentaler has none and falls back to its bounding box.
    pub musical_symbol_font_is_leland: bool,
    /// Whether `musicalTextFont` is « Leland Text » (the text-metric variant
    /// of the music font we carry). Other values (MScore Text, Bravura Text)
    /// fall back to the notation Leland subset.
    // Source: MuseScore 4.7.4 `styledef.cpp:591` (`musicalTextFont`).
    pub musical_text_font_is_leland: bool,
    /// Rehearsal-mark style (`rehearsalMarkFontSize` 14 pt,
    /// `rehearsalMarkFontStyle` bold).
    // Source: MuseScore 4.7.4 `engraving/style/styledef.cpp:1363,1368`.
    pub rehearsal_mark_font_size: f64,
    pub rehearsal_mark_font_style: u8,
    /// Whether measure numbers follow the staff space
    /// (`measureNumberFontSpatiumDependent`). MuseScore 4.7.4 defaults to
    /// false (`engraving/style/styledef.cpp:1212`), but 4.7.3 and earlier
    /// style files (including the Adeste witness) carry true, so the value
    /// read from the score is what the engraver must use.
    pub measure_number_font_spatium_dependent: bool,
    /// `Sid::measureNumberFontStyle` (`styledef.cpp:1214`), a `FontStyle`
    /// mask: 2 is italic (`types.h`). Default is italic in 4.7.4.
    pub measure_number_font_style: u8,
    /// Measure-number display rules (`styledef.cpp:467-471`):
    /// `showMeasureNumber` (true), `showMeasureNumberOne` (false),
    /// `measureNumberInterval` (5), `measureNumberSystem` (true) and
    /// `measureNumberPlacementMode` (`ABOVE_SYSTEM`).
    pub show_measure_number: bool,
    pub show_measure_number_one: bool,
    pub measure_number_interval: i32,
    pub measure_number_system: bool,
    pub measure_number_placement_mode: MeasureNumberPlacement,
    /// `measureNumberHPlacement` (`styledef.cpp:1219`, default `LEFT`).
    pub measure_number_h_placement: AlignH,
    /// `measureNumberVPlacement` (`styledef.cpp:1218`, default `ABOVE`).
    pub measure_number_v_placement: Placement,
    /// `measureNumberAlignToBarline` (`styledef.cpp:1231`, default true).
    pub measure_number_align_to_barline: bool,
    /// `measureNumberPosAbove` (`styledef.cpp:1215`, y = -2 sp) and
    /// `measureNumberPosBelow` (`:1216`, y = 2 sp).
    pub measure_number_pos_above_sp: f64,
    pub measure_number_pos_below_sp: f64,
    /// `measureNumberMinDistance` (`styledef.cpp:1220`, 0.5 sp).
    pub measure_number_min_distance_sp: f64,
    /// Offset of the first lyric line below the bottom staff line
    /// (`Sid::lyricsPosBelow`, 3 sp). // `styledef.cpp:75`.
    pub lyrics_pos_below_sp: f64,
    /// Minimum distance from the staff outline to the first lyric line
    /// (`Sid::lyricsMinTopDistance`, 1 sp). // `styledef.cpp:76`.
    pub lyrics_min_top_distance_sp: f64,
    /// Clearance below the last lyric line added to the staff's south skyline
    /// (`Sid::lyricsMinBottomDistance`, 1.5 sp). // `styledef.cpp:77`.
    pub lyrics_min_bottom_distance_sp: f64,
    /// Multiplier of the lyric font's line spacing (`Sid::lyricsLineHeight`,
    /// 1.0). // `styledef.cpp:79`.
    pub lyrics_line_height: f64,
    /// Minimum horizontal padding between two lyrics (`Sid::lyricsMinDistance`,
    /// 0.25 sp in 4.x, 0 in the legacy 3.x styles). It fills the lyrics row
    /// of the padding table (`rendering/paddingtable.cpp:207-209`).
    pub lyrics_min_distance_sp: f64,
    /// Fraction of the lyric font's x-height by which a dash line is raised
    /// above the syllable baseline (`Sid::lyricsDashYposRatio`, 0.5 by
    /// default). // `styledef.cpp:92`; `dom/lyricsline.cpp:181-191`.
    pub lyrics_dash_y_pos_ratio: f64,
    /// Geometry of a `LyricsLine` dash, i.e. the hyphen between two syllables
    /// of one word (`styledef.cpp:80-81,83,90,91`): minimum and maximum dash
    /// length (0.4/0.6 sp), the extra pad on each side (0.05 sp), whether a
    /// dash is forced even on a short gap (true) and its stroke width
    /// (0.1 sp). A melisma extender uses `lyricsLineThickness` and
    /// `lyricsMelismaPad` (0.2 sp) instead.
    pub lyrics_dash_min_length_sp: f64,
    pub lyrics_dash_max_length_sp: f64,
    pub lyrics_dash_pad_sp: f64,
    pub lyrics_dash_force: bool,
    pub lyrics_dash_line_thickness_sp: f64,
    pub lyrics_melisma_pad_sp: f64,
    /// Density of the duration-based horizontal spacing (`Sid::spacingDensity`,
    /// 1.0): it divides the natural width of a chord/rest segment
    /// (`horizontalspacing.cpp:743`). // `styledef.cpp:229`.
    pub spacing_density: f64,
    /// Slope of the duration stretch (`Sid::measureSpacing`, 1.5):
    /// `measureSpacing^log2(ticks / quarter)` (`horizontalspacing.cpp:763,
    /// :805-812`). // `styledef.cpp:230`.
    pub measure_spacing: f64,
    /// Vertical offset of the number of a multi-measure rest from its
    /// middle-line origin (`Sid::mmRestNumberPos`, negative is above,
    /// -0.5 sp in 4.7.4). `MMRest::numberPos` uses it as the ink centre of
    /// the digit run (`src/engraving/dom/mmrest.cpp:82-98`).
    pub mm_rest_number_pos_sp: f64,
    /// Whether the horizontal bar is interrupted around the number
    /// (`Sid::mmRestNumberMaskHBar`, true by default, `tdraw.cpp:2288-2296`).
    pub mm_rest_number_mask_h_bar: bool,
    /// Whether the number is centred between the staves of a multi-staff
    /// part (`Sid::mmRestBetweenStaves`, true by default,
    /// `dom/mmrest.cpp:49-60`, `systemlayout.cpp:3269-3290`).
    pub mm_rest_between_staves: bool,
    /// `Sid::singleMeasureMMRestUseNormalRest` (`styledef.cpp:521`, true
    /// by default): a one-measure multi-measure rest is drawn as a normal
    /// whole rest instead of the modern thick bar (`MMRest::isOldStyle`,
    /// `dom/mmrest.cpp:75-80`).
    pub single_measure_mm_rest_use_normal_rest: bool,
    /// `Sid::singleMeasureMMRestShowNumber` (`styledef.cpp:522`, true by
    /// default): the number `1` of a one-measure old-style multi-measure rest
    /// is drawn unless this is false (`MMRest::shouldShowNumberByDefault`,
    /// `dom/mmrest.cpp:57-68`).
    pub single_measure_mm_rest_show_number: bool,
    /// `Sid::mmRestShowMeasureNumberRange` (`styledef.cpp`, MM rest range
    /// group): when false the covered-measure range is not drawn. The
    /// Magnificat witness (`score_style.mss`) sets it to 0 and MuseScore
    /// 4.7.4 does not render the "[1-30]" range (PDF reference).
    pub mm_rest_show_measure_number_range: bool,
    /// `Sid::mmRestRangeBracketType` (`styledef.cpp:1251`):
    /// `MMRestRangeBracketType` 0 brackets, 1 parentheses, 2 none
    /// (`dom/mmrestrange.cpp:92-106`).
    pub mm_rest_range_bracket_type: u8,
    /// `Sid::mmRestRangeFontStyle` (`styledef.cpp:1256`), a `FontStyle` mask:
    /// 2 is italic (`types.h`).
    pub mm_rest_range_font_style: u8,
    /// Volta bracket style (`styledef.cpp:613-636,1972`): position above
    /// the staff, hook height, line width, label font and offset, alignment
    /// flags and autoplace clearance.
    // Source: MuseScore 4.7.4 `engraving/style/styledef.cpp:613-636,1972`.
    pub volta_pos_above_sp: f64,
    pub volta_hook_sp: f64,
    pub volta_line_width_sp: f64,
    pub volta_font_size: f64,
    pub volta_font_style: u8,
    pub volta_offset_x_sp: f64,
    pub volta_offset_y_sp: f64,
    pub volta_align_start_before_key_sig: bool,
    pub volta_align_end_left_of_barline: bool,
    pub volta_min_distance_sp: f64,
    /// Horizontal padding values used by `HorizontalSpacing::computePadding`
    /// and the padding table (`paddingtable.cpp:55-64, 94-104, 215-216`).
    pub min_note_distance_sp: f64,
    pub accidental_note_distance_sp: f64,
    /// Between two stacked accidentals (`Sid::accidentalDistance`,
    /// `styledef.cpp:243`).
    pub accidental_distance_sp: f64,
    /// Inside parentheses or brackets around an accidental
    /// (`Sid::bracketedAccidentalPadding`, `styledef.cpp:245`, 0.175 sp).
    pub bracketed_accidental_padding_sp: f64,
    pub dot_note_distance_sp: f64,
    pub dot_dot_distance_sp: f64,
    /// Fretboard-diagram and chord-symbol styles (`styledef.cpp:356-357,
    /// 440-462, 513, 1330-1360`): distances in staff spaces, dimensions,
    /// suffix, appearance flags and the two Edwin-fallback text sizes.
    pub harmony_fret_dist_sp: f64,
    pub min_harmony_distance_sp: f64,
    pub chord_alignment_to_fretboard: AlignH,
    /// Deprecated (`fretNumMag`, 2.0) kept for the style round trip.
    pub fret_num_mag: f64,
    pub fret_num_pos: i32,
    pub fret_placement: Placement,
    pub fret_y_sp: f64,
    pub fret_min_distance_sp: f64,
    pub fret_mag: f64,
    pub fret_strings: u8,
    pub fret_frets: u8,
    pub fret_nut: bool,
    pub fret_dot_spatium_size_sp: f64,
    pub fret_string_spacing_sp: f64,
    pub fret_fret_spacing_sp: f64,
    pub fret_orientation: u8,
    pub fret_nut_thickness_sp: f64,
    pub fret_use_custom_suffix: bool,
    pub fret_custom_suffix: String,
    pub barre_appearance_slur: bool,
    pub barre_line_width: f64,
    pub fret_show_fingerings: bool,
    pub fret_style_extended: bool,
    pub fret_num_font_size: f64,
    pub fret_num_font_spatium_dependent: bool,
    pub fret_fingering_font_size: f64,
    pub fret_fingering_font_spatium_dependent: bool,
    /// `Sid::stemSlashPosition` (2.0 sp, `styledef.cpp:240`): distance of
    /// the stem-slash start below the stem tip (for an up stem).
    pub stem_slash_position_sp: f64,
    /// `Sid::stemSlashAngle` (40 degrees, `styledef.cpp:241`).
    pub stem_slash_angle_deg: f64,
    /// `Sid::stemSlashThickness` (0.125 sp, `styledef.cpp:242`).
    pub stem_slash_thickness_sp: f64,
    /// `Sid::useStraightNoteFlags` (false by default, `styledef.cpp:216`):
    /// straight flags shorten the stem-slash hang (`tlayout.cpp:5245-5246`).
    pub use_straight_note_flags: bool,
    /// `Sid::useWideBeams` (false by default, `styledef.cpp:257`): wide
    /// beam spacing (1 sp instead of 0.75 sp), read by `BeamTremoloLayout`
    /// (`beamtremololayout.cpp:80`) and `StemLayout` (`stemlayout.cpp:64`).
    pub use_wide_beams: bool,
    /// Stroke widths and beam lengths from the style
    /// (`engraving/style/styledef.cpp:217,237-239,258`,
    /// `data/styles/legacy-style-defaults-v{1,2,3,302}.mss`). The defaults
    /// are the 4.7.4 ones; `style_legacy.rs` overrides the legacy values.
    /// `ledger_line_length_sp` is the extension on each side of a notehead
    /// (`ChordLayout::layoutLedgerLines`, `chordlayout.cpp`), not a total
    /// length (`Sid::ledgerLineLength`).
    pub stem_width_sp: f64,
    pub staff_line_width_sp: f64,
    pub ledger_line_width_sp: f64,
    pub ledger_line_length_sp: f64,
    /// `Sid::arpeggioNoteDistance` (`styledef.cpp:551`): gap between an
    /// arpeggio and the chord it belongs to (`ChordLayout::layoutPitched`,
    /// `chordlayout.cpp:208-220`). Pre-4.4 files write the capitalised typo
    /// `ArpeggioNoteDistance` (`style/style.cpp:429-430`); the legacy style
    /// defaults carry 0.5 sp (`legacy-style-defaults-v{1,2,3,302}.mss:315,
    /// 342`), against 0.4 sp in 4.7.4.
    pub arpeggio_note_distance_sp: f64,
    pub beam_width_sp: f64,
    pub beam_min_len_sp: f64,
    /// `Sid::hairpinLineWidth` (`styledef.cpp:288`), read by
    /// `TLayout::layoutHairpinSegment` (`tlayout.cpp:3017`); pre-4.4 files
    /// write it as `hairpinWidth` (`style/style.cpp:393-394`).
    pub hairpin_line_width_sp: f64,
    /// `Sid::slurEndWidth` (`styledef.cpp:562`): contour stroke width of a
    /// slur or tie (`dom/slur.cpp:347-350`, `dom/tie.cpp:209-212`).
    pub slur_end_width_sp: f64,
    /// `Sid::slurMidWidth` (`styledef.cpp:563`): mid thickness of a slur or
    /// tie (`SlurTieLayout::computeMidThickness`, `slurtielayout.cpp:3178-3185`).
    pub slur_mid_width_sp: f64,
    /// `Sid::tieEndWidth` (`styledef.cpp:566`): tie contour stroke width
    /// (`dom/tie.cpp:209-212`, `tdraw.cpp:3112`).
    pub tie_end_width_sp: f64,
    /// `Sid::tieMidWidth` (`styledef.cpp:567`): tie mid thickness
    /// (`dom/tie.cpp:214-217`, `slurtielayout.cpp:3178-3185`).
    pub tie_mid_width_sp: f64,
    /// `Sid::tiePlacementSingleNote` (`styledef.cpp:580`): tie placement when
    /// both ends are single notes (`SlurTieLayout::calculateIsInside`,
    /// `slurtielayout.cpp:3126-3153`). 4.7.4 default `OUTSIDE`.
    pub tie_placement_single_note: TiePlacement,
    /// `Sid::tiePlacementChord` (`styledef.cpp:581`): tie placement for
    /// chords. 4.7.4 default `OUTSIDE`; files before 4.2 are forced to
    /// `INSIDE` by `MStyle::read` (`style/style.cpp:695-699`).
    pub tie_placement_chord: TiePlacement,
    /// `Sid::tieDotsPlacement` (`styledef.cpp:582`): whether an outgoing tie
    /// clears the dots (`slurtielayout.cpp:2203-2210`).
    pub tie_dots_placement: TieDotsPlacement,
}

impl StyleSettings {
    /// Valeurs par défaut de MuseScore pour une version majeure donnée.
    ///
    /// Les tailles de page sont les mêmes (A4), mais les marges et certaines
    /// tailles de police diffèrent entre MuseScore 3.x et 4.x : les `.mscx`
    /// du corpus qui n'ont pas de `<Style>` produisent respectivement des
    /// marges de 10/20 mm et 15 mm, et des titres en 24 pt puis 22 pt.
    pub fn for_version(major: u32) -> Self {
        let legacy = major <= 3;
        let (spatium_mm, margins, composer_size, title_size, hairpin_height) = if legacy {
            // MuseScore 3.x : marges 10 mm (20 mm en bas), compositeur 12 pt.
            (1.764, (0.3937008, 0.7874016), 12.0, 24.0, 1.2)
        } else {
            // MuseScore 4.x : marges 15 mm, compositeur 10 pt.
            (1.75, (0.5905512, 0.5905512), 10.0, 22.0, 1.15)
        };
        let (vertical, bottom) = margins;
        Self {
            spatium_mm,
            page_width_in: 8.27,
            page_height_in: 11.69,
            page_even_left_margin_in: vertical,
            page_odd_left_margin_in: vertical,
            page_even_right_margin_in: vertical,
            page_odd_right_margin_in: vertical,
            page_even_top_margin_in: vertical,
            page_odd_top_margin_in: vertical,
            page_even_bottom_margin_in: bottom,
            page_odd_bottom_margin_in: bottom,
            page_two_sided: true,
            lyrics_placement: Placement::Below,
            page_count: 1,
            title_font_size: title_size,
            subtitle_font_size: 14.0,
            composer_font_size: composer_size,
            lyricist_font_size: composer_size,
            expression_font_size: 10.0,
            // `frameFontSize`: 12 pt in the legacy styles, 10 pt since 4.0
            // (`styledef.cpp:1433`).
            frame_font_size: if legacy { 12.0 } else { 10.0 },
            instrument_excerpt_font_size: 18.0,
            // `styledef.cpp:1564`: 9 pt in 4.x; legacy v1-v3 files use 8 pt.
            footer_font_size: if legacy { 8.0 } else { 9.0 },
            // `styledef.cpp:464-466,593-611,1547-1611`.
            show_header: !legacy,
            header_first_page: false,
            header_odd_even: true,
            even_header_l: if legacy {
                String::new()
            } else {
                "$p".to_owned()
            },
            even_header_c: String::new(),
            even_header_r: String::new(),
            odd_header_l: String::new(),
            odd_header_c: String::new(),
            odd_header_r: if legacy {
                String::new()
            } else {
                "$p".to_owned()
            },
            header_font_size: if legacy { 8.0 } else { 9.0 },
            header_font_style: 0,
            header_line_spacing: 1.0,
            header_font_spatium_dependent: false,
            header_offset_x_mm: 0.0,
            header_offset_y_mm: 0.0,
            show_footer: true,
            footer_first_page: true,
            footer_odd_even: true,
            even_footer_l: if legacy {
                "$p".to_owned()
            } else {
                String::new()
            },
            even_footer_c: if legacy {
                "$:copyright:".to_owned()
            } else {
                "$C".to_owned()
            },
            even_footer_r: String::new(),
            odd_footer_l: String::new(),
            odd_footer_c: if legacy {
                "$:copyright:".to_owned()
            } else {
                "$C".to_owned()
            },
            odd_footer_r: if legacy {
                "$p".to_owned()
            } else {
                String::new()
            },
            footer_font_style: 0,
            footer_line_spacing: 1.0,
            footer_font_spatium_dependent: false,
            footer_offset_x_mm: 0.0,
            footer_offset_y_mm: if legacy { 5.0 } else { 0.0 },
            copyright_font_size: if legacy { 8.0 } else { 9.0 },
            copyright_font_style: 0,
            copyright_line_spacing: 1.0,
            copyright_font_spatium_dependent: false,
            copyright_offset_x_mm: 0.0,
            copyright_offset_y_mm: if legacy { 5.0 } else { 0.0 },
            page_number_font_size: if legacy { 8.0 } else { 11.0 },
            page_number_font_style: if legacy { 0 } else { 1 },
            page_number_line_spacing: 1.0,
            page_number_font_spatium_dependent: false,
            page_number_offset_x_mm: 0.0,
            page_number_offset_y_mm: if legacy { 5.0 } else { 0.0 },
            show_page_number: true,
            show_page_number_one: false,
            page_number_odd_even: true,
            staff_header_footer_padding_sp: 1.0,
            dynamics_pos_above_sp: -1.0,
            dynamics_pos_below_sp: 2.0,
            hairpin_positions: HairpinPositions::default(),
            hairpin_height_sp: hairpin_height,
            // MuseScore 4.7.4 styledef.cpp Sid::dynamicsSize default is 1.0
            // ("percentage of the standard size"). Keep it as the default so a
            // score that does not write the value still renders at natural size.
            dynamics_size: Some(1.0),
            dynamics_above_vocal_staves: true,
            hide_empty_staves: false,
            dont_hide_staves_in_first_system: true,
            concert_pitch: false,
            create_multi_measure_rests: false,
            trill_always_show_cue_note: false,
            gen_courtesy_timesig: true,
            gen_courtesy_keysig: true,
            gen_courtesy_clef: true,
            keysig_courtesy_barline_mode: 2,
            timesig_courtesy_barline_mode: 0,
            keysig_naturals: KeySigNatural::None,
            keysig_show_naturals_changing_sharps_flats: true,
            min_empty_measures: if legacy { 2 } else { 1 },
            small_staff_mag: 0.7,
            // 4.7.4 defaults (`engraving/style/styledef.cpp:143,186,225,227`).
            // The legacy `.mss` compatibility files may override these; the
            // corpus files that need it carry an explicit `<Style>` value.
            bar_note_distance_sp: 1.25,
            header_to_line_start_distance_sp: 1.0,
            line_end_to_barline_distance_sp: 0.25,
            barline_to_line_start_distance_sp: 0.65,
            note_bar_distance_sp: 1.5,
            bar_accidental_distance_sp: 0.65,
            min_measure_width_sp: 8.0,
            system_header_time_sig_distance_sp: 2.0,
            // `engraving/style/styledef.cpp:147,149,185`.
            system_header_distance_sp: 2.5,
            end_bar_width_sp: 0.55,
            end_bar_distance_sp: 0.37,
            double_bar_width_sp: 0.18,
            double_bar_distance_sp: 0.37,
            repeat_barline_dot_separation_sp: 0.37,
            // `styledef.cpp:144,174-175,178-183,253-254`.
            bar_width_sp: 0.18,
            clef_left_margin_sp: 0.75,
            keysig_left_margin_sp: 0.5,
            timesig_left_margin_sp: 0.63,
            clef_key_right_margin_sp: 0.8,
            clef_key_distance_sp: 0.75,
            clef_timesig_distance_sp: 1.0,
            clef_barline_distance_sp: 0.5,
            key_timesig_distance_sp: 1.0,
            keysig_accidental_distance_sp: 0.3,
            keysig_natural_distance_sp: 0.4,
            page_printable_width_in: if legacy { 190.0 / 25.4 } else { 180.0 / 25.4 },
            enable_indentation_on_first_system: !legacy,
            first_system_indentation_sp: 5.0,
            last_system_fill_limit: 0.3,
            ragged_lines: None,
            credit_bold_runs: false,
            // 4.7.4 defaults (`engraving/style/styledef.cpp:52-70,139`).
            staff_distance_sp: 6.5,
            akkolade_distance_sp: 6.5,
            min_system_distance_sp: 8.5,
            max_system_distance_sp: 15.0,
            min_system_spread_sp: 8.5,
            enable_vertical_spread: true,
            spread_system: 2.5,
            spread_square_bracket: 1.2,
            spread_curly_bracket: 1.1,
            max_page_fill_spread_sp: 6.0,
            min_staff_spread_sp: 3.5,
            max_staff_spread_sp: 20.0,
            max_system_spread_sp: 32.0,
            max_akkolade_distance_sp: 6.5,
            staff_upper_border_sp: 7.0,
            staff_lower_border_sp: 7.0,
            frame_system_distance_sp: 7.0,
            system_frame_distance_sp: 7.0,
            padding_to_notation_above_sp: 2.0,
            padding_to_notation_below_sp: 2.0,
            instrument_name_offset_sp: 1.0,
            long_instrument_font_size: 10.0,
            short_instrument_font_size: 10.0,
            instrument_change_font_size: 10.0,
            staff_text_pos_above_sp: -1.0,
            staff_text_pos_below_sp: 2.5,
            // 4.7.4 defaults (`engraving/style/styledef.cpp:75-79,749-750`).
            min_vertical_distance_sp: 0.5,
            skyline_min_horizontal_clearance_sp: 0.25,
            // `styledef.cpp:1370,1371,1379`.
            rehearsal_mark_frame_padding_sp: 0.5,
            rehearsal_mark_frame_width_sp: 0.16,
            rehearsal_mark_frame_round_sp: 0.0,
            rehearsal_mark_min_distance_sp: 0.5,
            // `styledef.cpp:104,106`: 10 pt, spatium-dependent.
            lyrics_font_size: 10.0,
            lyrics_font_spatium_dependent: true,
            // `styledef.cpp:1149,1152,2181` and `:1363,1368`.
            tempo_font_size: 12.0,
            tempo_font_style: 1,
            tempo_musical_symbol_size: 20.0,
            musical_symbol_font_is_leland: !legacy,
            musical_text_font_is_leland: true,
            rehearsal_mark_font_size: 14.0,
            rehearsal_mark_font_style: 1,
            // `styledef.cpp:1212` (4.7.4) is false; MuseScore 3.x scaled
            // measure numbers with the staff, and 4.x scores saved by 4.7.3
            // carry true in their style file.
            measure_number_font_spatium_dependent: legacy,
            // `styledef.cpp:1214` (4.7.4): italic.
            measure_number_font_style: 2,
            // `styledef.cpp:467-471, 1215-1219, 1231`.
            show_measure_number: true,
            show_measure_number_one: false,
            measure_number_interval: 5,
            measure_number_system: true,
            measure_number_placement_mode: MeasureNumberPlacement::AboveSystem,
            measure_number_h_placement: AlignH::Left,
            measure_number_v_placement: Placement::Above,
            measure_number_align_to_barline: true,
            measure_number_pos_above_sp: -2.0,
            measure_number_pos_below_sp: 2.0,
            // `styledef.cpp:1220`.
            measure_number_min_distance_sp: 0.5,
            lyrics_pos_below_sp: 3.0,
            lyrics_min_top_distance_sp: 1.0,
            lyrics_min_bottom_distance_sp: 1.5,
            lyrics_line_height: 1.0,
            lyrics_min_distance_sp: if legacy { 0.0 } else { 0.25 },
            lyrics_dash_y_pos_ratio: 0.5,
            // 4.7.4 defaults (`styledef.cpp:80-83,89-91`).
            lyrics_dash_min_length_sp: 0.4,
            lyrics_dash_max_length_sp: 0.6,
            lyrics_dash_pad_sp: 0.05,
            lyrics_dash_force: true,
            lyrics_dash_line_thickness_sp: 0.1,
            lyrics_melisma_pad_sp: 0.2,
            // 4.7.4 defaults (`styledef.cpp:224, 229-230, 243-244, 264, 266,
            // 520-529, 1251, 1256`). The legacy 1.x–3.x `.mss` files omit the
            // two single-measure keys; `MStyle::value` falls back to the same
            // `styledef.cpp:521-522` defaults (true), and v450 writes them as
            // 1 (`legacy-style-defaults-v450.mss:412-413`).
            mm_rest_number_pos_sp: -0.5,
            mm_rest_number_mask_h_bar: true,
            mm_rest_between_staves: true,
            single_measure_mm_rest_use_normal_rest: true,
            single_measure_mm_rest_show_number: true,
            mm_rest_show_measure_number_range: false,
            mm_rest_range_bracket_type: 0,
            mm_rest_range_font_style: 2,
            // `styledef.cpp:613-636,1972` (4.7.4 defaults).
            volta_pos_above_sp: -3.0,
            volta_hook_sp: 2.2,
            volta_line_width_sp: 0.11,
            volta_font_size: 11.0,
            volta_font_style: 1,
            volta_offset_x_sp: 0.6,
            volta_offset_y_sp: 2.2,
            volta_align_start_before_key_sig: false,
            volta_align_end_left_of_barline: false,
            volta_min_distance_sp: 1.0,
            spacing_density: 1.0,
            measure_spacing: 1.5,
            min_note_distance_sp: 0.35,
            accidental_note_distance_sp: 0.25,
            accidental_distance_sp: 0.25,
            bracketed_accidental_padding_sp: 0.175,
            dot_note_distance_sp: 0.5,
            dot_dot_distance_sp: 0.65,
            // `styledef.cpp:356-357, 440-462, 513, 1330-1360` (4.7.4).
            harmony_fret_dist_sp: 1.0,
            min_harmony_distance_sp: 0.5,
            chord_alignment_to_fretboard: AlignH::HCenter,
            fret_num_mag: 2.0,
            fret_num_pos: 0,
            fret_placement: Placement::Above,
            fret_y_sp: 1.0,
            fret_min_distance_sp: 0.5,
            fret_mag: 1.0,
            fret_strings: 6,
            fret_frets: 4,
            fret_nut: true,
            fret_dot_spatium_size_sp: 0.5,
            fret_string_spacing_sp: 0.7,
            fret_fret_spacing_sp: 0.7,
            fret_orientation: 0,
            fret_nut_thickness_sp: 0.3,
            fret_use_custom_suffix: false,
            fret_custom_suffix: "fr".to_owned(),
            barre_appearance_slur: false,
            barre_line_width: 0.85,
            fret_show_fingerings: false,
            fret_style_extended: false,
            fret_num_font_size: 6.0,
            fret_num_font_spatium_dependent: true,
            fret_fingering_font_size: 6.0,
            fret_fingering_font_spatium_dependent: true,
            // 4.7.4 defaults (`engraving/style/styledef.cpp:216,240-242`).
            stem_slash_position_sp: 2.0,
            stem_slash_angle_deg: 40.0,
            stem_slash_thickness_sp: 0.125,
            use_straight_note_flags: false,
            use_wide_beams: false,
            // `styledef.cpp:217,237-239,258` 4.7.4 defaults; the legacy
            // default files carry per-generation values (`style_legacy.rs`).
            stem_width_sp: if legacy { 0.13 } else { 0.10 },
            staff_line_width_sp: if legacy { 0.08 } else { 0.11 },
            ledger_line_width_sp: 0.16,
            ledger_line_length_sp: if legacy { 0.38 } else { 0.33 },
            arpeggio_note_distance_sp: if legacy { 0.5 } else { 0.4 },
            beam_width_sp: 0.5,
            beam_min_len_sp: if legacy { 1.32 } else { 1.1 },
            // `styledef.cpp:288,562-563` 4.7.4 defaults; legacy v1-v3
            // (and v302, `style_legacy.rs`) carry the inherited values.
            hairpin_line_width_sp: if legacy { 0.13 } else { 0.12 },
            slur_end_width_sp: if legacy { 0.07 } else { 0.05 },
            slur_mid_width_sp: if legacy { 0.15 } else { 0.21 },
            // Pre-4.30 ties inherit the slur widths (`style/style.cpp:438-453`),
            // so the legacy generations keep those values too; v302 updates
            // both mid widths (`style_legacy.rs`).
            tie_end_width_sp: if legacy { 0.07 } else { 0.05 },
            tie_mid_width_sp: if legacy { 0.15 } else { 0.21 },
            // `styledef.cpp:580-582`: single-note ties stay OUTSIDE; chord
            // ties were forced INSIDE for files before 4.2 (`style.cpp:695-699`).
            tie_placement_single_note: TiePlacement::Outside,
            tie_placement_chord: if legacy {
                TiePlacement::Inside
            } else {
                TiePlacement::Outside
            },
            tie_dots_placement: TieDotsPlacement::Auto,
        }
    }

    /// Applique une valeur de `<Style>`.
    ///
    /// Les noms sont ceux du `.mscx` (`pageWidth`, `lyricsPlacement`…). Les
    /// valeurs non reconnues ou non numériques sont ignorées : le style garde
    /// alors sa valeur par défaut.
    pub fn set_value(&mut self, name: &str, value: &str) {
        let value = value.trim();
        match name {
            // MuseScore 4.x writes the key in lower case in `score_style.mss`
            // (`Sid::spatium`, styledef.cpp:752); 3.x inline styles use the
            // capitalised spelling.
            "spatium" | "Spatium" => Self::set_positive(&mut self.spatium_mm, value),
            "smallStaffMag" => Self::set_positive(&mut self.small_staff_mag, value),
            "pageWidth" => Self::set_positive(&mut self.page_width_in, value),
            "pageHeight" => Self::set_positive(&mut self.page_height_in, value),
            "pagePrintableWidth" => Self::set_positive(&mut self.page_printable_width_in, value),
            "enableIndentationOnFirstSystem" => {
                self.enable_indentation_on_first_system = flag(value);
            }
            "firstSystemIndentationValue" => {
                Self::set_number(&mut self.first_system_indentation_sp, value);
            }
            "lastSystemFillLimit" => Self::set_number(&mut self.last_system_fill_limit, value),
            "pageEvenLeftMargin" => Self::set_number(&mut self.page_even_left_margin_in, value),
            "pageOddLeftMargin" => Self::set_number(&mut self.page_odd_left_margin_in, value),
            "pageEvenRightMargin" => Self::set_number(&mut self.page_even_right_margin_in, value),
            "pageOddRightMargin" => Self::set_number(&mut self.page_odd_right_margin_in, value),
            "pageEvenTopMargin" => Self::set_number(&mut self.page_even_top_margin_in, value),
            "pageOddTopMargin" => Self::set_number(&mut self.page_odd_top_margin_in, value),
            "pageEvenBottomMargin" => Self::set_number(&mut self.page_even_bottom_margin_in, value),
            "pageOddBottomMargin" => Self::set_number(&mut self.page_odd_bottom_margin_in, value),
            "pageTwosided" => self.page_two_sided = flag(value),
            "lyricsPlacement" => Self::set_placement(&mut self.lyrics_placement, value),
            "titleFontSize" => Self::set_number(&mut self.title_font_size, value),
            "subtitleFontSize" => Self::set_number(&mut self.subtitle_font_size, value),
            "composerFontSize" => Self::set_number(&mut self.composer_font_size, value),
            "lyricistFontSize" => Self::set_number(&mut self.lyricist_font_size, value),
            "frameFontSize" => Self::set_number(&mut self.frame_font_size, value),
            "expressionFontSize" => Self::set_positive(&mut self.expression_font_size, value),
            "instrumentExcerptFontSize" => {
                Self::set_number(&mut self.instrument_excerpt_font_size, value);
            }
            // Page headers/footers (`style_header_footer.rs`).
            _ if self.set_header_footer_value(name, value) => {}
            "hairpinHeight" => Self::set_positive(&mut self.hairpin_height_sp, value),
            "dynamicsSize" => {
                if let Ok(v) = value.trim().parse::<f64>() {
                    if v > 0.0 {
                        self.dynamics_size = Some(v);
                    }
                }
            }
            "dynamicsHairpinsAboveForVocalStaves" => {
                self.dynamics_above_vocal_staves = flag(value);
            }
            "concertPitch" | "displayInConcertPitch" => self.concert_pitch = flag(value),
            "createMultiMeasureRests" => self.create_multi_measure_rests = flag(value),
            "trillAlwaysShowCueNote" => self.trill_always_show_cue_note = flag(value),
            "genCourtesyTimesig" => self.gen_courtesy_timesig = flag(value),
            "genCourtesyKeysig" => self.gen_courtesy_keysig = flag(value),
            "genCourtesyClef" => self.gen_courtesy_clef = flag(value),
            "keySigCourtesyBarlineMode" => {
                if let Ok(mode) = value.parse::<u8>() {
                    self.keysig_courtesy_barline_mode = mode;
                }
            }
            "timeSigCourtesyBarlineMode" => {
                if let Ok(mode) = value.parse::<u8>() {
                    self.timesig_courtesy_barline_mode = mode;
                }
            }
            "keySigNaturals" => {
                if let Some(kind) = KeySigNatural::from_value(value) {
                    self.keysig_naturals = kind;
                }
            }
            "keySigShowNaturalsChangingSharpsFlats" => {
                self.keysig_show_naturals_changing_sharps_flats = flag(value);
            }
            "minEmptyMeasures" => {
                if let Ok(count) = value.trim().parse::<usize>() {
                    self.min_empty_measures = count.max(1);
                }
            }
            "hideEmptyStaves" => self.hide_empty_staves = flag(value),
            "dontHideStavesInFirstSystem" => {
                self.dont_hide_staves_in_first_system = flag(value);
            }
            "barNoteDistance" => Self::set_positive(&mut self.bar_note_distance_sp, value),
            // `styledef.cpp:576-578`; the 4.5 rename of the line-end margin
            // is handled by `style/style.cpp:559-560`.
            "headerToLineStartDistance" => {
                Self::set_positive(&mut self.header_to_line_start_distance_sp, value);
            }
            "lineEndToBarlineDistance" | "lineEndToSystemEndDistance" => {
                Self::set_positive(&mut self.line_end_to_barline_distance_sp, value);
            }
            "barlineToLineStartDistance" => {
                Self::set_positive(&mut self.barline_to_line_start_distance_sp, value);
            }
            "noteBarDistance" => Self::set_positive(&mut self.note_bar_distance_sp, value),
            "barAccidentalDistance" => {
                Self::set_positive(&mut self.bar_accidental_distance_sp, value);
            }
            "minMeasureWidth" => Self::set_positive(&mut self.min_measure_width_sp, value),
            "systemHeaderTimeSigDistance" => {
                Self::set_positive(&mut self.system_header_time_sig_distance_sp, value);
            }
            "systemHeaderDistance" => {
                Self::set_positive(&mut self.system_header_distance_sp, value);
            }
            "endBarWidth" => Self::set_positive(&mut self.end_bar_width_sp, value),
            "endBarDistance" => Self::set_positive(&mut self.end_bar_distance_sp, value),
            "doubleBarWidth" => Self::set_positive(&mut self.double_bar_width_sp, value),
            "doubleBarDistance" => Self::set_positive(&mut self.double_bar_distance_sp, value),
            "repeatBarlineDotSeparation" => {
                Self::set_positive(&mut self.repeat_barline_dot_separation_sp, value)
            }
            "barWidth" => Self::set_positive(&mut self.bar_width_sp, value),
            "clefLeftMargin" => Self::set_positive(&mut self.clef_left_margin_sp, value),
            "keysigLeftMargin" => Self::set_positive(&mut self.keysig_left_margin_sp, value),
            "timesigLeftMargin" => Self::set_positive(&mut self.timesig_left_margin_sp, value),
            "clefKeyRightMargin" => {
                Self::set_positive(&mut self.clef_key_right_margin_sp, value);
            }
            "clefKeyDistance" => Self::set_positive(&mut self.clef_key_distance_sp, value),
            "clefTimesigDistance" => {
                Self::set_positive(&mut self.clef_timesig_distance_sp, value);
            }
            "clefBarlineDistance" => {
                Self::set_positive(&mut self.clef_barline_distance_sp, value);
            }
            "keyTimesigDistance" => Self::set_positive(&mut self.key_timesig_distance_sp, value),
            "keysigAccidentalDistance" => {
                Self::set_positive(&mut self.keysig_accidental_distance_sp, value);
            }
            "keysigNaturalDistance" => {
                Self::set_positive(&mut self.keysig_natural_distance_sp, value);
            }
            "staffDistance" => Self::set_positive(&mut self.staff_distance_sp, value),
            "akkoladeDistance" => Self::set_positive(&mut self.akkolade_distance_sp, value),
            "minSystemDistance" => Self::set_positive(&mut self.min_system_distance_sp, value),
            "maxSystemDistance" => Self::set_positive(&mut self.max_system_distance_sp, value),
            "minSystemSpread" => Self::set_positive(&mut self.min_system_spread_sp, value),
            "enableVerticalSpread" => self.enable_vertical_spread = flag(value),
            "spreadSystem" => Self::set_positive(&mut self.spread_system, value),
            "spreadSquareBracket" => Self::set_positive(&mut self.spread_square_bracket, value),
            "spreadCurlyBracket" => Self::set_positive(&mut self.spread_curly_bracket, value),
            "maxPageFillSpread" => Self::set_positive(&mut self.max_page_fill_spread_sp, value),
            "minStaffSpread" => Self::set_positive(&mut self.min_staff_spread_sp, value),
            "maxStaffSpread" => Self::set_positive(&mut self.max_staff_spread_sp, value),
            "maxSystemSpread" => Self::set_positive(&mut self.max_system_spread_sp, value),
            "maxAkkoladeDistance" => {
                Self::set_positive(&mut self.max_akkolade_distance_sp, value);
            }
            "staffUpperBorder" => Self::set_positive(&mut self.staff_upper_border_sp, value),
            "staffLowerBorder" => Self::set_positive(&mut self.staff_lower_border_sp, value),
            "systemFrameDistance" => Self::set_number(&mut self.system_frame_distance_sp, value),
            "frameSystemDistance" => Self::set_positive(&mut self.frame_system_distance_sp, value),
            "paddingToNotationAbove" => {
                Self::set_number(&mut self.padding_to_notation_above_sp, value);
            }
            "paddingToNotationBelow" => {
                Self::set_number(&mut self.padding_to_notation_below_sp, value);
            }
            "instrumentNameOffset" => {
                Self::set_positive(&mut self.instrument_name_offset_sp, value);
            }
            "longInstrumentFontSize" => {
                Self::set_positive(&mut self.long_instrument_font_size, value)
            }
            "shortInstrumentFontSize" => {
                Self::set_positive(&mut self.short_instrument_font_size, value);
            }
            "minVerticalDistance" => {
                Self::set_positive(&mut self.min_vertical_distance_sp, value);
            }
            "skylineMinHorizontalClearance" => {
                Self::set_positive(&mut self.skyline_min_horizontal_clearance_sp, value);
            }
            "rehearsalMarkFramePadding" => {
                Self::set_number(&mut self.rehearsal_mark_frame_padding_sp, value);
            }
            "rehearsalMarkFrameWidth" => {
                Self::set_number(&mut self.rehearsal_mark_frame_width_sp, value);
            }
            "rehearsalMarkFrameRound" => {
                if let Ok(v) = value.trim().parse::<f64>() {
                    self.rehearsal_mark_frame_round_sp = v.max(0.0);
                }
            }
            "rehearsalMarkMinDistance" => {
                Self::set_number(&mut self.rehearsal_mark_min_distance_sp, value);
            }
            "lyricsOddFontSize" => Self::set_positive(&mut self.lyrics_font_size, value),
            "lyricsOddFontSpatiumDependent" => {
                self.lyrics_font_spatium_dependent = flag(value);
            }
            "tempoFontSize" => Self::set_positive(&mut self.tempo_font_size, value),
            "tempoFontStyle" => {
                if let Ok(style) = value.parse::<u8>() {
                    self.tempo_font_style = style;
                }
            }
            "tempoMusicalSymbolSize" => {
                Self::set_positive(&mut self.tempo_musical_symbol_size, value);
            }
            "musicalTextFont" => {
                self.musical_text_font_is_leland = value.to_ascii_lowercase().starts_with("leland");
            }
            "musicalSymbolFont" => {
                self.musical_symbol_font_is_leland =
                    value.to_ascii_lowercase().starts_with("leland");
            }
            "rehearsalMarkFontSize" => {
                Self::set_positive(&mut self.rehearsal_mark_font_size, value);
            }
            "rehearsalMarkFontStyle" => {
                if let Ok(style) = value.parse::<u8>() {
                    self.rehearsal_mark_font_style = style;
                }
            }
            "measureNumberFontSpatiumDependent" => {
                self.measure_number_font_spatium_dependent = flag(value);
            }
            "measureNumberFontStyle" => {
                if let Ok(style) = value.parse::<u8>() {
                    self.measure_number_font_style = style;
                }
            }
            // Measure-number rules (`styledef.cpp:467-471, 1215-1231`).
            "showMeasureNumber" => self.show_measure_number = flag(value),
            "showMeasureNumberOne" => self.show_measure_number_one = flag(value),
            "measureNumberInterval" => {
                if let Ok(interval) = value.parse::<i32>() {
                    if interval > 0 {
                        self.measure_number_interval = interval;
                    }
                }
            }
            "measureNumberSystem" => self.measure_number_system = flag(value),
            "measureNumberPlacementMode" => {
                if let Some(mode) = MeasureNumberPlacement::from_xml(value) {
                    self.measure_number_placement_mode = mode;
                }
            }
            // Pre-4.6 compatibility (`style/style.cpp:620-622`): the old
            // boolean selected ON_ALL_STAVES or ABOVE_SYSTEM.
            "measureNumberAllStaves" | "measureNumberAllStaffs" => {
                self.measure_number_placement_mode = if flag(value) {
                    MeasureNumberPlacement::OnAllStaves
                } else {
                    MeasureNumberPlacement::AboveSystem
                };
            }
            "measureNumberHPlacement" => {
                if let Some((align, legacy)) = AlignH::from_style_value(value) {
                    self.measure_number_h_placement = align;
                    // `style/style.cpp:609-612`: before 4.6 a non-left
                    // placement came from the legacy PlacementH and meant
                    // "centred on the measure", so align-to-barline was off.
                    if legacy && align != AlignH::Left {
                        self.measure_number_align_to_barline = false;
                    }
                }
            }
            "measureNumberVPlacement" => {
                Self::set_placement(&mut self.measure_number_v_placement, value);
            }
            "measureNumberAlignToBarline" => {
                self.measure_number_align_to_barline = flag(value);
            }
            // Pre-4.4 typo: `measureNumberOffset` is the old name of
            // `measureNumberPosAbove` (`style/style.cpp:461-462`). The
            // readers remap it before calling `set_value`; accepting it here
            // too keeps direct style strings working.
            "measureNumberPosAbove" | "measureNumberOffset" => {
                if let Some(y) = value.split(',').nth(1) {
                    Self::set_signed(&mut self.measure_number_pos_above_sp, y);
                } else {
                    Self::set_signed(&mut self.measure_number_pos_above_sp, value);
                }
            }
            "measureNumberPosBelow" => {
                if let Some(y) = value.split(',').nth(1) {
                    Self::set_signed(&mut self.measure_number_pos_below_sp, y);
                } else {
                    Self::set_signed(&mut self.measure_number_pos_below_sp, value);
                }
            }
            // `measureNumberAlign` (`styledef.cpp:1221`). Only files before
            // 4.60 convert its horizontal value to `measureNumberHPlacement`
            // (`style/style.cpp:656-664`); the readers gate that conversion.
            // This generic setter is used by the legacy defaults table.
            "measureNumberAlign" => {
                if let Some(align) = AlignH::from_align_value(value) {
                    match align {
                        AlignH::HCenter => self.measure_number_h_placement = AlignH::HCenter,
                        AlignH::Left => self.measure_number_h_placement = AlignH::Left,
                        _ => {}
                    }
                }
            }
            "measureNumberMinDistance" => {
                Self::set_number(&mut self.measure_number_min_distance_sp, value);
            }
            // Points too: `x,y`, only `y` kept.
            "dynamicsPosAbove" => {
                if let Some(y) = value.split(',').nth(1) {
                    Self::set_signed(&mut self.dynamics_pos_above_sp, y);
                }
            }
            "dynamicsPosBelow" => {
                if let Some(y) = value.split(',').nth(1) {
                    Self::set_signed(&mut self.dynamics_pos_below_sp, y);
                }
            }
            // `lyricsPosBelow` is a PointF in MuseScore; only its y matters
            // for the vertical pass (`lyricslayout.cpp:849`).
            "lyricsPosBelow" => {
                if let Some(y) = value.split(',').nth(1) {
                    Self::set_positive(&mut self.lyrics_pos_below_sp, y);
                }
            }
            "lyricsMinTopDistance" => {
                Self::set_positive(&mut self.lyrics_min_top_distance_sp, value);
            }
            "lyricsMinBottomDistance" => {
                Self::set_positive(&mut self.lyrics_min_bottom_distance_sp, value);
            }
            "lyricsLineHeight" => Self::set_positive(&mut self.lyrics_line_height, value),
            "lyricsMinDistance" => Self::set_number(&mut self.lyrics_min_distance_sp, value),
            "lyricsDashYposRatio" => Self::set_number(&mut self.lyrics_dash_y_pos_ratio, value),
            "lyricsDashMinLength" => {
                Self::set_positive(&mut self.lyrics_dash_min_length_sp, value);
            }
            "lyricsDashMaxLength" => {
                Self::set_positive(&mut self.lyrics_dash_max_length_sp, value);
            }
            "lyricsDashPad" => Self::set_number(&mut self.lyrics_dash_pad_sp, value),
            "lyricsDashForce" => self.lyrics_dash_force = flag(value),
            "lyricsDashLineThickness" => {
                Self::set_positive(&mut self.lyrics_dash_line_thickness_sp, value);
            }
            "lyricsMelismaPad" => Self::set_number(&mut self.lyrics_melisma_pad_sp, value),
            // Signed: the default and most scores write a negative value
            // (above the middle line), which `set_number` would reject.
            "mmRestNumberPos" => Self::set_signed(&mut self.mm_rest_number_pos_sp, value),
            "mmRestNumberMaskHBar" => self.mm_rest_number_mask_h_bar = flag(value),
            "mmRestBetweenStaves" => self.mm_rest_between_staves = flag(value),
            "singleMeasureMMRestUseNormalRest" => {
                self.single_measure_mm_rest_use_normal_rest = flag(value);
            }
            "singleMeasureMMRestShowNumber" => {
                self.single_measure_mm_rest_show_number = flag(value);
            }
            "mmRestShowMeasureNumberRange" | "mmRestShowRange" => {
                self.mm_rest_show_measure_number_range = flag(value)
            }
            "mmRestRangeBracketType" => {
                if let Ok(kind) = value.parse::<u8>() {
                    self.mm_rest_range_bracket_type = kind;
                }
            }
            "mmRestRangeFontStyle" => {
                if let Ok(style) = value.parse::<u8>() {
                    self.mm_rest_range_font_style = style;
                }
            }
            // Instrument-change font size (`styledef.cpp:1614`).
            "instrumentChangeFontSize" => {
                Self::set_positive(&mut self.instrument_change_font_size, value);
            }
            // Staff-text position (`styledef.cpp:1319-1320`; legacy names
            // `staffPosAbove/Below`, `style.cpp:518-525`).
            "staffTextPosAbove" | "staffPosAbove" => {
                if let Some(y) = value.split(',').nth(1) {
                    Self::set_signed(&mut self.staff_text_pos_above_sp, y);
                } else {
                    Self::set_signed(&mut self.staff_text_pos_above_sp, value);
                }
            }
            "staffTextPosBelow" | "staffPosBelow" => {
                if let Some(y) = value.split(',').nth(1) {
                    Self::set_signed(&mut self.staff_text_pos_below_sp, y);
                } else {
                    Self::set_signed(&mut self.staff_text_pos_below_sp, value);
                }
            }
            // Volta bracket style (`styledef.cpp:613-636,1972`).
            "voltaPosAbove" => {
                if let Some(y) = value.split(',').nth(1) {
                    Self::set_signed(&mut self.volta_pos_above_sp, y);
                }
            }
            "voltaHook" => Self::set_positive(&mut self.volta_hook_sp, value),
            "voltaLineWidth" => Self::set_positive(&mut self.volta_line_width_sp, value),
            "voltaFontSize" => Self::set_positive(&mut self.volta_font_size, value),
            "voltaFontStyle" => {
                if let Ok(style) = value.parse::<u8>() {
                    self.volta_font_style = style;
                }
            }
            "voltaOffset" => {
                let mut parts = value.split(',');
                if let (Some(x), Some(y)) = (parts.next(), parts.next()) {
                    Self::set_signed(&mut self.volta_offset_x_sp, x);
                    Self::set_number(&mut self.volta_offset_y_sp, y);
                }
            }
            "voltaAlignStartBeforeKeySig" => {
                self.volta_align_start_before_key_sig = flag(value);
            }
            "voltaAlignEndLeftOfBarline" => {
                self.volta_align_end_left_of_barline = flag(value);
            }
            "voltaMinDistance" => Self::set_positive(&mut self.volta_min_distance_sp, value),
            "spacingDensity" => Self::set_positive(&mut self.spacing_density, value),
            "measureSpacing" => Self::set_positive(&mut self.measure_spacing, value),
            "minNoteDistance" => Self::set_number(&mut self.min_note_distance_sp, value),
            "accidentalDistance" => {
                Self::set_number(&mut self.accidental_distance_sp, value);
            }
            "accidentalNoteDistance" => {
                Self::set_number(&mut self.accidental_note_distance_sp, value);
            }
            "bracketedAccidentalPadding" => {
                Self::set_number(&mut self.bracketed_accidental_padding_sp, value);
            }
            "dotNoteDistance" => Self::set_positive(&mut self.dot_note_distance_sp, value),
            "dotDotDistance" => Self::set_positive(&mut self.dot_dot_distance_sp, value),
            // Fretboard diagrams and chord symbols (`styledef.cpp:356-357,
            // 440-462, 513, 1330-1360`).
            "harmonyFretDist" => Self::set_number(&mut self.harmony_fret_dist_sp, value),
            "minHarmonyDistance" => {
                Self::set_number(&mut self.min_harmony_distance_sp, value);
            }
            "chordAlignmentToFretboard" => {
                if let Some((align, _)) = AlignH::from_style_value(value) {
                    self.chord_alignment_to_fretboard = align;
                }
            }
            "fretNumMag" => Self::set_number(&mut self.fret_num_mag, value),
            "fretPlacement" => Self::set_placement(&mut self.fret_placement, value),
            "fretNumPos" => {
                if let Ok(position) = value.parse::<i32>() {
                    self.fret_num_pos = position;
                }
            }
            "fretY" => Self::set_number(&mut self.fret_y_sp, value),
            "fretMinDistance" => Self::set_number(&mut self.fret_min_distance_sp, value),
            "fretMag" => Self::set_positive(&mut self.fret_mag, value),
            "fretStrings" => {
                if let Ok(count) = value.parse::<u8>() {
                    if count > 0 {
                        self.fret_strings = count;
                    }
                }
            }
            "fretFrets" => {
                if let Ok(count) = value.parse::<u8>() {
                    if count > 0 {
                        self.fret_frets = count;
                    }
                }
            }
            "fretNut" => self.fret_nut = flag(value),
            "fretDotSpatiumSize" => {
                Self::set_number(&mut self.fret_dot_spatium_size_sp, value);
            }
            "fretStringSpacing" => {
                Self::set_number(&mut self.fret_string_spacing_sp, value);
            }
            "fretFretSpacing" => Self::set_number(&mut self.fret_fret_spacing_sp, value),
            "fretOrientation" => {
                if let Ok(orientation) = value.parse::<u8>() {
                    self.fret_orientation = orientation;
                }
            }
            "fretNutThickness" => Self::set_number(&mut self.fret_nut_thickness_sp, value),
            "fretUseCustomSuffix" => self.fret_use_custom_suffix = flag(value),
            "fretCustomSuffix" => self.fret_custom_suffix = value.to_owned(),
            "barreAppearanceSlur" => self.barre_appearance_slur = flag(value),
            "barreLineWidth" => Self::set_positive(&mut self.barre_line_width, value),
            "fretShowFingerings" => self.fret_show_fingerings = flag(value),
            "fretStyleExtended" => self.fret_style_extended = flag(value),
            "fretDiagramFretNumberFontSize" => {
                Self::set_positive(&mut self.fret_num_font_size, value);
            }
            "fretDiagramFretNumberFontSpatiumDependent" => {
                self.fret_num_font_spatium_dependent = flag(value);
            }
            "fretDiagramFingeringFontSize" => {
                Self::set_positive(&mut self.fret_fingering_font_size, value);
            }
            "fretDiagramFingeringFontSpatiumDependent" => {
                self.fret_fingering_font_spatium_dependent = flag(value);
            }
            // Stem slash and note-flag style (`styledef.cpp:216,240-242`).
            "stemSlashPosition" => {
                Self::set_positive(&mut self.stem_slash_position_sp, value);
            }
            "stemSlashAngle" => {
                Self::set_number(&mut self.stem_slash_angle_deg, value);
            }
            "stemSlashThickness" => {
                Self::set_positive(&mut self.stem_slash_thickness_sp, value);
            }
            "useStraightNoteFlags" => {
                self.use_straight_note_flags = flag(value);
            }
            "useWideBeams" => self.use_wide_beams = flag(value),
            "stemWidth" => Self::set_positive(&mut self.stem_width_sp, value),
            "staffLineWidth" => Self::set_positive(&mut self.staff_line_width_sp, value),
            "ledgerLineWidth" => Self::set_positive(&mut self.ledger_line_width_sp, value),
            "ledgerLineLength" => Self::set_positive(&mut self.ledger_line_length_sp, value),
            // Pre-4.4 files write `ArpeggioNoteDistance` (`style/style.cpp:429-430`).
            "arpeggioNoteDistance" | "ArpeggioNoteDistance" => {
                Self::set_positive(&mut self.arpeggio_note_distance_sp, value);
            }
            "beamWidth" => Self::set_positive(&mut self.beam_width_sp, value),
            "beamMinLen" => Self::set_positive(&mut self.beam_min_len_sp, value),
            // `style/style.cpp:393-394` (`hairpinWidth`, pre-4.4 typo).
            "hairpinLineWidth" | "hairpinWidth" => {
                Self::set_positive(&mut self.hairpin_line_width_sp, value);
            }
            "slurEndWidth" => Self::set_positive(&mut self.slur_end_width_sp, value),
            "slurMidWidth" => Self::set_positive(&mut self.slur_mid_width_sp, value),
            "tieEndWidth" => Self::set_positive(&mut self.tie_end_width_sp, value),
            "tieMidWidth" => Self::set_positive(&mut self.tie_mid_width_sp, value),
            "tiePlacementSingleNote" => {
                self.tie_placement_single_note = TiePlacement::from_xml(value);
            }
            "tiePlacementChord" => {
                self.tie_placement_chord = TiePlacement::from_xml(value);
            }
            "tieDotsPlacement" => {
                self.tie_dots_placement = TieDotsPlacement::from_xml(value);
            }
            _ => {}
        }
    }

    fn set_number(field: &mut f64, value: &str) {
        if let Ok(number) = value.parse::<f64>() {
            if number >= 0.0 && number.is_finite() {
                *field = number;
            }
        }
    }

    fn set_signed(field: &mut f64, value: &str) {
        if let Ok(number) = value.parse::<f64>() {
            if number.is_finite() {
                *field = number;
            }
        }
    }

    fn set_positive(field: &mut f64, value: &str) {
        if let Ok(number) = value.parse::<f64>() {
            if number > 0.0 && number.is_finite() {
                *field = number;
            }
        }
    }

    /// Lit un placement de style. MuseScore 4 écrit `PlacementV` en entier
    /// (`Above = 0`, `Below = 1`, `engraving/types/types.h`) ; les fichiers 3.x
    /// utilisent les graphies `above`/`below`. Une valeur inconnue est ignorée.
    fn set_placement(field: &mut Placement, value: &str) {
        match value {
            "0" | "above" => *field = Placement::Above,
            "1" | "below" => *field = Placement::Below,
            _ => {}
        }
    }

    /// Dixièmes par pouce (`INCH / millimeters * tenths`).
    pub fn tenths_per_inch(&self) -> f64 {
        25.4 * f64::from(TENTHS) / (4.0 * self.spatium_mm)
    }

    /// Dixièmes par millimètre.
    pub fn tenths_per_mm(&self) -> f64 {
        f64::from(TENTHS) / (4.0 * self.spatium_mm)
    }

    /// Dixièmes par spatium (toujours 10).
    pub fn tenths_per_spatium(&self) -> f64 {
        f64::from(TENTHS) / 4.0
    }

    /// Largeur de page en dixièmes.
    pub fn page_width_tenths(&self) -> f64 {
        self.tenths_from_inches(self.page_width_in)
    }

    /// Hauteur de page en dixièmes.
    pub fn page_height_tenths(&self) -> f64 {
        self.tenths_from_inches(self.page_height_in)
    }

    /// Convertit des pouces en dixièmes.
    pub fn tenths_from_inches(&self, inches: f64) -> f64 {
        inches * self.tenths_per_inch()
    }

    /// Convertit des millimètres en dixièmes.
    pub fn tenths_from_mm(&self, millimeters: f64) -> f64 {
        millimeters * self.tenths_per_mm()
    }

    /// Décalage vertical du style « subtitle » sous le haut du cadre.
    ///
    /// MuseScore place le sous-titre 10 mm sous le titre ; la position est
    /// indépendante du format de page et du contenu des autres textes.
    pub fn subtitle_offset_tenths(&self) -> f64 {
        self.tenths_from_mm(10.0)
    }

    /// Hauteur d'un cadre vertical en dixièmes.
    ///
    /// La hauteur d'un `VBox` est stockée en spatiums ; elle sert au calcul de
    /// `default-y` des crédits alignés en bas (`textAsCreditWords` soustrait
    /// `parentHeight(text)`).
    pub fn vbox_height_tenths(&self, height_spatium: f64) -> f64 {
        height_spatium * self.tenths_per_spatium()
    }

    /// Taille de police par défaut d'un style de crédit.
    pub fn credit_font_size(&self, style: &CreditStyle) -> f64 {
        match style {
            CreditStyle::Title => self.title_font_size,
            CreditStyle::Subtitle => self.subtitle_font_size,
            CreditStyle::Composer => self.composer_font_size,
            CreditStyle::Lyricist => self.lyricist_font_size,
            CreditStyle::Other(name) => match name.to_ascii_lowercase().as_str() {
                "frame" => self.frame_font_size,
                "instrument_excerpt" => self.instrument_excerpt_font_size,
                "rights" => self.footer_font_size,
                // Style inconnu : MuseScore retombe sur la police des textes
                // de portée (`staffTextFontSize`, 10 pt par défaut).
                _ => 10.0,
            },
        }
    }
}

/// Distances of the hairpin axis, in spatia, from the top line (above,
/// negative) and from the bottom line (below).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HairpinPositions {
    /// `hairpinPosAbove`.
    pub above: f64,
    /// `hairpinPosBelow`.
    pub below: f64,
    /// `hairpinLinePosAbove`, for those drawn as a line.
    pub line_above: f64,
    /// `hairpinLinePosBelow`.
    pub line_below: f64,
}

impl HairpinPositions {
    /// `ReadStyleHook::styleDefaultByMscVersion`
    /// (`rw/compat/readstyle.cpp`): a file keeps the style defaults of the
    /// version that wrote it, here `<museScore version>` without its dot
    /// (`301` for 3.01).
    pub fn for_msc_version(version: u32) -> Self {
        let (above, below, line_above, line_below) = match version {
            0..=301 => (-3.5, 3.5, -3.0, 4.0),
            302..=399 => (-2.0, 2.0, -3.0, 4.0),
            _ => return Self::default(),
        };
        Self {
            above,
            below,
            line_above,
            line_below,
        }
    }
}

impl Default for HairpinPositions {
    /// The current values (`styledef.cpp`).
    fn default() -> Self {
        Self {
            above: -1.75,
            below: 1.75,
            line_above: -1.0,
            line_below: 2.0,
        }
    }
}

impl Default for StyleSettings {
    fn default() -> Self {
        Self::for_version(4)
    }
}

/// Lit un booléen de style (`0`/`1`).
fn flag(value: &str) -> bool {
    !matches!(value, "0" | "false")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_staff_mag_depuis_le_style() {
        let mut style = StyleSettings::default();
        style.set_value("smallStaffMag", "0.9");
        assert!((style.small_staff_mag - 0.9).abs() < 1e-9);
    }

    #[test]
    fn marges_par_defaut_selon_la_version() {
        let v3 = StyleSettings::for_version(3);
        // Spatium par défaut 1,764 mm : 11,69 in valent 1683,25 dixièmes.
        assert!((v3.page_height_tenths() - 1683.25).abs() < 0.01);
        assert!((v3.tenths_from_inches(v3.page_odd_top_margin_in) - 56.69).abs() < 0.01);
        assert!((v3.tenths_from_inches(v3.page_odd_bottom_margin_in) - 113.3787).abs() < 0.01);

        let v4 = StyleSettings::for_version(4);
        assert!((v4.page_width_tenths() - 1200.33).abs() < 0.01);
        assert!((v4.tenths_from_inches(v4.page_odd_top_margin_in) - 85.71).abs() < 0.01);
        assert_eq!(v4.title_font_size, 22.0);
        assert_eq!(v3.title_font_size, 24.0);
        // `lyricsPlacement` par défaut : below, dans les deux versions.
        assert_eq!(v3.lyrics_placement, Placement::Below);
        assert_eq!(v4.lyrics_placement, Placement::Below);
    }

    #[test]
    fn surcharges_de_style() {
        let mut style = StyleSettings::for_version(4);
        style.set_value("Spatium", "1.76389");
        style.set_value("pageWidth", "8.5");
        style.set_value("pageHeight", "11");
        style.set_value("pageOddLeftMargin", "0.393701");
        style.set_value("lyricsPlacement", "above");
        style.set_value("titleFontSize", "30");

        assert!((style.page_width_tenths() - 1224.0).abs() < 0.01);
        assert!((style.page_height_tenths() - 1584.0).abs() < 0.01);
        assert!((style.tenths_from_inches(style.page_odd_left_margin_in) - 56.69).abs() < 0.01);
        assert_eq!(style.lyrics_placement, Placement::Above);
        assert_eq!(style.title_font_size, 30.0);

        // Une marge nulle est valide (MuseScore l'accepte) ; un spatium nul
        // serait invalide et garde sa valeur.
        style.set_value("pageEvenTopMargin", "0");
        assert_eq!(style.page_even_top_margin_in, 0.0);
        style.set_value("Spatium", "0");
        assert!(style.spatium_mm > 0.0);
    }

    #[test]
    fn tempo_and_rehearsal_mark_styles_are_read() {
        let mut style = StyleSettings::for_version(4);
        // 4.7.4 defaults: 12 pt bold tempo with a 20 pt symbol, 14 pt bold
        // rehearsal mark (`styledef.cpp:1149,1152,2181,1363,1368`).
        assert_eq!(style.tempo_font_size, 12.0);
        assert_eq!(style.tempo_font_style, 1);
        assert_eq!(style.tempo_musical_symbol_size, 20.0);
        assert_eq!(style.rehearsal_mark_font_size, 14.0);
        assert_eq!(style.rehearsal_mark_font_style, 1);
        assert!(style.musical_text_font_is_leland);
        style.set_value("musicalTextFont", "MScore Text");
        assert!(!style.musical_text_font_is_leland);
        style.set_value("musicalTextFont", "Leland Text");
        assert!(style.musical_text_font_is_leland);
        style.set_value("tempoFontSize", "10");
        style.set_value("tempoFontStyle", "3");
        style.set_value("tempoMusicalSymbolSize", "16");
        style.set_value("rehearsalMarkFontSize", "11");
        style.set_value("rehearsalMarkFontStyle", "0");
        style.set_value("rehearsalMarkFrameRound", "0.25");
        assert_eq!(style.tempo_font_size, 10.0);
        assert_eq!(style.tempo_font_style, 3);
        assert_eq!(style.tempo_musical_symbol_size, 16.0);
        assert_eq!(style.rehearsal_mark_font_size, 11.0);
        assert_eq!(style.rehearsal_mark_font_style, 0);
        assert_eq!(style.rehearsal_mark_frame_round_sp, 0.25);
    }

    #[test]
    fn mmrest_number_style_est_signe() {
        // `styledef.cpp:527,529`: -0.5 sp and masking on by default. A score
        // may write a positive value (number below the middle line) or turn
        // the mask off; `set_number` rejects negatives, hence `set_signed`.
        let mut style = StyleSettings::for_version(4);
        assert!((style.mm_rest_number_pos_sp + 0.5).abs() < 1e-9);
        assert!(style.mm_rest_number_mask_h_bar);
        style.set_value("mmRestNumberPos", "-2");
        assert!((style.mm_rest_number_pos_sp + 2.0).abs() < 1e-9);
        style.set_value("mmRestNumberPos", "1.5");
        assert!((style.mm_rest_number_pos_sp - 1.5).abs() < 1e-9);
        style.set_value("mmRestNumberMaskHBar", "0");
        assert!(!style.mm_rest_number_mask_h_bar);
    }

    #[test]
    fn volta_style_is_read_and_keeps_its_legacy_defaults() {
        let style = StyleSettings::for_version(4);
        assert_eq!(style.volta_pos_above_sp, -3.0);
        assert_eq!(style.volta_hook_sp, 2.2);
        assert_eq!(style.volta_line_width_sp, 0.11);
        assert_eq!(style.volta_font_size, 11.0);
        assert_eq!(style.volta_font_style, 1);
        assert_eq!(style.volta_offset_x_sp, 0.6);
        assert_eq!(style.volta_offset_y_sp, 2.2);
        assert!(!style.volta_align_start_before_key_sig);
        assert!(!style.volta_align_end_left_of_barline);
        assert_eq!(style.volta_min_distance_sp, 1.0);
        let mut changed = StyleSettings::for_version(4);
        changed.set_value("voltaPosAbove", "0,-2.5");
        changed.set_value("voltaHook", "1.9");
        changed.set_value("voltaLineWidth", "0.1");
        changed.set_value("voltaFontSize", "12");
        changed.set_value("voltaFontStyle", "0");
        changed.set_value("voltaOffset", "0.5,1.9");
        changed.set_value("voltaAlignStartBeforeKeySig", "1");
        changed.set_value("voltaAlignEndLeftOfBarline", "1");
        changed.set_value("voltaMinDistance", "0.7");
        assert_eq!(changed.volta_pos_above_sp, -2.5);
        assert_eq!(changed.volta_hook_sp, 1.9);
        assert_eq!(changed.volta_line_width_sp, 0.1);
        assert_eq!(changed.volta_font_size, 12.0);
        assert_eq!(changed.volta_font_style, 0);
        assert_eq!(changed.volta_offset_x_sp, 0.5);
        assert_eq!(changed.volta_offset_y_sp, 1.9);
        assert!(changed.volta_align_start_before_key_sig);
        assert!(changed.volta_align_end_left_of_barline);
        assert_eq!(changed.volta_min_distance_sp, 0.7);
    }

    #[test]
    fn key_signature_naturals_style_is_read() {
        // `styledef.cpp:711-712` and `types.h:1013-1017`.
        let style = StyleSettings::for_version(4);
        assert_eq!(style.keysig_naturals, KeySigNatural::None);
        assert!(style.keysig_show_naturals_changing_sharps_flats);
        let mut changed = StyleSettings::for_version(4);
        changed.set_value("keySigNaturals", "2");
        changed.set_value("keySigShowNaturalsChangingSharpsFlats", "0");
        assert_eq!(changed.keysig_naturals, KeySigNatural::After);
        assert!(!changed.keysig_show_naturals_changing_sharps_flats);
        changed.set_value("keySigNaturals", "1");
        assert_eq!(changed.keysig_naturals, KeySigNatural::Before);
        changed.set_value("keySigNaturals", "9");
        assert_eq!(changed.keysig_naturals, KeySigNatural::Before);
    }

    #[test]
    fn placement_entier_du_style_lyrics() {
        // MuseScore 4 stores `PlacementV` as an integer: 0 = ABOVE, 1 = BELOW
        // (`score_style.mss`: lyricsPlacement 1, tempoPlacement 0…).
        let mut style = StyleSettings::default();
        style.set_value("lyricsPlacement", "1");
        assert_eq!(style.lyrics_placement, Placement::Below);
        style.set_value("lyricsPlacement", "0");
        assert_eq!(style.lyrics_placement, Placement::Above);

        // The 3.x string spellings remain valid.
        style.set_value("lyricsPlacement", "above");
        assert_eq!(style.lyrics_placement, Placement::Above);
        style.set_value("lyricsPlacement", "below");
        assert_eq!(style.lyrics_placement, Placement::Below);
    }
}
