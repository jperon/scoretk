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

//! Rendering options for callers that replace Verovio (cantus).
//!
//! The defaults are a no-op: an `Engraver` built with `EngraveOptions::default()`
//! produces exactly the same bytes as `Engraver::from_score` (the print
//! oracle of `docs/agents/engraving.md` § 6 is unchanged).
//!
//! Mapping from the Verovio options cantus sets today
//! (`src/worker.coffee:168-194`):
//!
//! | Verovio | scoretk |
//! | --- | --- |
//! | `pageWidth`, `pageHeight` (units at 100 %) | `page_width_px`, `page_height_px` (display px) |
//! | `scale` (percent, default 40) | `scale = verovio_scale / 40` (1.0 at 40 %) |
//! | `adjustPageHeight` | `adjust_page_height` |
//! | `lyricSize` (MEI units, default 4.5) | `lyric_size_mei` (same unit, via `from_verovio`) |
//! | `condense: "auto"`, `condenseFirstPage: false` | `hide_empty_staves` (first system kept) |
//! | `systemMaxPerPage: 0` (unlimited) / `1` | `max_systems_per_page` / `one_system_per_page` |
//! | `breaks: "auto"` (the Verovio default) | `ignore_encoded_breaks` |
//! | `transpose` (signed semitones) | `transpose_semitones` |
//!
//! Cantus computes `pageWidth = innerWidth * 100 / scale`, so the displayed
//! page stays `innerWidth` px wide while the staff grows with `scale`. Passing
//! the *displayed* px and the ratio `scale/40` reproduces that behaviour.
//! Verovio's page geometry is not a screen geometry: at its default 40 % zoom
//! one staff space is 7.2 px, not the 10–20 px chosen by `screen_staff_px` for
//! e-ink. `PageUnits::Verovio` selects that scale, so the same displayed page
//! holds as many systems and measures as in Verovio.

use alloc::vec::Vec;

/// Verovio's default `lyricSize` in MEI units; our 10 pt style is 1.0.
pub const VEROVIO_LYRIC_SIZE: f64 = 4.5;
/// Verovio's `unit` option: one MEI unit is half a staff space
/// (`options.cpp`, `m_unit.SetInfo("Unit", "The MEI unit (1⁄2 of the distance
/// between the staff lines)")`; `doc.cpp`:
/// `m_drawingLyricFontSize = m_options->m_unit.GetValue() * m_options->m_lyricSize.GetValue()`).
/// The lyric font em is therefore `lyricSize / 2` staff spaces.
pub const VEROVIO_UNITS_PER_STAFF_SPACE: f64 = 2.0;
/// Verovio's default zoom. `scale = verovio_scale / 40` keeps our default at 1.0.
pub const VEROVIO_DEFAULT_SCALE_PERCENT: u32 = 40;
/// Pixels per staff space at `scale = 1.0` on the reference short side
/// (`screen::REFERENCE_SHORT_PX`, 600 px), from `screen_staff_px`.
pub const REFERENCE_STAFF_PX: i32 = 14;
/// Verovio's staff space at 100 % zoom, in displayed pixels: 18 of its
/// 100 % page units, i.e. 7.2 px at cantus' default `scale = 40` %.
/// Measured on Verovio 4.5.1: an A4 viewBox of 30 000 units in a 1 200 px
/// page has staff lines 180 units apart.
pub const VEROVIO_STAFF_PX_AT_100: f64 = 18.0;

/// Lyric font em in fixed staff spaces (1/1024) for a Verovio MEI size.
///
/// `doc.cpp:2213` sets the lyric point size to `unit * lyricSize`, where one
/// `unit` is half a staff space (`options.cpp`, option `unit`). The em is
/// therefore `lyricSize / 2` staff spaces at any staff size, zoom or spatium.
pub fn lyric_em_mei(lyric_size: f64) -> i32 {
    ((lyric_size / VEROVIO_UNITS_PER_STAFF_SPACE) * crate::style::SP as f64).round() as i32
}

/// Largest zoom honoured. Anything above (infinity included) is clamped: the
/// staff would already be far larger than any screen.
pub const MAX_PAGE_SCALE: f64 = 64.0;
/// Smallest zoom honoured; zero and negative zooms are clamped to it.
pub const MIN_PAGE_SCALE: f64 = 1.0 / 1024.0;
/// Largest host page dimension honoured, in pixels.
pub const MAX_PAGE_PX: u32 = 1 << 18;

/// Narrowest usable music width, in fixed staff spaces. A page narrower than
/// its own margins (small width, large zoom) keeps one staff space of music:
/// measures then overflow the page, one per system.
pub const MIN_PRINTABLE_WIDTH: i32 = crate::style::SP;
/// Widest music width, in fixed staff spaces: line breaking and justification
/// compute `width * 1024` in `i32`.
pub const MAX_PRINTABLE_WIDTH: i32 = 2000 * crate::style::SP;
/// Tallest page, in fixed staff spaces, leaving `i32` headroom for the
/// vertical positions accumulated below the last page break.
pub const MAX_PAGE_HEIGHT: i32 = 1 << 29;

