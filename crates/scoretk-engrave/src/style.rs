// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/style/styledef.cpp:174-266` of MuseScore Studio 4.7.4
// (tag v4.7.4), Copyright (C) MuseScore Limited and others, modified
// (rewritten in Rust) in 2026. Values from `leland_metadata.json`
// (`engravingDefaults`, SIL OFL 1.1) are marked SMuFL.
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

//! Default style values frozen as fixed-point i32 (1/1024 staff space).
//!
//! // Port of `styledef.cpp:174-266`: `clefLeftMargin` 0.75 sp,
//! `clefKeyRightMargin` 0.8 sp, `clefKeyDistance` 0.75 sp,
//! `clefTimesigDistance` 1.0 sp, `stemWidth` 0.10 sp, `stemLength` 3.5 sp,
//! `shortestStem` 2.5 sp, `staffLineWidth` 0.11 sp, `ledgerLineWidth`
//! 0.16 sp, `ledgerLineLength` 0.33 sp (a notehead-width multiplier),
//! `beamWidth` 0.5 sp, `dotMag` 1.0, `dotNoteDistance` 0.5 sp,
//! `dotRestDistance` 0.25 sp, `dotDotDistance` 0.65 sp.
//!
//! MuseScore reads these from `.mss` files at runtime
//! (`defaultstyle.cpp:37-41`); a generated constant table replaces that I/O
//! (plan §4). The values below are the 4.7.4 defaults, cross-checked against
//! Leland's SMuFL `engravingDefaults` (29 numeric entries in `scoretk-smufl`).

/// One staff space in fixed-point units.
pub const SP: i32 = 1024;
/// Default staff space in millimetres (`styleDef(spatium, 1.75 * DPMM)`,
/// `styledef.cpp:752`): the base every spatium-dependent point size is
/// measured against (`MStyle::defaultSpatium`, `style.cpp:86`).
pub const DEFAULT_SPATIUM_MM: f64 = 1.75;
/// Half a staff space: one note step / line interval.
pub const HALF_SP: i32 = SP / 2;
/// Staff height, top line at y=0, bottom line at y=4 sp.
pub const STAFF_HEIGHT: i32 = 4 * SP;
/// Clearance between a vertical frame and the top ink of the system below it
/// (`styledef.cpp:142`, `paddingToNotationBelow` 2 sp).
pub const PADDING_TO_NOTATION_BELOW: i32 = 2 * SP;

