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

//! Engraving settings shared by the line protocol and the C ABI.
//!
//! Both front ends expose the same settings (`scale`, `text`, `part`/
//! `parts reset`, `overlap`, `hide-empty`, `syllabic-beams` and `transpose`)
//! with the same bounds and the same "applies to the next `open` only" rule.
//! `ly-score` is a line-protocol
//! setting (no direct C setter): it selects a LilyPond `\score` by index for
//! the next `open`. Keeping them here avoids two subtly different copies of
//! the protocol.

use crate::Document;

/// Lower bound of `set scale`. At 0.07 on the reference 600 × 800 screen,
/// `screen_staff_px_at` still yields 1 px per staff space (14 * 0.07 rounds
/// down, then the 1 px floor applies), the smallest grid the rasteriser
/// accepts without dividing by a zero pixel size.
pub const SCALE_MIN: f64 = 0.07;
/// Lower bound of `set text`. `text_em` already floors the user text
/// multiplier at 0.1, so 0.1 is the smallest scale that has an effect.
pub const TEXT_SCALE_MIN: f64 = 0.1;
/// Upper bound shared by `set scale` and `set text`.
pub const SCALE_MAX: f64 = 3.0;
/// Bounds of `set part <index> <percent>` (a percentage of the part's
/// model size). 100 removes the override.
pub const PART_MAG_MIN: i32 = 10;
pub const PART_MAG_MAX: i32 = 300;
/// Bounds of `set overlap <n>`: number of systems repeated on the next page.
pub const OVERLAP_MAX: usize = 8;
/// Bounds of `set transpose <n>`: signed semitones applied to the written
/// pitch. 0 keeps the written pitch.
pub const TRANSPOSE_MIN: i32 = -12;
pub const TRANSPOSE_MAX: i32 = 12;

/// Settings in force for the next [`Settings::open`], whatever the path.
#[derive(Debug, Clone)]
pub struct Settings {
    pub(crate) scale: f64,
    pub(crate) text_scale: f64,
    pub(crate) part_sizes: Vec<(usize, i32)>,
    pub(crate) overlap: usize,
    pub(crate) hide_empty_staves: bool,
    /// Break beams between notes of different syllables on sung staves
    /// (`set syllabic-beams on|off`), like LilyPond `autoBeaming`.
    /// Source: LilyPond `lily/auto-beam-engraver.cc` `set_beaming` breaks at a
    /// lyric event (`lyrics_.size() == 1`). Default true.
    pub(crate) syllabic_beams: bool,
    /// Chromatic transposition in signed semitones (`set transpose <n>`),
    /// applied to written pitches on the next `open`. 0 keeps the written
    /// pitch, like wasm's `transposeSemitones`.
    pub(crate) transpose: i32,
    /// LilyPond `\score` index for the next `open`; `None` is `auto`.
    pub(crate) ly_score: Option<usize>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            scale: 1.0,
            text_scale: 1.0,
            part_sizes: Vec::new(),
            overlap: 0,
            hide_empty_staves: false,
            syllabic_beams: true,
            transpose: 0,
            ly_score: None,
        }
    }
}

impl Settings {
    /// Staff-size multiplier of the next document (`set scale`).
    pub fn set_scale(&mut self, value: f64) -> Result<(), String> {
        self.set_zoom(value, SCALE_MIN, false)
    }

    /// Text-style multiplier of the next document (`set text`).
    pub fn set_text(&mut self, value: f64) -> Result<(), String> {
        self.set_zoom(value, TEXT_SCALE_MIN, true)
    }

    fn set_zoom(&mut self, value: f64, min: f64, text: bool) -> Result<(), String> {
        if !value.is_finite() || !(min..=SCALE_MAX).contains(&value) {
            return Err(format!(
                "set value out of range (expected {min}..={SCALE_MAX})"
            ));
        }
        if text {
            self.text_scale = value;
        } else {
            self.scale = value;
        }
        Ok(())
    }

    /// Runtime size of one part (`set part <index> <percent>`). 100 removes
    /// the override, exactly as an absent `partSizes` entry in the wasm API.
    pub fn set_part(&mut self, index: usize, percent: i32) -> Result<(), String> {
        if !(PART_MAG_MIN..=PART_MAG_MAX).contains(&percent) {
            return Err(format!(
                "set value out of range (expected {PART_MAG_MIN}..={PART_MAG_MAX})"
            ));
        }
        if percent == 100 {
            self.part_sizes.retain(|(part, _)| *part != index);
        } else if let Some(entry) = self.part_sizes.iter_mut().find(|(part, _)| *part == index) {
            entry.1 = percent;
        } else {
            self.part_sizes.push((index, percent));
            self.part_sizes.sort_unstable_by_key(|(part, _)| *part);
        }
        Ok(())
    }

    /// Clears every part override (`set parts reset`).
    pub fn reset_parts(&mut self) {
        self.part_sizes.clear();
    }