/// Zoom as honoured by the page geometry: finite and within
/// [`MIN_PAGE_SCALE`], [`MAX_PAGE_SCALE`]. A NaN means no zoom.
pub fn page_scale(scale: f64) -> f64 {
    if scale.is_nan() {
        1.0
    } else {
        scale.clamp(MIN_PAGE_SCALE, MAX_PAGE_SCALE)
    }
}

/// Half-open range of source measures to engrave, in `Score::measures`
/// order (0-based, `end` exclusive).
///
/// // Port of MuseScore's measure extraction into a new score: the clef, key
/// signature and time signature in force at `start` are written on the first
/// engraved measure, while the source measure numbers and stable note ids are
/// kept. This is the engraving counterpart of cantus slicing the MusicXML's
/// `<measure>` elements; see `docs/agents/wasm.md`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MeasureRange {
    pub start: usize,
    pub end: usize,
}

impl MeasureRange {
    /// True when `index` belongs to the range.
    pub fn contains(self, index: usize) -> bool {
        index >= self.start && index < self.end
    }

    /// An empty or reversed range engraves no measure.
    pub fn is_empty(self) -> bool {
        self.start >= self.end
    }
}

/// Interpretation of `page_width_px`/`page_height_px`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageUnits {
    /// Keep the score's print page (the default, byte-identical path).
    Score,
    /// E-ink screen geometry: an integer number of pixels per staff space.
    Screen,
    /// Verovio geometry: 7.2 px per staff space at 40 % zoom.
    Verovio,
}

/// Options of one engraving pass. All of them are additive: the default
/// values keep the print layout byte for byte.
#[derive(Clone, Debug, PartialEq)]
pub struct EngraveOptions {
    /// Staff-size multiplier (zoom). 1.0 keeps the screen layout of
    /// `PageSpec::for_screen`; 2.0 doubles the pixels per staff space and
    /// therefore halves the number of staff spaces that fit the page.
    pub scale: f64,
    /// Displayed page width in pixels. `None` keeps the score's print width.
    pub page_width_px: Option<u32>,
    /// Displayed page height in pixels. `None` keeps the score's print height.
    pub page_height_px: Option<u32>,
    /// Page geometry used with the pixel dimensions above.
    pub page_units: PageUnits,
    /// Ignore encoded line and page breaks (`<print new-system>`/`<print
    /// new-page>`, `<LayoutBreak>`, `<pb>`/`<sb>`, `@pageBreak`,
    /// `\break`/`\pageBreak`) and break lines by width only (Verovio
    /// `breaks: "auto"`).
    pub ignore_encoded_breaks: bool,
    /// Maximum number of systems per page; 0 means unlimited (Verovio's
    /// `systemMaxPerPage: 0`).
    pub max_systems_per_page: usize,
    /// Shrink the page viewBox to the last system's bottom plus a margin,
    /// as Verovio's `adjustPageHeight`.
    pub adjust_page_height: bool,
    /// Put one system on each page (Verovio's horizontal scroll mode,
    /// `systemMaxPerPage: 1`).
    pub one_system_per_page: bool,
    /// Number of systems of the previous page repeated at the top of each
    /// following page, for easier turns on an e-ink reader. 0 keeps the
    /// ordinary pagination byte for byte; the server accepts 0..=8.
    pub overlap: usize,
    /// Lyric size in Verovio MEI units (legacy scoretk-name path). Without
    /// `lyric_size_mei` it scales the MuseScore 10 pt style as
    /// `10 pt * lyric_size / 4.5`.
    pub lyric_size: f64,
    /// Verovio `lyricSize` given explicitly (through `from_verovio`). Its MEI
    /// unit is half a staff space, so the lyric em is `lyric_size_mei / 2`
    /// staff spaces — independent of the score's spatium and screen pitch.
    /// `None` keeps the MuseScore-faithful default style.
    pub lyric_size_mei: Option<f64>,
    /// Multiplier of every text style (credits, lyrics, measure numbers,
    /// instrument names), applied on top of `PageSpec::text_scale` for frame
    /// credits. 1.0 keeps the print size; it never changes the staff size.
    pub text_scale: f64,
    /// Hide staves with no note in a system, except the first system
    /// (`condense: "auto"`, `condenseFirstPage: false`).
    pub hide_empty_staves: bool,
    /// On staves that carry lyrics, break beams between notes that belong to
    /// different syllables: only notes of the same melisma (a syllable
    /// stretched over several notes, or notes following it with no new lyric)
    /// stay beamed together. Staves with no lyrics are unaffected. True by
    /// default, like LilyPond's vocal beaming (\autoBeamOff on sung staves).
    /// Source: LilyPond `lily/auto-beam-engraver.cc` `set_beaming` breaks at a
    /// lyric event (`lyrics_.size() == 1`).
    pub syllabic_beams: bool,
    /// Chromatic transposition in signed semitones (0 = none). Applied to
    /// written note pitches with the model's `transpose_tpc` helper.
    pub transpose_semitones: i32,
    /// Runtime part-size override: `(part index, user mag in percent)`.
    /// It replaces `Staff::user_mag_percent` for that part, so cantus can
    /// change a staff size without re-reading the score.
    pub part_mag_percent: Vec<(usize, i32)>,
    /// Parts excluded from the engraving, by 0-based index in `Score::parts`.
    /// Equivalent to `Part::setShow(false)`: their staves are not engraved
    /// and take no space in the system (brackets, names and spacing adapt).
    /// The model is never modified, so a `relayout` can change the set.
    pub exclude_parts: Vec<usize>,
    /// Measures to engrave, by 0-based index in `Score::measures`, with an
    /// exclusive `end`. `None` engraves the whole score.
    pub measure_range: Option<MeasureRange>,
    /// Draw page headers, footers, copyright and page numbers in page mode
    /// (`engraving/rendering/score/headerfooterlayout.cpp`). False by default:
    /// the SVG stays byte for byte the same as before this option.
    pub header_footer: bool,
}