pub const STAFF_LINE_WIDTH: i32 = 113; // styledef.cpp:237  (0.11 sp)
pub const STEM_WIDTH: i32 = 102; // styledef.cpp:217       (0.10 sp)
pub const STEM_LENGTH: i32 = 3584; // styledef.cpp:219     (3.5 sp)
pub const SHORTEST_STEM: i32 = 2560; // styledef.cpp:221   (2.5 sp)
pub const LEDGER_WIDTH: i32 = 164; // styledef.cpp:238 / SMuFL legerLineThickness
pub const LEDGER_EXTENSION: i32 = 338; // styledef.cpp:239 / SMuFL legerLineExtension 0.33 sp
pub const DOT_NOTE_DISTANCE: i32 = 512; // styledef.cpp:264 (0.5 sp)
pub const DOT_DOT_DISTANCE: i32 = 665; // styledef.cpp:266  (0.65 sp)
pub const CLEF_LEFT_MARGIN: i32 = 768; // styledef.cpp:174  (0.75 sp)
pub const CLEF_KEY_DISTANCE: i32 = 768; // styledef.cpp:181  (0.75 sp)
pub const KEY_TIME_DISTANCE: i32 = 1024; // styledef.cpp:182 (1.0 sp)
/// // Port of `styledef.cpp:174-190`: header margins and distances.
pub const KEYSIG_LEFT_MARGIN: i32 = 512; // 0.5 sp
pub const TIMESIG_LEFT_MARGIN: i32 = 645; // 0.63 sp
/// `Sid::systemTrailerRightMargin` (`styledef.cpp:188`).
pub const SYSTEM_TRAILER_RIGHT_MARGIN: i32 = 512; // 0.5 sp
pub const CLEF_KEY_RIGHT_MARGIN: i32 = 819; // 0.8 sp
pub const KEYSIG_ACCIDENTAL_DISTANCE: i32 = 307; // 0.3 sp (styledef.cpp:241)
pub const BAR_NOTE_DISTANCE: i32 = 1280; // 1.25 sp (styledef.cpp:220)
pub const MIN_NOTE_DISTANCE: i32 = 358; // 0.35 sp (styledef.cpp:219)
pub const QUARTER_NOTE_SPACE: i32 = 3584; // 3.5 sp (horizontalspacing.cpp:740)
pub const TIMESIG_BARLINE_DISTANCE: i32 = 512; // 0.5 sp (styledef.cpp:191)
pub const SYSTEM_HEADER_MIN_START: i32 = 1280; // 1.25 sp
pub const THIN_BARLINE_WIDTH: i32 = 184; // SMuFL thinBarlineThickness 0.18 sp
pub const THICK_BARLINE_WIDTH: i32 = 563; // SMuFL thickBarlineThickness 0.55 sp
pub const BARLINE_SEPARATION: i32 = 379; // SMuFL barlineSeparation 0.37 sp
/// // Port of `styledef.cpp:150` (`repeatBarlineDotSeparation`, 0.37 sp):
/// the edge-to-edge gap between a repeat bar's stroke and its `repeatDot`
/// glyphs (SMuFL `repeatBarlineDotSeparation`, Leland `engravingDefaults`).
pub const REPEAT_DOT_SEPARATION: i32 = 379;
pub const ACCIDENTAL_DISTANCE: i32 = 256; // styledef.cpp:243 (0.25 sp)
/// // Port of `styledef.cpp:156-159`: square bracket width and gap, piano
/// brace width and gap to the first bar line.
pub const BRACKET_WIDTH: i32 = 461; // 0.45 sp
pub const BRACKET_DISTANCE: i32 = 461; // 0.45 sp
pub const AKKOLADE_WIDTH: i32 = 1536; // 1.5 sp
pub const AKKOLADE_BAR_DISTANCE: i32 = 358; // 0.35 sp
/// Where `tdraw.cpp:2606` starts a stem on a black notehead, in staff spaces.
/// Leland's `stemUpSE`/`stemDownNW` metadata is 0.16 sp from the head centre,
/// but the 4.7.4 SVG places the end of the stem 0.235 sp from the note line
/// (measured on `measure-4` and `barlinedelete` with the geometric oracle).
pub const STEM_ANCHOR_OFFSET: i32 = 240;

/// Lyric line geometry (`styledef.cpp:75-101`): one text line per verse,
/// 0.4–0.6 sp dashes, 0.2 sp pad before a melisma line, and 0.1 sp strokes.
pub const LYRIC_LINE_HEIGHT: i32 = SP;
pub const LYRIC_DASH_MIN: i32 = 410; // 0.4 sp
pub const LYRIC_DASH_MAX: i32 = 614; // 0.6 sp
pub const LYRIC_LINE_WIDTH: i32 = 102; // 0.1 sp
pub const LYRIC_MELISMA_PAD: i32 = 205; // 0.2 sp
/// `lyricsMelismaMinLength` (`styledef.cpp:96`, 1 sp): a shorter extender is
/// dropped by `layoutMelismaLine` unless a TEMP one-chord melisma forces it
/// (`lyricslayout.cpp:243-251`).
pub const LYRIC_MELISMA_MIN: i32 = SP;
/// Tolerance of that length test, 0.05 sp (`lyricslayout.cpp:243`).
pub const LYRIC_MELISMA_TOLERANCE: i32 = SP / 20;
pub const LYRIC_DASH_PAD: i32 = 51; // 0.05 sp
/// Minimum ink gap between the last syllable of one word and the first
/// syllable of the next, calibrated against the 4.7.4 SVG of the private
/// score (smallest word gaps 0.6–0.69 sp). `lyricsMinDistance` fills the
/// lyric row of the padding table (`paddingtable.cpp:207-209`) and
/// `minHorizontalDistance` floors it at 0.1 sp (`:1218`); when the score
/// writes 0, that floor alone glued "latacheo" and "etdesonPère" together.
/// The dash room for `Begin`/`Middle` syllables is added separately by
/// `computeLyricsPadding` (`:1594-1601`).
pub const LYRIC_WORD_SPACE: i32 = 3 * SP / 5; // 0.6 sp

