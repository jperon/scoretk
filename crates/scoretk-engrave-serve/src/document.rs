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

//! One engraved score, its screen geometry and a reusable 8-bit grey buffer.

use scoretk_engrave::{
    screen_staff_px_at, DisplayList, EngraveOptions, Engraver, PageSpec, PartInfo, SP,
};
use scoretk_render_raster::display::draw_display_list;
use scoretk_render_raster::{Gray8, Point};

use crate::{reader, Settings};

/// A document opened for one screen size.
///
/// Only the engraver's compact atoms and the single page buffer survive
/// [`Document::open`]: the source bytes and the pivot `Score` are freed
/// inside that function before the handle is returned.
pub struct Document {
    engraver: Engraver,
    /// Allocated once per document and grown to the tallest page rendered so
    /// far; reused by every page render.
    buffer: Vec<u8>,
    width: usize,
    /// Screen height: the minimum height of every page image.
    height: usize,
    staff_px: i32,
    /// Bottom margin (1/1024 staff space), symmetric with the top margin of
    /// the page geometry.
    bottom_margin: i32,
    /// Parts of the score, collected before the `Score` is dropped: the
    /// `parts` command must name them without keeping the model alive.
    parts: Vec<PartInfo>,
}

/// Pixel length of a layout distance (1/1024 staff space), rounded up so the
/// lowest drawn row stays inside the buffer.
fn length_px(fixed: i32, staff_px: i32) -> usize {
    let value = i64::from(fixed.max(0)) * i64::from(staff_px);
    ((value + i64::from(SP) - 1) / i64::from(SP)) as usize
}

/// Lowest drawn row of a page's display list, shared by the height query and
/// the render so that both compute exactly the same image height.
fn content_bottom_of(list: &DisplayList) -> i32 {
    list.items
        .iter()
        .filter_map(|item| item.bbox(list))
        .map(|(_, _, _, bottom)| bottom)
        .max()
        .unwrap_or(0)
}

impl Document {
    /// Reads a score and prepares it for a `width × height` screen.
    pub fn open(path: &str, width: u32, height: u32) -> Result<Self, String> {
        Self::open_with(path, width, height, &Settings::default())
    }