impl Default for EngraveOptions {
    fn default() -> Self {
        Self {
            scale: 1.0,
            page_width_px: None,
            page_height_px: None,
            page_units: PageUnits::Score,
            ignore_encoded_breaks: false,
            max_systems_per_page: 0,
            adjust_page_height: false,
            one_system_per_page: false,
            overlap: 0,
            lyric_size: VEROVIO_LYRIC_SIZE,
            lyric_size_mei: None,
            text_scale: 1.0,
            hide_empty_staves: false,
            syllabic_beams: true,
            transpose_semitones: 0,
            part_mag_percent: Vec::new(),
            exclude_parts: Vec::new(),
            measure_range: None,
            header_footer: false,
        }
    }
}

impl EngraveOptions {
    /// Builds options from the values cantus sends to Verovio.
    ///
    /// `page_width`/`page_height` are the Verovio page dimensions in 100 %
    /// units (i.e. `innerWidth * 100 / scale`); `scale_percent` is Verovio's
    /// zoom. The displayed pixels are recovered by multiplying back, and our
    /// zoom is the ratio to the reference 40 %. `lyric_size` is carried in
    /// MEI units (one unit = half a staff space, see
    /// `VEROVIO_UNITS_PER_STAFF_SPACE`); the MuseScore default style is kept
    /// only when this conversion is not used.
    #[allow(clippy::too_many_arguments)] // mirrors the Verovio option set
    pub fn from_verovio(
        page_width: u32,
        page_height: u32,
        scale_percent: u32,
        lyric_size: f64,
        adjust_page_height: bool,
        hide_empty_staves: bool,
        systems_per_page: usize,
        transpose_semitones: i32,
    ) -> Self {
        let zoom = scale_percent.max(1) as f64 / VEROVIO_DEFAULT_SCALE_PERCENT as f64;
        let to_px = |units: u32| -> u32 {
            ((u64::from(units) * u64::from(scale_percent.max(1)) / 100).max(1))
                .min(u64::from(u32::MAX)) as u32
        };
        Self {
            scale: zoom,
            page_width_px: Some(to_px(page_width)),
            page_height_px: Some(to_px(page_height)),
            page_units: PageUnits::Verovio,
            // Verovio's default `breaks` is "auto": encoded breaks are
            // ignored and systems are filled to the printable width.
            ignore_encoded_breaks: true,
            max_systems_per_page: systems_per_page,
            adjust_page_height,
            one_system_per_page: systems_per_page == 1,
            lyric_size,
            lyric_size_mei: Some(lyric_size),
            hide_empty_staves,
            transpose_semitones,
            ..Self::default()
        }
    }

    /// Percent size of a part, when cantus overrides the model value.
    pub fn part_mag(&self, part: usize) -> Option<i32> {
        self.part_mag_percent
            .iter()
            .find(|(index, _)| *index == part)
            .map(|(_, percent)| *percent)
    }

    /// Whether a part is shown by this layout (`Part::show()` at runtime).
    /// The model's own visibility is checked separately by `Score::staff_shown`.
    pub fn part_shown(&self, part: usize) -> bool {
        !self.exclude_parts.contains(&part)
    }