/// Measure numbers (`measureNumberFontSize` 8 pt, `styledef.cpp:1210`).
pub const MEASURE_NUMBER_FONT_SIZE: f64 = 8.0;
/// Multi-measure rest range (`mmRestRangeFontSize` 8 pt and not spatium
/// dependent, `styledef.cpp:1254-1255`; `mmRestRangeVPlacement` is BELOW,
/// `:1261`, with `mmRestRangePosBelow` y = 1 sp, `:1259`). The range style is
/// italic upstream; the Edwin subset only carries upright and bold faces.
pub const MM_REST_RANGE_FONT_SIZE: f64 = 8.0;
pub const MM_REST_RANGE_POS_BELOW: i32 = SP;
/// Rehearsal marks (`rehearsalMarkFontSize` 14 pt, `styledef.cpp:1363`;
/// bold and centred, `:1366,1368`, 2 sp above the staff, `:1377`). The mark
/// text is drawn at the lyric em (deliberate departure for e-reader
/// readability, `docs/agents/engraving.md` § 59); this size is the reference
/// the frame's style padding and pen are proportioned to.
pub const REHEARSAL_MARK_FONT_SIZE: f64 = 14.0;
pub const REHEARSAL_MARK_POS_ABOVE: i32 = -2 * SP;
pub const REHEARSAL_MARK_POS_BELOW: i32 = 4 * SP;
/// Volta labels (`voltaFontSize` 11 pt, `styledef.cpp:620`; left aligned,
/// `:633`, 3 sp above the staff, `:613`).
pub const VOLTA_FONT_SIZE: f64 = 11.0;
pub const VOLTA_POS_ABOVE: i32 = -3 * SP;
/// Repeat text (`Fine`, `To Coda`, `D.S.`…): `repeatLeft/RightFontSize`
/// 10 pt in 4.7.4 (`styledef.cpp:1401,1417`). The 3.x compatibility tables
/// use 11–12 pt, but the engraver models the 4.7.4 defaults.
pub const REPEAT_TEXT_FONT_SIZE: f64 = 10.0;
/// Segno/coda symbol size, `repeatLeft/RightMusicalSymbolSize` 18 pt
/// (`styledef.cpp:2059,2061`). The glyph outline is emitted at this em, so
/// its staff-space size follows the score's spatium.
pub const REPEAT_SYMBOL_FONT_SIZE: f64 = 18.0;
/// `markerPosAbove`/`jumpPosAbove` (`styledef.cpp:804-805`): the text
/// baseline (and the symbol origin) sits 2 sp above the top staff line.
pub const REPEAT_POS_ABOVE: i32 = 2 * SP;