    /// Same as [`Self::open`], with the caller's engraving [`Settings`].
    ///
    /// `Settings::scale` multiplies the pixels per staff space (the stored
    /// `staff_px` is the effective, rounded value); `Settings::text_scale`
    /// multiplies every text style and never changes the staff size.
    /// `Settings::part_sizes` is exactly
    /// [`EngraveOptions::part_mag_percent`]: `(0-based part index, percent)`.
    /// `Settings::overlap` is [`EngraveOptions::overlap`]: systems repeated
    /// at the top of the next page (0 keeps the ordinary pagination).
    /// `Settings::hide_empty_staves` is
    /// [`EngraveOptions::hide_empty_staves`]: staves with no note are hidden
    /// from the second system on (the first one keeps all its staves).
    /// `Settings::syllabic_beams` is [`EngraveOptions::syllabic_beams`]:
    /// break beams between notes of different syllables on sung staves
    /// (default true, like LilyPond `autoBeaming`; source:
    /// `lily/auto-beam-engraver.cc` `set_beaming`).
    /// `Settings::transpose` is [`EngraveOptions::transpose_semitones`]:
    /// signed semitones applied to the written pitch (0 keeps it).
    /// `Settings::ly_score` selects one LilyPond `\score` by index, with
    /// `None` keeping the reader's recommendation.
    pub fn open_with(
        path: &str,
        width: u32,
        height: u32,
        settings: &Settings,
    ) -> Result<Self, String> {
        if width == 0 || height == 0 {
            return Err("invalid page size: width and height must be positive".to_owned());
        }
        if !settings.scale.is_finite() || !settings.text_scale.is_finite() {
            return Err("invalid engraving scale: must be finite".to_owned());
        }
        let bytes = (width as usize)
            .checked_mul(height as usize)
            .ok_or_else(|| "page size overflow".to_owned())?;
        let (engraver, staff_px, parts) = {
            // Both the input bytes and the `Score` die at the end of this
            // block; `Engraver` keeps atoms, breaks, staves and credits only.
            let score = reader::read_score_with(path, settings.ly_score)?;
            let parts = scoretk_engrave::part_infos(&score);
            let staff_px = screen_staff_px_at(width, height, settings.scale);
            let mut spec = PageSpec::for_screen_with_score_at(
                width,
                height,
                &score,
                settings.scale,
                settings.text_scale,
            );
            // The screen geometry helper has no options: the engraver reads
            // this flag from the spec, not from `EngraveOptions`, so forward
            // it here like `EngraveOptions::from_verovio` does for wasm.
            spec.hide_empty_staves = settings.hide_empty_staves;
            spec.syllabic_beams = settings.syllabic_beams;
            let options = EngraveOptions {
                part_mag_percent: settings.part_sizes.clone(),
                overlap: settings.overlap,
                hide_empty_staves: settings.hide_empty_staves,
                syllabic_beams: settings.syllabic_beams,
                transpose_semitones: settings.transpose,
                // Same choice as the web: Verovio's default `breaks` is "auto".
                ignore_encoded_breaks: true,
                ..EngraveOptions::default()
            };
            let engraver = Engraver::new_with_options(&score, spec, &options)
                .map_err(|error| format!("cannot engrave {path}: {error}"))?;
            (engraver, staff_px, parts)
        };
        let bottom_margin = engraver.spec().margin_top;
        Ok(Self {
            engraver,
            buffer: vec![255; bytes],
            width: width as usize,
            height: height as usize,
            staff_px,
            bottom_margin,
            parts,
        })
    }

    /// Parts of the open score, indexed like `EngraveOptions::part_mag_percent`
    /// and the wasm `partSizes`.
    pub fn parts(&self) -> &[PartInfo] {
        &self.parts
    }

    pub fn page_count(&self) -> usize {
        self.engraver.page_count()
    }

    /// Engraved pixel height of a page, without drawing it.
    ///
    /// This is the `H` the line protocol's `page` reply announces and the C
    /// ABI's caller needs before allocating the grey buffer. It uses the same
    /// display list and the same rounding as [`Self::page`], so the two never
    /// disagree. The reusable buffer is left untouched.
    pub fn page_height(&self, page: usize) -> Result<usize, String> {
        Ok(self.image_height(self.content_bottom(page)?))
    }

    fn content_bottom(&self, page: usize) -> Result<i32, String> {
        if page >= self.page_count() {
            return Err(format!(
                "page {page} out of range (document has {} pages)",
                self.page_count()
            ));
        }
        Ok(content_bottom_of(&self.engraver.page(page)))
    }

    fn image_height(&self, content_bottom: i32) -> usize {
        let content = length_px(content_bottom, self.staff_px);
        if content > self.height {
            length_px(content_bottom + self.bottom_margin, self.staff_px)
        } else {
            self.height
        }
    }

    /// 1-based ordinals of the first and last measure drawn on a page and
    /// the score's total measures. Reads the plan only: no page is rendered,
    /// so the reusable grey buffer is left untouched.
    pub fn page_measures(&self, page: usize) -> Option<(usize, usize, usize)> {
        self.engraver.page_measures(page)
    }

    pub fn dimensions(&self) -> (usize, usize) {
        (self.width, self.height)
    }