    /// Fixed-point staff magnitude (1024 = 1.0) of a model percentage.
    pub fn mag_fixed(percent: i32) -> i32 {
        ((percent.clamp(1, 400) as i64 * 1024 + 50) / 100) as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_a_no_op() {
        let options = EngraveOptions::default();
        assert_eq!(options.scale, 1.0);
        assert_eq!(options.lyric_size, VEROVIO_LYRIC_SIZE);
        assert_eq!(options.lyric_size_mei, None);
        assert_eq!(options.text_scale, 1.0);
        assert!(options.page_width_px.is_none() && options.page_height_px.is_none());
        assert_eq!(options.page_units, PageUnits::Score);
        assert!(!options.ignore_encoded_breaks);
        assert_eq!(options.max_systems_per_page, 0);
        assert!(!options.adjust_page_height && !options.one_system_per_page);
        assert_eq!(options.overlap, 0);
        assert!(!options.hide_empty_staves);
        assert_eq!(options.transpose_semitones, 0);
        assert!(options.part_mag_percent.is_empty());
        assert!(options.exclude_parts.is_empty());
        assert_eq!(options.measure_range, None);
        assert!(!options.header_footer);
        assert!(options.part_shown(0) && options.part_shown(7));
    }

    #[test]
    fn measure_range_is_half_open() {
        let range = MeasureRange { start: 2, end: 4 };
        assert!(!range.is_empty());
        assert!(!range.contains(1));
        assert!(range.contains(2) && range.contains(3));
        assert!(!range.contains(4));
        assert!((MeasureRange { start: 3, end: 3 }).is_empty());
        assert!((MeasureRange { start: 4, end: 2 }).is_empty());
    }

    #[test]
    fn verovio_options_recover_display_pixels_and_zoom() {
        // cantus: innerWidth 1200, scale 40 → pageWidth 3000 units.
        let options = EngraveOptions::from_verovio(3000, 2000, 40, 4.5, true, true, 1, 2);
        assert_eq!(options.page_width_px, Some(1200));
        assert_eq!(options.page_height_px, Some(800));
        assert_eq!(options.scale, 1.0);
        assert_eq!(options.page_units, PageUnits::Verovio);
        assert!(options.ignore_encoded_breaks);
        assert_eq!(options.max_systems_per_page, 1);
        assert!(options.adjust_page_height && options.hide_empty_staves);
        assert!(options.one_system_per_page);
        assert_eq!(options.transpose_semitones, 2);
        // cantus always passes its lyricSize: the MEI unit is half a staff
        // space, not our default 10 pt style.
        assert_eq!(options.lyric_size_mei, Some(4.5));
        assert_eq!(lyric_em_mei(4.5), 2304); // 2.25 sp
        assert_eq!(lyric_em_mei(2.0), 1024); // 1 sp
        assert_eq!(lyric_em_mei(9.0), 4608); // 4.5 sp, linear
                                             // Doubling the zoom halves the displayed page in 100 % units but
                                             // doubles our pixels per staff space.
        let zoomed = EngraveOptions::from_verovio(1500, 1000, 80, 4.5, false, false, 0, 0);
        assert_eq!(zoomed.page_width_px, Some(1200));
        assert_eq!(zoomed.scale, 2.0);
        assert!(!zoomed.one_system_per_page);
        assert_eq!(zoomed.max_systems_per_page, 0);
    }

    #[test]
    fn verovio_auto_breaks_ignore_encoded_breaks_and_page_units_are_not_screen_units() {
        // Cantus vertical mode: 500 × 900 px at 40 %, `systemMaxPerPage: 0`.
        let options = EngraveOptions::from_verovio(1250, 2250, 40, 4.5, true, false, 0, 0);
        assert_eq!(options.page_width_px, Some(500));
        assert_eq!(options.page_height_px, Some(900));
        assert!(
            options.ignore_encoded_breaks,
            "Verovio breaks default to auto"
        );
        assert_eq!(options.max_systems_per_page, 0, "0 means unlimited");
        assert!(!options.one_system_per_page);
        assert_eq!(options.page_units, PageUnits::Verovio);
        // At 40 %, the page holds 500 / 7.2 staff spaces across, not the
        // 500 / 12 given by the e-ink `screen_staff_px` for the same pixels.
        let staff_px = VEROVIO_STAFF_PX_AT_100 * 40.0 / 100.0;
        assert_eq!(staff_px, 7.2);
        assert!((staff_px - 14.0 * 500.0 / 600.0).abs() > 4.0);
    }

    #[test]
    fn part_mag_override_and_fixed_point() {
        let mut options = EngraveOptions::default();
        options.part_mag_percent.push((1, 70));
        assert_eq!(options.part_mag(1), Some(70));
        assert_eq!(options.part_mag(0), None);
        assert_eq!(EngraveOptions::mag_fixed(70), 717);
        assert_eq!(EngraveOptions::mag_fixed(100), 1024);
    }
}