    /// Systems of the previous page repeated on the next one (`set overlap`).
    pub fn set_overlap(&mut self, value: usize) -> Result<(), String> {
        if value > OVERLAP_MAX {
            return Err(format!(
                "set value out of range (expected 0..={OVERLAP_MAX})"
            ));
        }
        self.overlap = value;
        Ok(())
    }

    /// Hides staves with no note on the systems after the first one
    /// (`set hide-empty on|off`), like wasm's `hideEmptyStaves`.
    pub fn set_hide_empty(&mut self, value: bool) {
        self.hide_empty_staves = value;
    }

    /// Breaks beams between notes of different syllables on sung staves
    /// (`set syllabic-beams on|off`), like LilyPond `autoBeaming`.
    /// Source: LilyPond `lily/auto-beam-engraver.cc` `set_beaming` breaks at a
    /// lyric event (`lyrics_.size() == 1`). Default true.
    pub fn set_syllabic_beams(&mut self, value: bool) {
        self.syllabic_beams = value;
    }

    /// Chromatic transposition in signed semitones (`set transpose <n>`),
    /// applied to written pitches on the next `open`, like wasm's
    /// `transposeSemitones` and the CLI's `--transpose-semitones`. 0 keeps the
    /// written pitch; bounded to -12..=12.
    pub fn set_transpose(&mut self, value: i32) -> Result<(), String> {
        if !(TRANSPOSE_MIN..=TRANSPOSE_MAX).contains(&value) {
            return Err(format!(
                "set value out of range (expected {TRANSPOSE_MIN}..={TRANSPOSE_MAX})"
            ));
        }
        self.transpose = value;
        Ok(())
    }

    /// Selects a LilyPond `\score` by index (`set ly-score <n>`) for the next
    /// `open`, like wasm's `lyScore` and the CLI's `--ly-score`.
    pub fn set_ly_score(&mut self, value: usize) {
        self.ly_score = Some(value);
    }

    /// Follows the reader's recommendation again (`set ly-score auto`).
    pub fn set_ly_score_auto(&mut self) {
        self.ly_score = None;
    }

    /// Reads `path` and engraves it for a `width × height` screen with the
    /// settings currently in force. A new document replaces the old one; the
    /// caller drops it to free all engraving memory.
    pub fn open(&self, path: &str, width: u32, height: u32) -> Result<Document, String> {
        Document::open_with(path, width, height, self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ly_score_defaults_to_auto_and_can_be_reset() {
        let mut settings = Settings::default();
        assert_eq!(settings.ly_score, None);
        settings.set_ly_score(3);
        assert_eq!(settings.ly_score, Some(3));
        settings.set_ly_score_auto();
        assert_eq!(settings.ly_score, None);
    }

    #[test]
    fn syllabic_beams_defaults_to_on_and_toggles() {
        let mut settings = Settings::default();
        assert!(settings.syllabic_beams, "syllabic-beams defaults to on");
        settings.set_syllabic_beams(false);
        assert!(!settings.syllabic_beams);
        settings.set_syllabic_beams(true);
        assert!(settings.syllabic_beams);
    }

    #[test]
    fn transpose_defaults_to_zero_and_is_bounded() {
        let mut settings = Settings::default();
        assert_eq!(settings.transpose, 0, "transpose defaults to 0");
        assert!(settings.set_transpose(-2).is_ok());
        assert_eq!(settings.transpose, -2);
        assert!(settings.set_transpose(TRANSPOSE_MIN).is_ok());
        assert!(settings.set_transpose(TRANSPOSE_MAX).is_ok());
        for error in [settings.set_transpose(-13), settings.set_transpose(13)] {
            assert!(error.is_err(), "{error:?}");
        }
        assert_eq!(
            settings.transpose, TRANSPOSE_MAX,
            "a refused value changes nothing"
        );
    }

    #[test]
    fn bounds_and_part_reset_match_the_protocol() {
        let mut settings = Settings::default();
        assert!(!settings.hide_empty_staves, "hide-empty defaults to off");
        settings.set_hide_empty(true);
        assert!(settings.hide_empty_staves);
        settings.set_hide_empty(false);
        assert!(!settings.hide_empty_staves);
        assert!(settings.set_scale(SCALE_MIN).is_ok());
        assert!(settings.set_text(TEXT_SCALE_MIN).is_ok());
        assert!(settings.set_overlap(OVERLAP_MAX).is_ok());
        assert!(settings.set_part(0, PART_MAG_MIN).is_ok());
        assert!(settings.set_part(0, 300).is_ok());
        assert!(settings.set_part(0, 100).is_ok());
        assert!(settings.set_part(1, 50).is_ok());

        for error in [
            settings.set_scale(0.06),
            settings.set_scale(f64::NAN),
            settings.set_text(0.09),
            settings.set_text(3.1),
            settings.set_overlap(OVERLAP_MAX + 1),
            settings.set_part(0, 9),
            settings.set_part(0, 301),
        ] {
            assert!(error.is_err(), "{error:?}");
        }
        settings.reset_parts();
        // The rejected calls and the reset leave the accepted values alone.
        assert!(settings.set_scale(0.07).is_ok());
        assert!(settings.set_overlap(8).is_ok());
    }
}