/// Direction text styles (MuseScore 4.7.4, `engraving/style/styledef.cpp`):
/// `dynamicsFontSize` 10.0 (`:1114`), `dynamicsPosAbove/Below` (0,-1)/(0,2)
/// sp (`:764-765`), `tempoFontSize` 12.0 (`:1149`), `tempoPosAbove/Below`
/// (0,-2)/(0,3) sp (`:1157-1158`), `staffTextFontSize` 10.0 (`:1311`),
/// `staffTextPosAbove/Below` (0,-1)/(0,2.5) sp (`:1319-1320`). The hidden
/// `<words>`/metronome text families use the lyric em when the caller sets
/// `lyric_em_override`, as repeat marks do (`place_repeat_marks`).
pub const DYNAMICS_FONT_SIZE: f64 = 10.0;
pub const DYNAMICS_POS_ABOVE: i32 = -SP;
pub const DYNAMICS_POS_BELOW: i32 = 2 * SP;
/// The tempo text is drawn at the lyric em (deliberate departure for
/// e-reader readability, `docs/agents/engraving.md` § 59); this style size
/// only remains the denominator of the metronome figure's ratio.
pub const TEMPO_FONT_SIZE: f64 = 12.0;
/// Metronome figure inside a tempo run (`tempoMusicalSymbolSize`, 20 pt,
/// `styledef.cpp:2074`): a `<sym>` fragment of the tempo text takes
/// `MUSIC_SYMBOL_SIZE` from the tempo style (`dom/textbase.cpp:899-905`),
/// so it also follows `tempoFontSpatiumDependent` (`:1151`, true). The
/// separate `metronomeFont*` style (`:1192-1195`) is not used here.
pub const TEMPO_SYMBOL_SIZE: f64 = 20.0;
pub const TEMPO_POS_ABOVE: i32 = -2 * SP;
pub const TEMPO_POS_BELOW: i32 = 3 * SP;
pub const STAFF_TEXT_FONT_SIZE: f64 = 10.0;
pub const STAFF_TEXT_POS_ABOVE: i32 = -SP;
pub const STAFF_TEXT_POS_BELOW: i32 = 5 * SP / 2;
/// Expression text (`expressionFontSize` 11 pt, `styledef.cpp:1131`) and
/// system text (`systemTextFontSize` 10 pt, `:1293`): both spatium-dependent
/// like the staff text above.
pub const EXPRESSION_FONT_SIZE: f64 = 11.0;
pub const SYSTEM_TEXT_FONT_SIZE: f64 = 10.0;
/// Lyric text (`lyricsOddFontSize` 10 pt, `engraving/style/styledef.cpp:878`;
/// the MuseScore 4.7.4 default lyricist style size). With `harmonyFontSize`
/// below it gives the 12/10 ratio a chord symbol keeps against the drawn
/// syllables when cantus overrides the text size.
pub const LYRIC_FONT_SIZE: f64 = 10.0;
/// Chord symbols (`harmonyFontSize` 12 pt, `harmonyPosAbove` -1 sp in
/// `engraving/style/styledef.cpp`).
pub const HARMONY_FONT_SIZE: f64 = 12.0;
/// // Port of `minHarmonyDistance` and `harmonyHarmonyDistance`, both 0.5 sp
/// in `styledef.cpp:357-358`; `style.cpp:675` initialises the latter from the
/// former. `paddingtable.cpp:183-184` uses it for (Harmony, Harmony) and half
/// of it for (BarLine, Harmony). Vertically, `dom/harmony.cpp:317` maps
/// `minHarmonyDistance` to `Pid::MIN_DISTANCE` used by the autoplace of
/// `TLayout::layout` (`tlayout.cpp:2519-2527`).
pub const HARMONY_HARMONY_DISTANCE: i32 = SP / 2;
pub const HARMONY_POS_ABOVE: i32 = -SP;
pub const HARMONY_POS_BELOW: i32 = 2 * SP;

/// N-olet (`TupletLayout::layout`, `tupletlayout.cpp:41-92`), from the 4.7.4
/// style defaults (`styledef.cpp:714-745`): `tupletMaxSlope` 0.5 (`:714`),
/// `tupletVHeadDistance`/`tupletVStemDistance` 0.5 sp (`:716-717`),
/// `tupletStemLeftDistance`/`tupletStemRightDistance` 0.5 sp (`:718-719`),
/// `tupletNoteLeftDistance`/`tupletNoteRightDistance` 0 (`:720-721`),
/// `tupletBracketWidth` 0.1 sp (`:722`), `tupletBracketHookHeight` 0.75 sp
/// (`:735`). The number uses `tupletFontSize` 9 pt (`:727`), Edwin
/// (`:726`) italic (`:731`) and spatium dependent (`:729`).
pub const TUPLET_MAX_SLOPE: f64 = 0.5;
pub const TUPLET_V_HEAD_DISTANCE: i32 = SP / 2;
pub const TUPLET_V_STEM_DISTANCE: i32 = SP / 2;
pub const TUPLET_STEM_DISTANCE: i32 = SP / 2;
pub const TUPLET_NOTE_DISTANCE: i32 = 0;
pub const TUPLET_BRACKET_WIDTH: i32 = SP / 10;
pub const TUPLET_BRACKET_HOOK_HEIGHT: i32 = 3 * SP / 4;
pub const TUPLET_FONT_SIZE: f64 = 9.0;
/// `smallNoteMag` (`styledef.cpp:472`): a tuplet made only of small (grace or
/// cue) elements draws its number at 0.7 (`tupletlayout.cpp:210`).
pub const SMALL_NOTE_MAG: i32 = 717; // 0.7, rounded to 1/1024

/// Width of a segment in the P1 fixed proportional spacing.
///
/// P2 replaces this with `HorizontalSpacing` (`horizontalspacing.cpp`).
pub const SEGMENT_WIDTH: i32 = 1536; // 1.5 sp
pub const MEASURE_GAP: i32 = 512; // 0.5 sp between measures
/// Extra width of the first measure (clef + key + time signature).
pub const FIRST_MEASURE_EXTRA: i32 = 4 * SP;