    /// Draws a 0-based page into the reusable buffer and returns its bytes and
    /// pixel height.
    ///
    /// The image is `width × height`. When the page's content fits the screen
    /// (its lowest drawn item is at most `height` pixels down), the image is
    /// exactly the screen: its bottom margin is already inside that height.
    /// When the content does not fit, the engraver has laid a system taller
    /// than the screen out whole on a page of its own, and the image grows to
    /// the bottom of the content plus the page's bottom margin, rounded up to
    /// the next pixel, so nothing below the screen is clipped.
    ///
    /// The display list is local to this call: no page is cached between
    /// renders, so memory does not grow with the number of pages.
    pub fn page(&mut self, page: usize) -> Result<(&[u8], usize), String> {
        if page >= self.page_count() {
            return Err(format!(
                "page {page} out of range (document has {} pages)",
                self.page_count()
            ));
        }
        let list = self.engraver.page(page);
        let height = self.image_height(content_bottom_of(&list));
        let Some(bytes) = self.width.checked_mul(height) else {
            return Err("page size overflow".to_owned());
        };
        if self.buffer.len() < bytes {
            self.buffer.resize(bytes, 255);
        }
        // The protocol has no padding, so the row pitch is exactly `width`.
        let Some(mut gray) =
            Gray8::new_with_stride(&mut self.buffer, self.width, height, self.width)
        else {
            return Err("invalid page buffer".to_owned());
        };
        draw_display_list(&list, &mut gray, Point::new(0, 0), self.staff_px);
        Ok((&self.buffer[..bytes], height))
    }
}

/// One open + render of up to `pages` pages + close, for the heap example.
///
/// Returns the number of pages actually drawn (a short score has fewer).
pub fn cycle(path: &str, width: u32, height: u32, pages: usize) -> Result<usize, String> {
    let mut document = Document::open(path, width, height)?;
    let drawn = pages.min(document.page_count());
    for page in 0..drawn {
        document.page(page)?;
    }
    Ok(drawn)
}

#[cfg(test)]
mod tests {
    use super::*;
    use scoretk_engrave::{Geometry, ItemKind};

    /// A corpus score with one staff and one lyric syllable.
    fn lyric_score() -> String {
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/corpus/ly/v3_lyricsline01.ly")
            .to_str()
            .unwrap()
            .to_owned()
    }

    /// Pixel em of the tallest lyric glyph on page 0: the display em is in
    /// fixed staff spaces, so it only becomes a size on screen once the
    /// pixels per staff space are applied.
    fn lyric_px(scale: f64, text: f64) -> i32 {
        const WIDTH: u32 = 600;
        const HEIGHT: u32 = 800;
        let mut settings = Settings::default();
        settings.set_scale(scale).unwrap();
        settings.set_text(text).unwrap();
        let document = settings.open(&lyric_score(), WIDTH, HEIGHT).unwrap();
        let staff_px = screen_staff_px_at(WIDTH, HEIGHT, scale);
        let list = document.engraver.page(0);
        let em = list
            .items
            .iter()
            .filter_map(|item| match item.geometry {
                Geometry::Text { size, .. } if item.kind == ItemKind::Lyrics => Some(size),
                _ => None,
            })
            .max()
            .expect("the witness draws at least one lyric glyph");
        em * staff_px / SP
    }

    #[test]
    fn text_pixels_do_not_follow_the_staff_zoom() {
        // The Kobo exposes the note size and the text size as two independent
        // settings (docs/agents/engraving.md §36): shrinking the notes to fit
        // more music on the screen must not shrink the lyrics with them.
        // 0.6 is the reported note setting; 0.42 is what the Kobo plugin
        // actually sends for it (60 % of its 0.7 base note scale).
        for scale in [1.0, 0.6, 0.42] {
            let plain = lyric_px(scale, 1.0);
            let small = lyric_px(scale, 0.7);
            assert!(
                (small as f64 - 0.7 * plain as f64).abs() <= 1.0,
                "text 0.7 must draw 0.7 of text 1 at scale {scale} ({small} vs {plain})"
            );
        }
        for scale in [0.6, 0.42] {
            for text in [1.0, 0.7] {
                assert_eq!(
                    lyric_px(1.0, text),
                    lyric_px(scale, text),
                    "text {text} must draw the same pixels at scale {scale}"
                );
            }
        }
    }
}
