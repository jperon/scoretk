// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/scorepageviewlayout.cpp:199-229`
// (`ScorePageViewLayout::doLayout`) and `scorerenderer.cpp:49-52`
// (`ScoreRenderer::layoutScore`) of MuseScore Studio 4.7.4 (tag v4.7.4),
// Copyright (C) MuseScore Limited and others, modified (rewritten in Rust)
// in 2026: atoms are computed once, a page is engraved on demand, and the
// whole-document `System*`/`Page*` graph is never built.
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

//! Fixed-point engraving of the main score's visible staves into a page-local
//! display list.
//!
//! `no_std` + `alloc`, no I/O. Geometry is i32 in 1/1024 staff space: the same
//! bytes are produced on the host, on wasm and on the Kobo's Cortex-A8.
//!
//! ```
//! use scoretk_engrave::{Engraver, PageSpec};
//! use scoretk_core::model::{Part, Score};
//!
//! let mut score = Score::new();
//! let part = score.add_part(Part::new("Piano", "Pno."));
//! score.add_staff(part);
//! let engraver = Engraver::new(&score, PageSpec::default())?;
//! assert_eq!(engraver.page_count(), 1);
//! assert!(engraver.page(0).items.is_empty()); // no measure, no staff lines yet
//! # Ok::<(), scoretk_engrave::EngraveError>(())
//! ```
//!
//! Hidden staves and hidden parts are filtered out once in
//! [`Engraver::new`], like MuseScore's `System::staves`; excerpts/parts of a
//! `.mscz` are not engraved as independent scores.

#![no_std]

extern crate alloc;

use alloc::vec::Vec;
use core::fmt;

use scoretk_core::model::{Credit, Score};

mod accidental_glyph;
mod accidentals;
mod arpeggios;
mod articulations;
pub mod atoms;
pub mod bar_style;
mod barline_types;
mod barline_width;
mod beam_up;
pub mod breaking;
mod centering;
mod chord_lines;
mod clef;
mod clef_spacing;
pub mod courtesy;
mod credits;
mod cross_staff;
mod curve_shape;
pub mod curves;
pub mod decor;
mod direction_offset;
pub mod display;
mod dynamic_text;
mod figured_bass;
mod fingerings;
mod folded_measures;
mod frames;
mod glissandos;
mod grace;
mod grace_beams;
pub mod hairpin_lines;
pub mod hairpin_text;
pub mod hairpins;
pub mod header_footer;
mod header_layout;
pub mod identity;
mod inactive_segments;
mod instrument_change;
mod invisible_items;
mod italic_text;
mod justify;
mod key_layout;
mod key_naturals;
pub mod layout;
pub mod layout_data;
pub mod lines;
pub mod lyrics_audit;
mod measure_number;
mod measure_number_barline;
mod measure_repeat;
mod mmrest_timesig;
pub mod notehead;
pub mod omitted;
mod open_ends;
pub mod options;
mod ornaments;
pub mod parts;
mod rehearsal_mark;
mod rests;
mod rich_text;
pub mod screen;
mod seconds;
mod side_shapes;
pub mod skyline;
mod slur_collisions;
mod slur_direction;
mod snapping;
pub mod spacing;
pub mod staffs;
mod start_repeat;
pub mod style;
mod system_header;
mod text_lines;
mod tie_direction;
mod timesig;
mod timetick;
mod tremolos;
pub mod trill_cue_note;
pub mod tuplet;
mod tuplet_autoplace;
pub mod vertical;
mod vertical_frames;
mod vertical_gap;
mod voices;
mod volta;
mod written_key;
mod written_pitch;

pub use accidental_glyph::AccidentalBracket;
pub use atoms::{Atom, AtomKind, BarCode, ChordAtom, MeasureAtom, NoteAtom};
pub use barline_types::BarSpan;
pub use breaking::SystemPlan;
pub use display::{DisplayItem, DisplayList, Geometry, ItemKind};
pub use identity::{GraceIdentity, NoteIdentity, NoteSourceRange, SourceRef};
pub use layout::PageSpec;
pub use layout_data::{BBox, MeasureLayout, NoteLayout, PageLayout, SystemLayout};
pub use omitted::omitted_elements;
pub use options::{EngraveOptions, MeasureRange};
pub use parts::{part_infos, PartInfo};
pub use screen::{screen_staff_px, screen_staff_px_at};
pub use staffs::StaffInfo;
pub use style::SP;

/// Compact result of one layout pass, reused by `new` and `relayout`.
type BuiltLayout = (
    Vec<Vec<MeasureAtom>>,
    Vec<SystemPlan>,
    Vec<breaking::PageRange>,
    PageSpec,
    Vec<StaffInfo>,
    Vec<Credit>,
);

/// Why engraving is not possible with a given score.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EngraveError {
    /// The pivot model has no visible staff to engrave.
    NoStaff,
    /// `relayout` was called on an engraver that does not own its score.
    NoScore,
}

impl fmt::Display for EngraveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::NoStaff => f.write_str("no staff to engrave"),
            Self::NoScore => f.write_str("engraver does not own a score"),
        }
    }
}

/// The engraver: per-measure atoms computed once, pages engraved on demand.
///
/// `page(n)` reads only the atoms and the page spec; it never reads the
/// `Score` again and never recomputes an atom. The host owns the page cache
/// window of plan §4b.
#[derive(Debug)]
pub struct Engraver {
    /// One atom sequence per visible staff, indexed like `staffs`.
    atoms: Vec<Vec<MeasureAtom>>,
    systems: Vec<SystemPlan>,
    /// Pages to draw: ranges of `systems`, each with its own y positions.
    /// Different from `SystemPlan::page` once an overlap is requested.
    pages: Vec<breaking::PageRange>,
    spec: PageSpec,
    staffs: Vec<StaffInfo>,
    /// Title-frame texts copied once: `page(n)` never borrows the `Score`.
    credits: Vec<Credit>,
    /// The parsed score, owned only by `Engraver::owned`, so `relayout` can
    /// re-run layout without a second copy or a re-read. Never borrowed by
    /// `page(n)`.
    score: Option<Score>,
}

impl Engraver {
    /// Computes the atoms of the whole score (one O(n) pass).
    pub fn new(score: &Score, spec: PageSpec) -> Result<Self, EngraveError> {
        Self::new_with_options(score, spec, &EngraveOptions::default())
    }

    /// Builds an engraver with explicit rendering options. The score is only
    /// read during construction; `page(n)` never needs it again.
    pub fn new_with_options(
        score: &Score,
        spec: PageSpec,
        options: &EngraveOptions,
    ) -> Result<Self, EngraveError> {
        let (atoms, systems, pages, spec, staffs, credits) = Self::build(score, spec, options)?;
        Ok(Self {
            atoms,
            systems,
            pages,
            spec,
            staffs,
            credits,
            score: None,
        })
    }

    /// Takes ownership of the parsed score (moved, never cloned). Callers that
    /// need `relayout` use this entry point; `page(n)` still allocates nothing
    /// proportional to the score.
    pub fn owned(score: Score, options: &EngraveOptions) -> Result<Self, EngraveError> {
        let spec = layout::PageSpec::from_score_with_options(&score, options);
        let (atoms, systems, pages, spec, staffs, credits) = Self::build(&score, spec, options)?;
        Ok(Self {
            atoms,
            systems,
            pages,
            spec,
            staffs,
            credits,
            score: Some(score),
        })
    }

    /// Re-runs the layout with new options on the score already owned by this
    /// engraver. The old atoms and systems are dropped before the new ones are
    /// built, so the peak stays one layout, not two.
    pub fn relayout(&mut self, options: &EngraveOptions) -> Result<(), EngraveError> {
        let Some(score) = self.score.take() else {
            return Err(EngraveError::NoScore);
        };
        self.atoms.clear();
        self.systems.clear();
        self.pages.clear();
        self.staffs.clear();
        self.credits.clear();
        let spec = layout::PageSpec::from_score_with_options(&score, options);
        let built = Self::build(&score, spec, options);
        self.score = Some(score);
        let (atoms, systems, pages, spec, staffs, credits) = built?;
        self.atoms = atoms;
        self.systems = systems;
        self.pages = pages;
        self.spec = spec;
        self.staffs = staffs;
        self.credits = credits;
        Ok(())
    }

    fn build(
        score: &Score,
        spec: PageSpec,
        options: &EngraveOptions,
    ) -> Result<BuiltLayout, EngraveError> {
        let staffs = StaffInfo::from_score_with_options(score, options);
        if staffs.is_empty() {
            return Err(EngraveError::NoStaff);
        }
        // The page spec is authoritative for the caller's text multiplier
        // (a caller may pass a hand-built spec to `new`): the atoms reserve
        // the lyric/annotation widths measured with the *page's* text em,
        // the same size `page(n)` draws, so a zoomed-out staff cannot reserve
        // less than the syllable it prints.
        let metrics = atoms::TextMetrics::from_page(&spec);
        let atoms = atoms::compute_with_metrics(score, options, metrics);
        let credits = score.engraving.credits.clone();
        // The style's VBox height is a print-size constant; wrapped credits at
        // a larger text scale need a taller frame, otherwise they run into
        // the first system.
        let mut spec = spec;
        spec.title_frame_height =
            credits::title_frame_height(&credits, &spec, score.engraving.style.spatium_mm.max(0.1));
        // Bottom credits pushed under the subtitle overflow the frame: the
        // first system has to stay clear of their final boxes, so publish
        // them on the spec for the skyline pass.
        spec.descended_credits = credits::layout_credits(&credits, &spec, 0).descended;
        spec.vertical_frames = vertical_frames::prepare(score, &spec, &atoms, &staffs, options);
        let mut credits = credits;
        if !spec.vertical_frames.is_empty() {
            // Every frame is placed on its own: nothing is left to the title
            // frame.
            credits.clear();
            spec.title_frame_height = 0;
            spec.descended_credits = Vec::new();
        }
        // Page headers/footers are a page-mode feature
        // (`headerfooterlayout.cpp:39-42`): screen and horizontal modes keep
        // the previous output. The option is off by default.
        if options.header_footer && !spec.screen && !options.one_system_per_page {
            spec.header_footer = Some(header_footer::HeaderFooter::from_score(score));
        }
        // Visibility and the resulting system heights are decided once in
        // `breaking::compute_with_atoms`, before pages are assigned; the
        // skylines below can only widen them.
        let (mut systems, mut atoms) =
            breaking::compute_with_atoms(&atoms, &spec, &staffs, options.ignore_encoded_breaks);
        if spec.header_footer.is_some() {
            let pages = breaking::page_count(&systems);
            spec.set_header_footer_total_pages(pages);
        }
        // After breaking, a rebuilt system-start atom must keep the
        // system-object directions of a hidden source staff
        // (`styledef.cpp:1155`, systemFlag): inject them per system so a
        // system hiding the score's global top staff (empty-staff hiding)
        // still gets its marks on that system's top visible staff.
        crate::atoms::inject_system_directions(&mut atoms, score, &staffs, &systems);
        // A preliminary layout gives the shapes of every drawn item; their
        // skylines then set the minimum staff and system distances before
        // the final page is laid out (`systemlayout.cpp:2485-2581, 2900-2989`).
        // The vertical passes below use the canonical pages, never the
        // overlaps: an overlap only changes which systems are redrawn.
        let canonical_pages = breaking::page_ranges(&systems, &spec, 0);
        let skylines =
            layout::all_skylines(&atoms, &spec, &systems, &staffs, &credits, &canonical_pages);
        vertical::apply_skylines(&mut systems, &skylines, &staffs, &spec);
        if !spec.vertical_frames.is_empty() {
            let mut below = spec.clone();
            below.frame_skyline = true;
            let skylines = layout::all_skylines(
                &atoms,
                &below,
                &systems,
                &staffs,
                &credits,
                &canonical_pages,
            );
            vertical_frames::set_min_tops(&mut systems, &spec, &skylines, &canonical_pages);
        }
        breaking::repaginate(&mut systems, &spec);
        if spec.header_footer.is_some() {
            for _ in 0..3 {
                let pages = breaking::page_count(&systems);
                if spec.header_footer_total_pages() == pages {
                    break;
                }
                spec.set_header_footer_total_pages(pages);
                breaking::repaginate(&mut systems, &spec);
            }
        }
        vertical::distribute_all(&mut systems, &staffs, &spec);
        if options.one_system_per_page {
            breaking::one_system_per_page(&mut systems, &spec);
        } else if options.max_systems_per_page > 1 {
            breaking::limit_systems_per_page(&mut systems, &spec, options.max_systems_per_page);
        }
        if options.adjust_page_height {
            spec.page_height = breaking::content_height(&systems, &spec)
                .clamp(spec.margin_top * 2, spec.page_height);
        }
        let mut pages = breaking::page_ranges(&systems, &spec, options.overlap);
        spec.placed_frames = vertical_frames::place(&spec, &systems);
        vertical_frames::add_frame_pages(&mut pages, &spec);
        Ok((atoms, systems, pages, spec, staffs, credits))
    }

    /// Builds an engraver whose page geometry comes from the score's
    /// `<Style>` (page size, margins, spatium). The facade uses this entry
    /// point; `new` remains available for an explicit page geometry.
    pub fn from_score(score: &Score) -> Result<Self, EngraveError> {
        Self::from_score_with_options(score, &EngraveOptions::default())
    }

    /// Page geometry and options derived from the score and the caller's
    /// settings. // Port of the style-driven geometry of `pagestyle.cpp:26-41`.
    pub fn from_score_with_options(
        score: &Score,
        options: &EngraveOptions,
    ) -> Result<Self, EngraveError> {
        let spec = layout::PageSpec::from_score_with_options(score, options);
        Self::new_with_options(score, spec, options)
    }

    /// Engraves one page from the cached atoms and page ranges. An empty
    /// range is returned for an out-of-range page, as before.
    pub fn page(&self, page: usize) -> DisplayList {
        let empty = breaking::PageRange {
            page,
            first: 0,
            count: 0,
            ys: Vec::new(),
        };
        let range = self.pages.get(page).unwrap_or(&empty);
        layout::build_page(
            &self.atoms,
            &self.spec,
            &self.systems,
            &self.staffs,
            &self.credits,
            range,
        )
    }

    /// 1-based ordinals of the first and last measure drawn on a page, and
    /// the total number of measures in the score. Reads the cached page
    /// range, systems and atoms only: no display list is built and the score
    /// is not re-read. `None` for an out-of-range page or a page that draws
    /// no system.
    pub fn page_measures(&self, page: usize) -> Option<(usize, usize, usize)> {
        let range = self.pages.get(page)?;
        let drawn = self
            .systems
            .get(range.first..range.first.checked_add(range.count)?)?;
        let (first_system, last_system) = (drawn.first()?, drawn.last()?);
        let first = first_system.first + 1;
        let last = last_system.first + last_system.count;
        let total = self.atoms.first().map_or(last, |atoms| atoms.len());
        Some((first, last, total))
    }

    /// The visible staves engraved by this instance.
    pub fn staffs(&self) -> &[StaffInfo] {
        &self.staffs
    }

    /// Total number of pages, including those created by an overlap.
    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    /// The cached system breaks (read-only), one record per system.
    pub fn systems(&self) -> &[SystemPlan] {
        &self.systems
    }

    /// The cached atoms of one staff, for diagnostics and the oracle.
    pub fn atoms(&self, staff: usize) -> &[MeasureAtom] {
        &self.atoms[staff]
    }

    pub fn spec(&self) -> &PageSpec {
        &self.spec
    }

    /// Compact layout description of one page (boxes in 1/1024 staff space).
    pub fn page_layout(&self, page: usize) -> layout_data::PageLayout {
        layout_data::PageLayout::from_list(&self.page(page), &self.spec)
    }

    /// Page containing a stable note id, or `None` if it is not engraved.
    /// Equivalent of Verovio's `getPageWithElement`.
    pub fn page_of_element(&self, id: &str) -> Option<usize> {
        layout_data::page_of_element(self, id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::{HALF_SP, SP, STAFF_HEIGHT};
    use alloc::vec;
    use scoretk_core::model::{
        Chord, ChordRest, ChordRestKind, Clef, ClefType, Credit, CreditStyle, Duration, Fraction,
        Key, KeySig, Lyrics, LyricsSyllabic, Measure, Note, Part, Rest, RichText, Segment,
        SegmentItem, SegmentType, Staff, TimeSig, Track,
    };

    /// Top line of the first staff, in fixed-point staff spaces. Staff lines
    /// are pixel-snapped rectangles centred on their y (`tdraw.cpp`), so the
    /// origin is the rectangle's top edge plus half its width.
    fn staff_top(page: &DisplayList) -> i32 {
        page.items
            .iter()
            .filter(|item| item.kind == ItemKind::StaffLine)
            .filter_map(|item| match item.geometry {
                crate::display::Geometry::Rect { y, .. } => Some(y),
                _ => None,
            })
            .min()
            .expect("a staff line")
            + crate::style::STAFF_LINE_WIDTH / 2
    }

    fn one_staff_score() -> Score {
        one_staff_score_with(ClefType::G, Key::G)
    }

    fn one_staff_score_with(clef: ClefType, key: Key) -> Score {
        let mut score = Score::new();
        let part = score.add_part(Part::new("Piano", "Pno."));
        score.add_staff_with(part, Staff::new(part));
        let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 1));
        let mut seg = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
        seg.set_element(Track::from_raw(0), SegmentItem::Clef(Clef::new(clef)));
        measure.add_segment(seg);
        let mut seg = Segment::new(SegmentType::KeySig, Fraction::ZERO, 1);
        seg.set_element(Track::from_raw(0), SegmentItem::KeySig(KeySig::new(key)));
        measure.add_segment(seg);
        let mut seg = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
        seg.set_element(Track::from_raw(0), SegmentItem::TimeSig(TimeSig::new(4, 4)));
        measure.add_segment(seg);
        for (tick, pitch, duration) in [
            (Fraction::ZERO, 67, Duration::quarter()),
            (Fraction::new(1, 4), 76, Duration::quarter()),
            (Fraction::new(1, 2), 60, Duration::quarter()),
            (Fraction::new(3, 4), 53, Duration::quarter()),
        ] {
            let note = score.add_note(Note::new(pitch, 14));
            let mut rest = ChordRest::chord(duration);
            let mut chord = Chord::default();
            chord.notes.push(note);
            rest.kind = scoretk_core::model::ChordRestKind::Chord(chord);
            let mut seg = Segment::new(SegmentType::ChordRest, tick, 1);
            seg.set_element(Track::from_raw(0), SegmentItem::ChordRest(rest));
            measure.add_segment(seg);
        }
        score.add_measure(measure);
        score
    }

    /// One staff of quarter notes with explicit (pitch, tpc) spellings, under
    /// `key`: the caller can then engrave it with a transposition.
    fn score_with_notes(key: Key, notes: &[(u8, i8)]) -> Score {
        let mut score = Score::new();
        let part = score.add_part(Part::new("Piano", "Pno."));
        score.add_staff_with(part, Staff::new(part));
        let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 1));
        let mut seg = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
        seg.set_element(
            Track::from_raw(0),
            SegmentItem::Clef(Clef::new(ClefType::G)),
        );
        measure.add_segment(seg);
        let mut seg = Segment::new(SegmentType::KeySig, Fraction::ZERO, 1);
        seg.set_element(Track::from_raw(0), SegmentItem::KeySig(KeySig::new(key)));
        measure.add_segment(seg);
        let mut seg = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
        seg.set_element(Track::from_raw(0), SegmentItem::TimeSig(TimeSig::new(4, 4)));
        measure.add_segment(seg);
        for (index, &(pitch, note_tpc)) in notes.iter().enumerate() {
            let note = score.add_note(Note::new(pitch, note_tpc));
            let mut chord_rest = ChordRest::chord(Duration::quarter());
            let mut chord = Chord::default();
            chord.notes.push(note);
            chord_rest.kind = ChordRestKind::Chord(chord);
            let tick = Fraction::new(index as i64, 4);
            let mut seg = Segment::new(SegmentType::ChordRest, tick, 1);
            seg.set_element(Track::from_raw(0), SegmentItem::ChordRest(chord_rest));
            measure.add_segment(seg);
        }
        score.add_measure(measure);
        score
    }

    /// Clef glyph origin on the staff line declared by its `ClefType`.
    ///
    /// // Port of `tlayout.cpp:1696`: `yoff = lineDist * (5 - ClefInfo::line)`
    /// before the `spatium` scale, and `clef.cpp:51` gives line 2 to G,
    /// `clef.cpp:73` line 4 to F, `clef.cpp:62` line 3 to C3. On a five-line
    /// staff the top line is y = 0, so G, F and C3 sit 3, 1 and 2 sp below it.
    #[test]
    fn clef_glyph_origin_follows_the_staff_line_of_its_type() {
        for (clef, offset) in [
            (ClefType::G, 3 * SP),
            (ClefType::F, SP),
            (ClefType::C3, 2 * SP),
        ] {
            let score = one_staff_score_with(clef, Key::C);
            let engraver = Engraver::from_score(&score).unwrap();
            let page = engraver.page(0);
            let top = staff_top(&page);
            let glyph = page
                .items
                .iter()
                .find(|item| item.kind == ItemKind::Clef)
                .expect("one header clef");
            assert_eq!(glyph.origin().1, top + offset, "{clef:?}");
        }
    }

    /// A key signature follows the lines of the clef in force.
    ///
    /// // Port of `tlayout.cpp:3443` (`ClefInfo::lines(clef)`) and
    /// `tdraw.cpp:2106-2113` (`y = ks.line * step`, `step = spatium / 2`).
    /// `clef.cpp:73` puts the first F-clef sharp on line 2, i.e. the second
    /// line from the top, one staff space below the top line.
    #[test]
    fn bass_clef_key_signature_uses_the_bass_clef_lines() {
        let score = one_staff_score_with(ClefType::F, Key::G);
        let engraver = Engraver::from_score(&score).unwrap();
        let page = engraver.page(0);
        let top = staff_top(&page);
        let sharp = page
            .items
            .iter()
            .find(|item| item.kind == ItemKind::Accidental)
            .expect("one sharp");
        assert_eq!(sharp.origin().1, top + SP);
    }

    /// Treble is the witness: its key-signature positions must not move.
    /// The seventh flat of C-flat major sits on line 7 of the G row
    /// (`clef.cpp:51`, last entry `7`), not on the top line.
    #[test]
    fn treble_key_signature_positions_are_unchanged() {
        let sharp_page = {
            let score = one_staff_score_with(ClefType::G, Key::G);
            Engraver::from_score(&score).unwrap().page(0).clone()
        };
        let top = staff_top(&sharp_page);
        let sharp = sharp_page
            .items
            .iter()
            .find(|item| item.kind == ItemKind::Accidental)
            .expect("one sharp");
        assert_eq!(sharp.origin().1, top, "first G-clef sharp stays on line 0");

        let flats_page = {
            let score = one_staff_score_with(ClefType::G, Key::C_FLAT);
            Engraver::from_score(&score).unwrap().page(0).clone()
        };
        let flat = flats_page
            .items
            .iter()
            .rfind(|item| item.kind == ItemKind::Accidental)
            .expect("seven flats");
        assert_eq!(flat.origin().1, top + 7 * HALF_SP);
    }

    /// A clef change inside a measure moves both the clef glyph and the key
    /// signature that follows it (`atoms.rs`'s per-segment `clef`).
    #[test]
    fn a_mid_measure_clef_change_moves_the_following_key_signature() {
        let mut score = Score::new();
        let part = score.add_part(Part::new("Piano", "Pno."));
        score.add_staff_with(part, Staff::new(part));
        let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 1));
        let track = Track::from_raw(0);
        let mut seg = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
        seg.set_element(track, SegmentItem::Clef(Clef::new(ClefType::G)));
        measure.add_segment(seg);
        let mut seg = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
        let mut rest = ChordRest::chord(Duration::whole());
        rest.kind = scoretk_core::model::ChordRestKind::Rest(scoretk_core::model::Rest::default());
        seg.set_element(track, SegmentItem::ChordRest(rest));
        measure.add_segment(seg);
        let mut seg = Segment::new(SegmentType::Clef, Fraction::new(1, 4), 1);
        seg.set_element(track, SegmentItem::Clef(Clef::new(ClefType::F)));
        measure.add_segment(seg);
        let mut seg = Segment::new(SegmentType::KeySig, Fraction::new(1, 2), 1);
        seg.set_element(track, SegmentItem::KeySig(KeySig::new(Key::G)));
        measure.add_segment(seg);
        score.add_measure(measure);

        let engraver = Engraver::from_score(&score).unwrap();
        let page = engraver.page(0);
        let top = staff_top(&page);
        let clefs: Vec<i32> = page
            .items
            .iter()
            .filter(|item| item.kind == ItemKind::Clef)
            .map(|item| item.origin().1)
            .collect();
        assert_eq!(clefs, vec![top + 3 * SP, top + SP], "G then F");
        let sharp = page
            .items
            .iter()
            .find(|item| item.kind == ItemKind::Accidental)
            .expect("one sharp after the clef change");
        assert_eq!(sharp.origin().1, top + SP, "the sharp follows F, not G");
    }

    /// A 70 % staff has 70 % noteheads (and stems, ledgers and lyrics),
    /// as `Staff::staffMag` scales the staff's spatium (`staff.cpp:977-1004`)
    /// and `EngravingItem::mag` its drawn items (`engravingitem.cpp:2911`).
    #[test]
    fn a_seventy_percent_staff_draws_seventy_percent_noteheads() {
        let mut score = one_staff_score();
        let second_part = score.add_part(Part::new("Bass", "B."));
        let second_staff = score.add_staff(second_part);
        let track = Track::new(second_staff, 0);
        for segment in &mut score.measures[0].segments {
            let copy = segment
                .iter_elements()
                .find(|(source, _)| source.voice() == 0)
                .map(|(_, item)| item.clone());
            if matches!(copy, Some(SegmentItem::ChordRest(_))) {
                segment.set_element(track, copy.unwrap());
            }
        }
        score.staves[1].user_mag_percent = 70;
        let engraver = Engraver::from_score(&score).unwrap();
        let page = engraver.page(0);
        let head_width = |staff: usize| -> i32 {
            let item = page
                .items
                .iter()
                .find(|item| item.kind == ItemKind::Notehead && item.source.staff() == Some(staff))
                .expect("a notehead");
            let (x0, _, x1, _) = item.bbox(&page).expect("a notehead box");
            x1 - x0
        };
        let full = head_width(0);
        let small = head_width(1);
        let expected = full * EngraveOptions::mag_fixed(70) / 1024;
        assert!(
            (small - expected).abs() <= 2,
            "head widths: full {full}, small {small}, expected {expected}"
        );
        assert!(page.count(ItemKind::StaffLine) == 10);
    }

    /// A runtime part override replaces `Staff::user_mag_percent` without
    /// touching the model: cantus can change a staff size at a new layout.
    #[test]
    fn a_part_mag_override_scales_that_part_only() {
        let mut score = one_staff_score();
        let second_part = score.add_part(Part::new("Bass", "B."));
        let second_staff = score.add_staff(second_part);
        let track = Track::new(second_staff, 0);
        for segment in &mut score.measures[0].segments {
            let copy = segment
                .iter_elements()
                .find(|(source, _)| source.voice() == 0)
                .map(|(_, item)| item.clone());
            if matches!(copy, Some(SegmentItem::ChordRest(_))) {
                segment.set_element(track, copy.unwrap());
            }
        }
        let options = EngraveOptions {
            part_mag_percent: alloc::vec![(1, 70)],
            ..EngraveOptions::default()
        };
        let engraver = Engraver::from_score_with_options(&score, &options).unwrap();
        assert_eq!(score.staves[1].user_mag_percent, 100, "model unchanged");
        assert_eq!(engraver.staffs()[0].mag, 1024);
        assert_eq!(engraver.staffs()[1].mag, EngraveOptions::mag_fixed(70));
        let page = engraver.page(0);
        let heads: Vec<&crate::display::DisplayItem> = page
            .items
            .iter()
            .filter(|item| item.kind == ItemKind::Notehead)
            .collect();
        assert!(heads.iter().any(|item| matches!(
            item.geometry,
            crate::display::Geometry::Path { mag, .. } if mag == EngraveOptions::mag_fixed(70)
        )));
    }

    #[test]
    fn zoom_and_page_pixels_change_the_spec_not_the_default() {
        let score = one_staff_score();
        let print = Engraver::from_score(&score).unwrap();
        let options = EngraveOptions {
            scale: 2.0,
            page_width_px: Some(800),
            page_height_px: Some(600),
            ..EngraveOptions::default()
        };
        let zoomed = Engraver::from_score_with_options(&score, &options).unwrap();
        assert_eq!(print.spec().spatium_mm, 1.75);
        assert!(zoomed.spec().spatium_mm > print.spec().spatium_mm);
        assert_eq!(zoomed.page_count(), print.page_count());
        // The default page still derives from the score style.
        assert!(print.spec().printable_width > 0 && print.spec().page_height > 0);
    }

    #[test]
    fn legacy_lyric_size_scales_only_the_lyric_style() {
        // This test pins the *legacy* scoretk-name option, which scales only
        // the MuseScore 10 pt lyricist style (`PageSpec::lyric_font_size`).
        // It does not set `lyric_size_mei`, i.e. it is not the cantus
        // "Taille du texte" knob: the other text families keep their own
        // style sizes on that path. The global rule for the explicit MEI
        // option is pinned by `engrave_text_size_all.rs` (facade) and by
        // `layout::text_font_em` below.
        let score = one_staff_score();
        let normal = Engraver::from_score(&score).unwrap();
        let options = EngraveOptions {
            lyric_size: 9.0, // twice Verovio's 4.5 default
            ..EngraveOptions::default()
        };
        let bigger = Engraver::from_score_with_options(&score, &options).unwrap();
        assert_eq!(normal.spec().lyric_font_size, 10.0);
        assert_eq!(bigger.spec().lyric_font_size, 20.0);
        let em = |engraver: &Engraver| crate::layout::lyric_em(engraver.spec());
        assert_eq!(em(&bigger), 2 * em(&normal));
        // Note glyphs use their SMuFL size, not the text style.
        assert_eq!(bigger.staffs()[0].mag, normal.staffs()[0].mag);
    }

    /// The `lyrsz` witness: a 1.25 mm spatium and an 11 pt lyric style.
    /// MuseScore's lyric text is spatium-dependent, so its em is the point
    /// size against the *default* 1.75 mm spatium, not the score's 1.25 mm
    /// one (`TextFragment::calculatedFontSize`, `dom/textbase.cpp:935-947`).
    #[test]
    fn lyric_em_reads_the_lyrics_style_at_the_default_spatium() {
        let mut score = one_staff_score();
        score.engraving.style.spatium_mm = 1.25;
        score.engraving.style.lyricist_font_size = 12.0;
        score.engraving.style.set_value("lyricsOddFontSize", "11");
        let engraver = Engraver::from_score(&score).unwrap();
        assert_eq!(engraver.spec().lyric_font_size, 11.0);
        // 11 pt / 1.75 mm = 2.2175 sp; the lyricist 12 pt / 1.25 gave 3.3867.
        assert_eq!(crate::layout::lyric_em(engraver.spec()), 2270);
    }

    #[test]
    fn lyric_em_honours_a_spatium_independent_lyrics_style() {
        let mut score = one_staff_score();
        score.engraving.style.spatium_mm = 1.25;
        score.engraving.style.set_value("lyricsOddFontSize", "11");
        score
            .engraving
            .style
            .set_value("lyricsOddFontSpatiumDependent", "0");
        let engraver = Engraver::from_score(&score).unwrap();
        // Without spatium dependence the 11 pt is physical: 11 pt / 1.25 mm.
        assert_eq!(crate::layout::lyric_em(engraver.spec()), 3178);
    }

    #[test]
    fn measure_number_em_follows_the_style_spatium_flag() {
        // 4.7.4 defaults to independent (`styledef.cpp:1212`); the 4.7.3
        // witness style file says dependent. The score's value must win.
        let mut score = one_staff_score();
        score.engraving.style.spatium_mm = 1.25;
        let em = |score: &Score| {
            let engraver = Engraver::from_score(score).unwrap();
            let spec = engraver.spec();
            crate::layout::text_font_em(
                spec,
                crate::style::MEASURE_NUMBER_FONT_SIZE,
                spec.measure_number_font_spatium_dependent,
            )
        };
        assert_eq!(em(&score), 2311); // independent: 8 pt at 1.25 mm
        score
            .engraving
            .style
            .set_value("measureNumberFontSpatiumDependent", "1");
        assert_eq!(em(&score), 1651); // dependent: 8 pt / 1.75 mm
    }

    #[test]
    fn cantus_text_size_still_overrides_the_lyrics_style() {
        let mut score = one_staff_score();
        score.engraving.style.spatium_mm = 1.25;
        score.engraving.style.set_value("lyricsOddFontSize", "11");
        let options = EngraveOptions {
            lyric_size_mei: Some(4.5),
            ..EngraveOptions::default()
        };
        let engraver = Engraver::from_score_with_options(&score, &options).unwrap();
        assert_eq!(crate::layout::lyric_em(engraver.spec()), 2304);
    }

    #[test]
    fn verovio_lyric_size_matches_half_a_staff_space_per_mei_unit() {
        let score = one_staff_score();
        let print = Engraver::from_score(&score).unwrap();
        // cantus passes 4.5 (Verovio's default) explicitly: this must use the
        // Verovio mapping, while an unchanged default stays MuseScore-faithful.
        let options = EngraveOptions::from_verovio(3000, 2000, 40, 4.5, false, false, 0, 0);
        let verovio = Engraver::from_score_with_options(&score, &options).unwrap();
        assert_eq!(verovio.spec().lyric_em_override, Some(2304));
        assert_eq!(crate::layout::lyric_em(verovio.spec()), 2304);
        let print_em = crate::layout::lyric_em(print.spec());
        assert_ne!(print_em, 2304, "the MuseScore 10 pt default must not move");
        assert_eq!(print.spec().lyric_font_size, 10.0);
        // One MEI unit = half a staff space; doubling lyricSize doubles the em.
        let bigger = EngraveOptions::from_verovio(3000, 2000, 40, 9.0, false, false, 0, 0);
        let bigger = Engraver::from_score_with_options(&score, &bigger).unwrap();
        assert_eq!(crate::layout::lyric_em(bigger.spec()), 2 * 2304);
        assert_eq!(bigger.staffs()[0].mag, print.staffs()[0].mag);
        // A VEROVIO_STAFF_PX_AT_100 page keeps the ratio at any zoom.
        let zoomed = EngraveOptions::from_verovio(1500, 1000, 80, 4.5, false, false, 0, 0);
        let zoomed = Engraver::from_score_with_options(&score, &zoomed).unwrap();
        assert_eq!(crate::layout::lyric_em(zoomed.spec()), 2304);
    }

    #[test]
    fn adjust_page_height_shrinks_the_viewbox_to_the_content() {
        let score = one_staff_score();
        let print = Engraver::from_score(&score).unwrap();
        let options = EngraveOptions {
            adjust_page_height: true,
            ..EngraveOptions::default()
        };
        let adjusted = Engraver::from_score_with_options(&score, &options).unwrap();
        assert!(adjusted.spec().page_height < print.spec().page_height);
        assert!(adjusted.spec().page_height >= 2 * adjusted.spec().margin_top);
        assert_eq!(adjusted.page_count(), print.page_count());
    }

    fn two_staff_score_with_an_empty_second_system() -> Score {
        let mut score = Score::new();
        let part = score.add_part(Part::new("Piano", "Pno."));
        let first = score.add_staff_with(part, Staff::new(part));
        let second = score.add_staff(part);
        for measure_index in 0..2 {
            let mut measure = Measure::new(
                measure_index,
                Fraction::new(measure_index as i64, 1),
                Fraction::new(1, 1),
            );
            for staff in [first, second] {
                let track = Track::new(staff, 0);
                let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
                clef.set_element(track, SegmentItem::Clef(Clef::new(ClefType::G)));
                measure.add_segment(clef);
                let mut time = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
                time.set_element(track, SegmentItem::TimeSig(TimeSig::new(4, 4)));
                measure.add_segment(time);
            }
            for voice in 0..2 {
                let track = Track::new(if voice == 0 { first } else { second }, 0);
                let kind = if voice == 0 || measure_index == 0 {
                    let note = score.add_note(Note::new(67, 14));
                    let mut chord = Chord::default();
                    chord.notes.push(note);
                    scoretk_core::model::ChordRestKind::Chord(chord)
                } else {
                    scoretk_core::model::ChordRestKind::Rest(scoretk_core::model::Rest::default())
                };
                let mut rest = ChordRest::chord(Duration::whole());
                rest.kind = kind;
                let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
                segment.set_element(track, SegmentItem::ChordRest(rest));
                measure.add_segment(segment);
            }
            if measure_index == 0 {
                measure.line_break = true;
            }
            score.add_measure(measure);
        }
        score
    }

    #[test]
    fn an_empty_staff_is_hidden_on_later_systems_but_not_the_first() {
        let score = two_staff_score_with_an_empty_second_system();
        let plain = Engraver::from_score(&score).unwrap();
        let options = EngraveOptions {
            hide_empty_staves: true,
            ..EngraveOptions::default()
        };
        let condensed = Engraver::from_score_with_options(&score, &options).unwrap();
        let staff_lines = |engraver: &Engraver| {
            (0..engraver.page_count())
                .flat_map(|page| engraver.page(page).items)
                .filter(|item| item.kind == ItemKind::StaffLine)
                .count()
        };
        assert_eq!(staff_lines(&plain), 4 * 5, "two staves on two systems");
        assert_eq!(
            staff_lines(&condensed),
            3 * 5,
            "the first system keeps both staves, the second keeps one"
        );
    }

    fn two_staff_score_with_empty_second_staff() -> Score {
        // Both systems: staff 0 has notes, staff 1 only rests.
        let mut score = Score::new();
        let part = score.add_part(Part::new("Piano", "Pno."));
        let first = score.add_staff_with(part, Staff::new(part));
        let second = score.add_staff(part);
        for measure_index in 0..2 {
            let mut measure = Measure::new(
                measure_index,
                Fraction::new(measure_index as i64, 1),
                Fraction::new(1, 1),
            );
            for staff in [first, second] {
                let track = Track::new(staff, 0);
                let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
                clef.set_element(track, SegmentItem::Clef(Clef::new(ClefType::G)));
                measure.add_segment(clef);
                let mut time = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
                time.set_element(track, SegmentItem::TimeSig(TimeSig::new(4, 4)));
                measure.add_segment(time);
            }
            for voice in 0..2 {
                let track = Track::new(if voice == 0 { first } else { second }, 0);
                let kind = if voice == 0 {
                    let note = score.add_note(Note::new(67, 14));
                    let mut chord = Chord::default();
                    chord.notes.push(note);
                    scoretk_core::model::ChordRestKind::Chord(chord)
                } else {
                    scoretk_core::model::ChordRestKind::Rest(scoretk_core::model::Rest::default())
                };
                let mut rest = ChordRest::chord(Duration::whole());
                rest.kind = kind;
                let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
                segment.set_element(track, SegmentItem::ChordRest(rest));
                measure.add_segment(segment);
            }
            if measure_index == 0 {
                measure.line_break = true;
            }
            score.add_measure(measure);
        }
        score
    }

    #[test]
    fn style_hide_empty_staves_hides_on_first_system_when_allowed() {
        // Port of MuseScore `dontHideStavesInFirstSystem=false`
        // (`systemlayout.cpp`): hide empty staves even on the first system.
        let mut score = two_staff_score_with_empty_second_staff();
        score.engraving.style.hide_empty_staves = true;
        score.engraving.style.dont_hide_staves_in_first_system = false;
        let engraver = Engraver::from_score(&score).unwrap();
        let staff_lines = (0..engraver.page_count())
            .flat_map(|page| engraver.page(page).items)
            .filter(|item| item.kind == ItemKind::StaffLine)
            .count();
        assert_eq!(
            staff_lines,
            2 * 5,
            "both systems keep only the sounding staff"
        );
    }

    #[test]
    fn style_hide_empty_staves_keeps_first_system_by_default() {
        // Default `dontHideStavesInFirstSystem=true`: first system keeps all
        // staves, later systems hide empty ones (style-driven, no options).
        let mut score = two_staff_score_with_an_empty_second_system();
        score.engraving.style.hide_empty_staves = true;
        let engraver = Engraver::from_score(&score).unwrap();
        let staff_lines = (0..engraver.page_count())
            .flat_map(|page| engraver.page(page).items)
            .filter(|item| item.kind == ItemKind::StaffLine)
            .count();
        assert_eq!(staff_lines, 3 * 5);
    }

    #[test]
    fn no_hide_empty_staves_style_keeps_all_staves() {
        let score = two_staff_score_with_an_empty_second_system();
        let engraver = Engraver::from_score(&score).unwrap();
        let staff_lines = (0..engraver.page_count())
            .flat_map(|page| engraver.page(page).items)
            .filter(|item| item.kind == ItemKind::StaffLine)
            .count();
        assert_eq!(staff_lines, 4 * 5, "style off must not hide staves");
    }

    fn two_staff_score_with_all_empty_second_system() -> Score {
        // System 1: both staves sound. System 2: both staves are only rests.
        let mut score = Score::new();
        let part = score.add_part(Part::new("Piano", "Pno."));
        let first = score.add_staff_with(part, Staff::new(part));
        let second = score.add_staff(part);
        for measure_index in 0..2 {
            let mut measure = Measure::new(
                measure_index,
                Fraction::new(measure_index as i64, 1),
                Fraction::new(1, 1),
            );
            for staff in [first, second] {
                let track = Track::new(staff, 0);
                let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
                clef.set_element(track, SegmentItem::Clef(Clef::new(ClefType::G)));
                measure.add_segment(clef);
                let mut time = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
                time.set_element(track, SegmentItem::TimeSig(TimeSig::new(4, 4)));
                measure.add_segment(time);
            }
            for staff in [first, second] {
                let track = Track::new(staff, 0);
                let kind = if measure_index == 0 {
                    let note = score.add_note(Note::new(67, 14));
                    let mut chord = Chord::default();
                    chord.notes.push(note);
                    scoretk_core::model::ChordRestKind::Chord(chord)
                } else {
                    scoretk_core::model::ChordRestKind::Rest(scoretk_core::model::Rest::default())
                };
                let mut rest = ChordRest::chord(Duration::whole());
                rest.kind = kind;
                let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
                segment.set_element(track, SegmentItem::ChordRest(rest));
                measure.add_segment(segment);
            }
            if measure_index == 0 {
                measure.line_break = true;
            }
            score.add_measure(measure);
        }
        score
    }

    #[test]
    fn style_hide_empty_staves_keeps_only_first_staff_when_system_is_all_empty() {
        // Port of MuseScore `SystemLayout::hideEmptyStaves`
        // (`systemlayout.cpp:737-744`): when the whole system is empty and no
        // staff has `showIfEntireSystemEmpty`, unhide only the first staff.
        let mut score = two_staff_score_with_all_empty_second_system();
        score.engraving.style.hide_empty_staves = true;
        let engraver = Engraver::from_score(&score).unwrap();
        let staff_lines = (0..engraver.page_count())
            .flat_map(|page| engraver.page(page).items)
            .filter(|item| item.kind == ItemKind::StaffLine)
            .count();
        // System 1: both staves have notes (kept). System 2: all empty -> keep
        // only the first staff, not both.
        assert_eq!(staff_lines, 3 * 5);
    }

    /// Three-staff synthetic score: staves 0 and 2 sound throughout, staff 1
    /// has only a rest on the second system, and staff 0 carries three lyric
    /// verses there. The encoded break puts that system after the first one.
    fn three_staff_score_with_lyrics() -> Score {
        let mut score = Score::new();
        let part = score.add_part(Part::new("Choir", "Ch."));
        let upper = score.add_staff_with(part, Staff::new(part));
        let middle = score.add_staff(part);
        let lower = score.add_staff(part);
        for measure_index in 0..2 {
            let mut measure = Measure::new(
                measure_index,
                Fraction::new(measure_index as i64, 1),
                Fraction::new(1, 1),
            );
            for staff in [upper, middle, lower] {
                let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
                clef.set_element(
                    Track::new(staff, 0),
                    SegmentItem::Clef(Clef::new(ClefType::G)),
                );
                measure.add_segment(clef);
                let mut time = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
                time.set_element(
                    Track::new(staff, 0),
                    SegmentItem::TimeSig(TimeSig::new(4, 4)),
                );
                measure.add_segment(time);
            }
            for (position, staff) in [upper, middle, lower].into_iter().enumerate() {
                let mut cr = ChordRest::chord(Duration::whole());
                cr.kind = if position == 1 && measure_index == 1 {
                    ChordRestKind::Rest(Rest::default())
                } else {
                    let note = score.add_note(Note::new(67, 14));
                    let mut chord = Chord::default();
                    chord.notes.push(note);
                    ChordRestKind::Chord(chord)
                };
                if measure_index == 1 && staff == upper {
                    for (verse, text) in ["la", "le", "li"].into_iter().enumerate() {
                        cr.lyrics
                            .push(Lyrics::new(verse, LyricsSyllabic::Single, text));
                    }
                }
                let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
                segment.set_element(Track::new(staff, 0), SegmentItem::ChordRest(cr));
                measure.add_segment(segment);
            }
            if measure_index == 0 {
                measure.line_break = true;
            }
            score.add_measure(measure);
        }
        score
    }

    #[test]
    fn a_condensed_system_reserves_only_the_visible_staves_height() {
        // `systemlayout.cpp:2472-2483, 2583`: only `show()` staves enter
        // `visibleStaves`, and the system height is the last one's bottom.
        let score = three_staff_score_with_lyrics();
        let options = EngraveOptions {
            hide_empty_staves: true,
            ..EngraveOptions::default()
        };
        let plain = Engraver::from_score(&score).unwrap();
        let condensed = Engraver::from_score_with_options(&score, &options).unwrap();
        assert_eq!(plain.systems()[1].staff_offsets.len(), 3);
        assert_eq!(
            condensed.systems()[1].staff_offsets.len(),
            2,
            "the empty middle staff must not occupy an offset on system 2"
        );
        assert_eq!(
            condensed.systems()[1].height,
            condensed.systems()[1].staff_offsets[1] + STAFF_HEIGHT
        );
        assert!(
            condensed.systems()[1].height < plain.systems()[1].height,
            "a shorter system must not leave the hidden staff's height behind"
        );
    }

    #[test]
    fn lyrics_of_the_upper_staff_clear_the_next_visible_staff() {
        // `systemlayout.cpp:2554-2578`: `minDistance` is measured between two
        // *adjacent visible* staves. The hidden middle staff must not become a
        // neighbour of the lower staff, nor may its empty skyline be compared.
        let score = three_staff_score_with_lyrics();
        let options = EngraveOptions {
            hide_empty_staves: true,
            ..EngraveOptions::default()
        };
        let engraver = Engraver::from_score_with_options(&score, &options).unwrap();
        let page = engraver.page(0);
        let on_second_system = |item: &DisplayItem| item.source.system_index() == Some(1);
        let lyric_bottom = page
            .items
            .iter()
            .filter(|item| on_second_system(item) && item.kind == ItemKind::Lyrics)
            .filter_map(|item| item.bbox(&page))
            .map(|(_, _, _, y1)| y1)
            .max()
            .expect("lyrics on the upper staff of system 2");
        let lower_top = page
            .items
            .iter()
            .filter(|item| {
                on_second_system(item)
                    && item.kind == ItemKind::StaffLine
                    && item.source.staff() == Some(2)
            })
            .filter_map(|item| match item.geometry {
                crate::display::Geometry::Rect { y, .. } => Some(y),
                _ => None,
            })
            .min()
            .expect("the lower staff of system 2")
            + crate::style::STAFF_LINE_WIDTH / 2;
        assert!(
            lower_top > lyric_bottom,
            "the visible lower staff starts at {lower_top}, above lyric ink at {lyric_bottom}"
        );
    }

    #[test]
    fn transposition_reuses_the_model_tpc_helper() {
        let score = one_staff_score();
        let options = EngraveOptions {
            transpose_semitones: 2,
            ..EngraveOptions::default()
        };
        let plain = crate::atoms::compute(&score);
        let shifted = crate::atoms::compute_with_options(&score, &options);
        let lines = |atoms: &[Vec<MeasureAtom>]| {
            atoms[0][0]
                .events
                .iter()
                .filter_map(|event| event.chord.as_ref())
                .map(|chord| chord.notes[0].line)
                .collect::<Vec<_>>()
        };
        let plain_lines = lines(&plain);
        let shifted_lines = lines(&shifted);
        assert_eq!(plain_lines.len(), 4);
        // Two semitones are one diatonic step: G4 becomes A4, one line/space
        // higher (line indices grow downwards).
        for (before, after) in plain_lines.iter().zip(&shifted_lines) {
            assert_eq!(*after, before - 1);
        }
        // The written key follows the notes: G major up a whole tone is
        // A major (three sharps), not the two-sharp key of D major.
        assert!(shifted[0][0]
            .events
            .iter()
            .any(|event| matches!(event.kind, AtomKind::KeySig { fifths: 3, .. })));
        assert!(plain[0][0]
            .events
            .iter()
            .any(|event| matches!(event.kind, AtomKind::KeySig { fifths: 1, .. })));
    }

    #[test]
    fn key_signature_transposition_follows_the_note_spelling() {
        // The transposition keeps the enharmonic spelling that leaves the
        // simplest key signature, starting from the piece's first key. D major
        // (two sharps) down a semitone is D-flat major (five flats), not
        // C-sharp major (seven sharps); up a tritone it is A-flat major (four
        // flats). +4 is the 6/-6 tie: MuseScore prefers flats, so G-flat
        // major. The first key has no previous key to cancel, so it must never
        // carry naturals.
        for (semitones, expected) in [
            (-2, 0),
            (-1, -5),
            (1, -3),
            (2, 4),
            (-5, 3),
            (4, -6),
            (6, -4),
        ] {
            let score = one_staff_score_with(ClefType::G, Key::D);
            let options = EngraveOptions {
                transpose_semitones: semitones,
                ..EngraveOptions::default()
            };
            let atoms = crate::atoms::compute_with_options(&score, &options);
            let keys = atoms[0][0]
                .events
                .iter()
                .filter_map(|event| match event.kind {
                    AtomKind::KeySig {
                        fifths,
                        prev_fifths,
                        ..
                    } => Some((fifths, prev_fifths)),
                    _ => None,
                })
                .collect::<Vec<_>>();
            let drawn = keys.first().map_or(0, |&(fifths, _)| fifths);
            assert_eq!(drawn, expected, "{semitones} semitones: {keys:?}");
            assert!(
                keys.iter().all(|&(_, previous)| previous == 0),
                "{semitones} semitones cancels a fictitious key: {keys:?}"
            );
        }
    }

    #[test]
    fn transposition_keeps_only_the_accidentals_the_key_does_not_give() {
        use scoretk_core::model::tpc;
        // D major scale, spelled against its key: every degree is diatonic,
        // so a transposed render must print no accidental at all, whatever
        // the transposed key (D-flat, E-flat, G-flat major).
        let scale = [
            (62, tpc::D),
            (64, tpc::E),
            (66, tpc::F_SHARP),
            (67, tpc::G),
            (69, tpc::A),
            (71, tpc::B),
            (73, tpc::C_SHARP),
            (74, tpc::D),
        ];
        let accidentals = |score: &Score, semitones: i32| {
            let options = EngraveOptions {
                transpose_semitones: semitones,
                ..EngraveOptions::default()
            };
            let atoms = crate::atoms::compute_with_options(score, &options);
            let keys = atoms[0][0]
                .events
                .iter()
                .filter_map(|event| match event.kind {
                    AtomKind::KeySig { fifths, .. } => Some(fifths),
                    _ => None,
                })
                .collect::<Vec<_>>();
            let signs = atoms[0][0]
                .events
                .iter()
                .filter_map(|event| event.chord.as_ref())
                .flat_map(|chord| chord.notes.iter())
                .filter_map(|note| note.accidental)
                .collect::<Vec<_>>();
            (keys, signs)
        };
        for (semitones, expected_key) in [(-1, -5), (1, -3), (4, -6)] {
            let score = score_with_notes(Key::D, &scale);
            let (keys, signs) = accidentals(&score, semitones);
            assert_eq!(keys.first().copied(), Some(expected_key), "{semitones}");
            assert!(
                signs.is_empty(),
                "{semitones} semitones draws redundant accidentals: {signs:?}"
            );
        }
        // A real alteration is still printed, once per measure and degree:
        // G-sharp in D major becomes G natural against G-flat major.
        let score = score_with_notes(
            Key::D,
            &[(69, tpc::A), (68, tpc::G_SHARP), (68, tpc::G_SHARP)],
        );
        let (_, signs) = accidentals(&score, -1);
        assert_eq!(signs, ["accidentalNatural"]);
    }

    /// A dense measure (eighth notes filling the bar) must leave at least
    /// `noteBarDistance` between the rightmost note and the end bar line,
    /// even with several voices and flags/dots on the last chord.
    /// // Port of `paddingtable.cpp` (`(Note, BarLine) -> barNoteDistance`)
    /// and `horizontalspacing.cpp:1148-1152`.
    #[test]
    fn end_of_measure_note_clears_the_barline() {
        use scoretk_core::model::{
            Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Key, KeySig, Measure, Note,
            Segment, SegmentItem, SegmentType, Staff, TimeSig, Track,
        };
        let mut score = Score::new();
        let part = score.add_part(Part::new("Piano", "Pno."));
        let staff = score.add_staff_with(part, Staff::new(part));
        let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 1));
        let mut seg = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
        seg.set_element(
            Track::from_raw(0),
            SegmentItem::Clef(Clef::new(ClefType::G)),
        );
        measure.add_segment(seg);
        let mut seg = Segment::new(SegmentType::KeySig, Fraction::ZERO, 1);
        seg.set_element(Track::from_raw(0), SegmentItem::KeySig(KeySig::new(Key::C)));
        measure.add_segment(seg);
        let mut seg = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
        seg.set_element(Track::from_raw(0), SegmentItem::TimeSig(TimeSig::new(4, 4)));
        measure.add_segment(seg);
        for i in 0..8usize {
            let voice = (i % 2) as u8;
            let track = Track::new(staff, voice);
            let note = score.add_note(Note::new((60 + (i % 7)) as u8, 14));
            let mut cr = ChordRest::chord(Duration::eighth());
            let mut chord = Chord::default();
            chord.notes.push(note);
            // Add an augmentation dot on the last chord of the measure.
            if i == 7 {
                cr.duration.dots = 1;
            }
            cr.kind = ChordRestKind::Chord(chord);
            let mut seg = Segment::new(SegmentType::ChordRest, Fraction::new(i as i64, 8), 1);
            seg.set_element(track, SegmentItem::ChordRest(cr));
            measure.add_segment(seg);
        }
        score.add_measure(measure);
        let engraver = Engraver::from_score(&score).unwrap();
        let page = engraver.page(0);
        let bar_x = page
            .items
            .iter()
            .filter(|item| item.kind == ItemKind::BarLine)
            .map(|item| item.origin().0)
            .min()
            .expect("a bar line")
            + crate::style::THIN_BARLINE_WIDTH / 2;
        let rightmost = page
            .items
            .iter()
            .filter(|item| {
                matches!(
                    item.kind,
                    ItemKind::Notehead
                        | ItemKind::Stem
                        | ItemKind::Flag
                        | ItemKind::Dot
                        | ItemKind::Accidental
                )
            })
            .filter_map(|item| item.bbox(&page))
            .map(|bbox| bbox.0.max(bbox.2))
            .max()
            .expect("note ink");
        let gap = bar_x - rightmost;
        assert!(
            gap >= 1536,
            "note to bar line gap {gap} < noteBarDistance 1536"
        );
    }

    /// Two automatically beamed eighths at the end of a measure must not
    /// reserve a traditional flag's width: they draw a beam slab, not flags.
    #[test]
    fn beamed_eighths_do_not_widen_the_last_segment() {
        use scoretk_core::model::{
            Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Measure, Note, Segment,
            SegmentItem, SegmentType, Staff, TimeSig, Track,
        };
        let mut score = Score::new();
        let part = score.add_part(Part::new("Piano", "Pno."));
        let _staff = score.add_staff_with(part, Staff::new(part));
        let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 1));
        let mut seg = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
        seg.set_element(
            Track::from_raw(0),
            SegmentItem::Clef(Clef::new(ClefType::G)),
        );
        measure.add_segment(seg);
        let mut seg = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
        seg.set_element(Track::from_raw(0), SegmentItem::TimeSig(TimeSig::new(4, 4)));
        measure.add_segment(seg);
        for i in 6..8usize {
            let note = score.add_note(Note::new(60, 14));
            let mut cr = ChordRest::chord(Duration::eighth());
            let mut chord = Chord::default();
            chord.notes.push(note);
            cr.kind = ChordRestKind::Chord(chord);
            let mut seg = Segment::new(SegmentType::ChordRest, Fraction::new(i as i64, 8), 1);
            seg.set_element(Track::from_raw(0), SegmentItem::ChordRest(cr));
            measure.add_segment(seg);
        }
        score.add_measure(measure);
        let engraver = Engraver::from_score(&score).unwrap();
        let page = engraver.page(0);
        let bar_x = page
            .items
            .iter()
            .filter(|item| item.kind == ItemKind::BarLine)
            .map(|item| item.origin().0)
            .min()
            .expect("a bar line")
            + crate::style::THIN_BARLINE_WIDTH / 2;
        let rightmost = page
            .items
            .iter()
            .filter(|item| {
                matches!(
                    item.kind,
                    ItemKind::Notehead
                        | ItemKind::Stem
                        | ItemKind::Flag
                        | ItemKind::Dot
                        | ItemKind::Accidental
                )
            })
            .filter_map(|item| item.bbox(&page))
            .map(|bbox| bbox.0.max(bbox.2))
            .max()
            .expect("note ink");
        assert!(
            bar_x - rightmost >= 1280,
            "gap {} < 1280",
            bar_x - rightmost
        );
    }

    /// A lone eighth note on voice 0 at the end of a measure must still reserve
    /// its flag width even when voice 1 carries a beamed group elsewhere:
    /// grouping is per voice, not per staff.
    #[test]
    fn isolated_voice_keeps_its_flag_width() {
        use scoretk_core::model::{
            Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Measure, Note, Segment,
            SegmentItem, SegmentType, Staff, TimeSig, Track,
        };
        let mut score = Score::new();
        let part = score.add_part(Part::new("Piano", "Pno."));
        let staff = score.add_staff_with(part, Staff::new(part));
        let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 1));
        let mut seg = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
        seg.set_element(
            Track::from_raw(0),
            SegmentItem::Clef(Clef::new(ClefType::G)),
        );
        measure.add_segment(seg);
        let mut seg = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
        seg.set_element(Track::from_raw(0), SegmentItem::TimeSig(TimeSig::new(4, 4)));
        measure.add_segment(seg);
        // Voice 1: four beamed eighths at the start of the measure.
        for i in 0..4usize {
            let note = score.add_note(Note::new(60, 14));
            let mut cr = ChordRest::chord(Duration::eighth());
            let mut chord = Chord::default();
            chord.notes.push(note);
            cr.kind = ChordRestKind::Chord(chord);
            let mut seg = Segment::new(SegmentType::ChordRest, Fraction::new(i as i64, 8), 1);
            seg.set_element(Track::new(staff, 1), SegmentItem::ChordRest(cr));
            measure.add_segment(seg);
        }
        // Voice 0: a single eighth at the end of the measure (isolated).
        let note = score.add_note(Note::new(62, 14));
        let mut cr = ChordRest::chord(Duration::eighth());
        let mut chord = Chord::default();
        chord.notes.push(note);
        cr.kind = ChordRestKind::Chord(chord);
        let mut seg = Segment::new(SegmentType::ChordRest, Fraction::new(7, 8), 1);
        seg.set_element(Track::new(staff, 0), SegmentItem::ChordRest(cr));
        measure.add_segment(seg);
        score.add_measure(measure);
        let engraver = Engraver::from_score(&score).unwrap();
        let page = engraver.page(0);
        let bar_x = page
            .items
            .iter()
            .filter(|item| item.kind == ItemKind::BarLine)
            .map(|item| item.origin().0)
            .min()
            .expect("a bar line")
            + crate::style::THIN_BARLINE_WIDTH / 2;
        let rightmost = page
            .items
            .iter()
            .filter(|item| {
                matches!(
                    item.kind,
                    ItemKind::Notehead
                        | ItemKind::Stem
                        | ItemKind::Flag
                        | ItemKind::Dot
                        | ItemKind::Accidental
                )
            })
            .filter_map(|item| item.bbox(&page))
            .map(|bbox| bbox.0.max(bbox.2))
            .max()
            .expect("note ink");
        assert!(
            bar_x - rightmost >= 1280,
            "gap {} < 1280",
            bar_x - rightmost
        );
    }

    /// One 4/4 measure: at tick 0, one eighth chord per `(voice, pitch, stem
    /// direction)`, then eighth rests filling the bar in voice 0.
    fn eighth_then_rest_score(chords: &[(u8, u8, scoretk_core::model::StemDirection)]) -> Score {
        let mut score = Score::new();
        let part = score.add_part(Part::new("Piano", "Pno."));
        let staff = score.add_staff_with(part, Staff::new(part));
        let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 1));
        let mut seg = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
        seg.set_element(
            Track::from_raw(0),
            SegmentItem::Clef(Clef::new(ClefType::G)),
        );
        measure.add_segment(seg);
        let mut seg = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
        seg.set_element(Track::from_raw(0), SegmentItem::TimeSig(TimeSig::new(4, 4)));
        measure.add_segment(seg);
        let mut seg = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
        for &(voice, pitch, direction) in chords {
            let note = score.add_note(Note::new(pitch, 14));
            let mut cr = ChordRest::chord(Duration::eighth());
            let mut chord = Chord::default();
            chord.notes.push(note);
            chord.engraving.stem = direction;
            cr.kind = ChordRestKind::Chord(chord);
            seg.set_element(Track::new(staff, voice), SegmentItem::ChordRest(cr));
        }
        measure.add_segment(seg);
        // Eighth rests fill the bar so the next segment is not the last one
        // (the last segment also reserves `barNoteDistance`).
        for i in 1..8usize {
            let mut seg = Segment::new(SegmentType::ChordRest, Fraction::new(i as i64, 8), 1);
            seg.set_element(
                Track::new(staff, 0),
                SegmentItem::ChordRest(ChordRest::rest(Duration::eighth())),
            );
            measure.add_segment(seg);
        }
        score.add_measure(measure);
        score
    }

    /// Horizontal gap between the rightmost flag and the first rest.
    fn flag_to_rest_gap(score: &Score) -> i32 {
        let engraver = Engraver::from_score(score).unwrap();
        let page = engraver.page(0);
        let flag_right = page
            .items
            .iter()
            .filter(|item| item.kind == ItemKind::Flag)
            .filter_map(|item| item.bbox(&page))
            .map(|bbox| bbox.2)
            .max()
            .expect("a flag");
        let rest_left = page
            .items
            .iter()
            .filter(|item| item.kind == ItemKind::Rest)
            .filter_map(|item| item.bbox(&page))
            .map(|bbox| bbox.0)
            .min()
            .expect("a rest");
        rest_left - flag_right
    }

    /// The flag of an isolated up-stem eighth is part of the chord's right
    /// shape: the next segment (a rest here) must start after it plus
    /// `minNoteDistance`, not exactly at its ink edge.
    /// // Port of `horizontalspacing.cpp` (`shape.right()` + `minNoteDistance`);
    /// LilyPond keeps the flag in the note's box (`lily/separation-item.cc`).
    #[test]
    fn up_stem_flag_clears_the_following_rest() {
        let score = eighth_then_rest_score(&[(0, 60, scoretk_core::model::StemDirection::Up)]);
        let gap = flag_to_rest_gap(&score);
        assert!(gap >= SP / 4, "flag to rest gap {gap} < {}", SP / 4);
    }

    /// The flag width is reserved for the chord that carries it: with a
    /// down-stem voice first, the up-stem voice's flag must still clear the
    /// next segment (a segment-wide stem direction would miss it).
    #[test]
    fn up_stem_flag_clears_the_rest_after_a_down_stem_voice() {
        let score = eighth_then_rest_score(&[
            (0, 60, scoretk_core::model::StemDirection::Down),
            (1, 67, scoretk_core::model::StemDirection::Up),
        ]);
        let gap = flag_to_rest_gap(&score);
        assert!(gap >= SP / 4, "flag to rest gap {gap} < {}", SP / 4);
    }

    /// One 4/4 measure: in voice 0, two up-stem eighths starting mid-beat,
    /// then an up-stem eighth at a `Begin` position, then eighth rests. With
    /// `unison`, a down-stem quarter of voice 1 shares the last eighth's head.
    /// The first two eighths are `Mid` and share a beam; the `Begin` one,
    /// followed by a rest, stays a lone chord that draws its flag. The raw
    /// `Auto` modes used to merge all three into one beamed run, hiding that
    /// flag from the reserve.
    fn eighth_run_then_rest_score(unison: bool) -> Score {
        use scoretk_core::model::StemDirection;
        let mut score = Score::new();
        let part = score.add_part(Part::new("Piano", "Pno."));
        let staff = score.add_staff_with(part, Staff::new(part));
        let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 1));
        let mut seg = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
        seg.set_element(
            Track::from_raw(0),
            SegmentItem::Clef(Clef::new(ClefType::G)),
        );
        measure.add_segment(seg);
        let mut seg = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
        seg.set_element(Track::from_raw(0), SegmentItem::TimeSig(TimeSig::new(4, 4)));
        measure.add_segment(seg);
        // Voice 0: three eighths from 2/8, the last in unison with voice 1's
        // quarter; the first two are `Mid`, the last opens a half-measure
        // group (`Begin`).
        for i in 2..5usize {
            let note = score.add_note(Note::new(60, 14));
            let mut cr = ChordRest::chord(Duration::eighth());
            let mut chord = Chord::default();
            chord.notes.push(note);
            chord.engraving.stem = StemDirection::Up;
            cr.kind = ChordRestKind::Chord(chord);
            let mut seg = Segment::new(SegmentType::ChordRest, Fraction::new(i as i64, 8), 1);
            seg.set_element(Track::new(staff, 0), SegmentItem::ChordRest(cr));
            if unison && i == 4 {
                // Voice 1: a quarter on the same pitch, in the same segment.
                let note = score.add_note(Note::new(60, 14));
                let mut cr = ChordRest::chord(Duration::quarter());
                let mut chord = Chord::default();
                chord.notes.push(note);
                chord.engraving.stem = StemDirection::Down;
                cr.kind = ChordRestKind::Chord(chord);
                seg.set_element(Track::new(staff, 1), SegmentItem::ChordRest(cr));
            }
            measure.add_segment(seg);
        }
        // Voice 0: rests fill the bar after the unison.
        for i in 5..8usize {
            let mut seg = Segment::new(SegmentType::ChordRest, Fraction::new(i as i64, 8), 1);
            seg.set_element(
                Track::new(staff, 0),
                SegmentItem::ChordRest(ChordRest::rest(Duration::eighth())),
            );
            measure.add_segment(seg);
        }
        score.add_measure(measure);
        score
    }

    /// An eighth carrying a flag after other eighths still reserves that flag
    /// before the following rest. `beamed_flags` used to see the model's raw
    /// `Auto` modes and called the whole run beamed, while the page resolves
    /// the modes (`Begin`/`Mid`) and drew a flag on the shared unison head:
    /// the rest then overlapped it.
    #[test]
    fn unison_eighth_flag_clears_the_rest_after_an_unbeamed_run() {
        let score = eighth_run_then_rest_score(true);
        let engraver = Engraver::from_score(&score).unwrap();
        let page = engraver.page(0);
        // Shared unison: the down-stem quarter's head coincides with the
        // up-stem one, but it is still drawn (and carries its own id).
        assert_eq!(page.count(ItemKind::Notehead), 4);
        // Only the lone `Begin` eighth carries a flag.
        assert_eq!(page.count(ItemKind::Flag), 1);
        let gap = flag_to_rest_gap(&score);
        assert!(gap >= SP / 4, "flag to rest gap {gap} < {}", SP / 4);
    }

    /// Same reserve without the shared head: the grouping, not the unison,
    /// decides whether a flag is drawn before the rest.
    #[test]
    fn eighth_flag_clears_the_rest_after_an_unbeamed_run() {
        let score = eighth_run_then_rest_score(false);
        let engraver = Engraver::from_score(&score).unwrap();
        assert_eq!(engraver.page(0).count(ItemKind::Flag), 1);
        let gap = flag_to_rest_gap(&score);
        assert!(gap >= SP / 4, "flag to rest gap {gap} < {}", SP / 4);
    }

    #[test]
    fn engraves_a_one_staff_score() {
        let score = one_staff_score();
        let engraver = Engraver::new(&score, PageSpec::default()).unwrap();
        assert_eq!(engraver.atoms(0).len(), 1);
        let page = engraver.page(0);
        assert_eq!(page.count(ItemKind::Notehead), 4);
        assert_eq!(page.count(ItemKind::Stem), 4);
        assert_eq!(page.count(ItemKind::Clef), 1);
        assert_eq!(page.count(ItemKind::Accidental), 1);
        assert!(page.count(ItemKind::TimeSig) >= 2);
    }

    #[test]
    fn a_system_after_a_section_break_uses_long_instrument_names() {
        // `collectSystem` (`systemlayout.cpp:109-133`): a system after a
        // section break has `firstSystem()` true and takes the long names
        // (`longNames = firstSystem() ? startWithLongNames() : ...`), like
        // the first system of the score.
        let mut score = Score::new();
        let first_part = score.add_part(Part::new("Soprano", "S."));
        let first_staff = score.add_staff_with(first_part, Staff::new(first_part));
        let second_part = score.add_part(Part::new("Basso", "B."));
        let second_staff = score.add_staff_with(second_part, Staff::new(second_part));
        for measure_index in 0..2 {
            let mut measure = Measure::new(
                measure_index,
                Fraction::new(measure_index as i64, 1),
                Fraction::new(1, 1),
            );
            for staff in [first_staff, second_staff] {
                let track = Track::new(staff, 0);
                let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
                clef.set_element(track, SegmentItem::Clef(Clef::new(ClefType::G)));
                measure.add_segment(clef);
                let note = score.add_note(Note::new(67, 14));
                let mut chord = Chord::default();
                chord.notes.push(note);
                let mut rest = ChordRest::chord(Duration::whole());
                rest.kind = ChordRestKind::Chord(chord);
                let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
                segment.set_element(track, SegmentItem::ChordRest(rest));
                measure.add_segment(segment);
            }
            measure.section_break_before = measure_index == 1;
            score.add_measure(measure);
        }
        let engraver = Engraver::from_score(&score).unwrap();
        assert_eq!(engraver.systems().len(), 2);
        assert!(engraver.systems()[0].first_system);
        assert!(engraver.systems()[1].first_system);
        let page = engraver.page(0);
        let name_glyphs = |system: usize| {
            page.items
                .iter()
                .filter(|item| {
                    item.kind == ItemKind::InstrumentName
                        && item.source.system_index() == Some(system)
                })
                .filter_map(|item| match item.geometry {
                    Geometry::Text { codepoint, .. } => Some(codepoint),
                    _ => None,
                })
                .count()
        };
        let long_glyphs = "Soprano".len() + "Basso".len();
        let short_glyphs = "S.".len() + "B.".len();
        assert_ne!(long_glyphs, short_glyphs);
        assert_eq!(name_glyphs(0), long_glyphs);
        assert_eq!(
            name_glyphs(1),
            long_glyphs,
            "the system opening the second section takes long names"
        );
    }

    #[test]
    fn title_frame_shifts_the_first_system_and_draws_text() {
        let mut score = one_staff_score();
        let mut credit = Credit::new(RichText::new("A title"), CreditStyle::Title);
        credit.vbox_height = 10.0;
        score.engraving.credits.push(credit);
        let engraver = Engraver::from_score(&score).unwrap();
        assert_eq!(
            engraver.systems()[0].y,
            engraver.spec().margin_top + engraver.spec().title_frame_height
        );
        assert!(engraver.spec().title_frame_height >= 17 * SP);
        let page = engraver.page(0);
        assert!(page.count(ItemKind::Text) > 0);
    }

    #[test]
    fn page_does_not_recompute_atoms() {
        let score = one_staff_score();
        let engraver = Engraver::new(&score, PageSpec::default()).unwrap();
        let atoms_before = engraver.atoms(0).to_vec();
        let first = engraver.page(0);
        let second = engraver.page(0);
        assert_eq!(first, second);
        assert_eq!(engraver.atoms(0), atoms_before.as_slice());
    }

    #[test]
    fn rejects_an_empty_score_and_engraves_multiple_staves() {
        assert_eq!(
            Engraver::new(&Score::new(), PageSpec::default()).unwrap_err(),
            EngraveError::NoStaff
        );
        let mut score = one_staff_score();
        let part = score.parts[0].id;
        score.add_staff(part);
        let engraver = Engraver::new(&score, PageSpec::default()).unwrap();
        assert_eq!(engraver.atoms(0).len(), 1);
        assert_eq!(engraver.staffs().len(), 2);
        let page = engraver.page(0);
        assert_eq!(page.count(ItemKind::StaffLine), 10);
    }

    #[test]
    fn two_staves_keep_their_own_clef_and_share_segment_x() {
        let mut score = one_staff_score();
        let second_part = score.add_part(Part::new("Bass", "B."));
        let second_staff = score.add_staff(second_part);
        let track = Track::new(second_staff, 0);
        for segment in &mut score.measures[0].segments {
            let copy = segment
                .iter_elements()
                .find(|(source, _)| source.voice() == 0)
                .map(|(_, item)| item.clone());
            if let Some(SegmentItem::ChordRest(_)) = &copy {
                segment.set_element(track, copy.unwrap());
            }
        }
        // A bass clef on the second staff: its written notes must sit on a
        // different part of the staff than the treble notes of the first.
        score.measures[0].segments[0].set_element(track, SegmentItem::Clef(Clef::new(ClefType::F)));
        let engraver = Engraver::from_score(&score).unwrap();
        assert_eq!(engraver.staffs().len(), 2);
        assert_eq!(engraver.atoms(0).len(), 1);
        assert_eq!(engraver.atoms(1).len(), 1);
        let page = engraver.page(0);
        assert_eq!(page.count(ItemKind::Notehead), 8);
        assert_eq!(page.count(ItemKind::StaffLine), 10);
        let heads: Vec<(i32, i32)> = page
            .items
            .iter()
            .filter(|item| item.kind == ItemKind::Notehead)
            .map(|item| item.origin())
            .collect();
        // Four notes on each staff, aligned on the same segment x.
        assert_eq!(heads.len(), 8);
        for (treble, bass) in heads[..4].iter().zip(&heads[4..]) {
            assert_eq!(treble.0, bass.0);
        }
    }

    #[test]
    fn first_measure_clef_sets_the_head_vertical_origin() {
        // A clef on the first tick is the staff's clef, even when the
        // part's `default_clef` is still G (a 3.x piano's left hand).
        let mut score = one_staff_score();
        score.measures[0].segments[0].set_element(
            Track::from_raw(0),
            SegmentItem::Clef(Clef::new(ClefType::F)),
        );
        let clef_name = |page: &crate::display::DisplayList| {
            let glyph = page
                .items
                .iter()
                .find_map(|item| match item.geometry {
                    crate::display::Geometry::Glyph { glyph, .. }
                        if item.kind == ItemKind::Clef =>
                    {
                        Some(glyph)
                    }
                    _ => None,
                })
                .expect("a clef");
            scoretk_smufl::GLYPHS[usize::from(glyph)].name
        };
        let first_head_y = |page: &crate::display::DisplayList| {
            page.items
                .iter()
                .find(|item| item.kind == ItemKind::Notehead)
                .map(|item| item.origin().1)
                .expect("a notehead")
        };
        let treble = Engraver::new(&one_staff_score(), PageSpec::default())
            .unwrap()
            .page(0);
        let bass = Engraver::new(&score, PageSpec::default()).unwrap().page(0);
        assert_eq!(clef_name(&treble), "gClef");
        assert_eq!(clef_name(&bass), "fClef");
        // The same written G sits on the treble staff's middle line but
        // three ledger lines above the bass staff.
        assert!(first_head_y(&bass) < first_head_y(&treble));
    }

    fn score_with_one_measure_per_system(pages: usize) -> Score {
        let mut score = one_staff_score();
        let first = score.measures[0].clone();
        score.measures[0].line_break = true;
        for index in 1..pages {
            let mut measure = first.clone();
            measure.number = index;
            measure.line_break = true;
            score.add_measure(measure);
        }
        score
    }

    /// After normal pagination, an overlap repeats the last system of page 0
    /// at the top of page 1; with 0 the layout is byte for byte unchanged.
    #[test]
    fn overlap_repeats_a_system_and_zero_keeps_the_plain_layout() {
        let score = score_with_one_measure_per_system(40);
        let plain = Engraver::from_score(&score).unwrap();
        let zero = Engraver::from_score_with_options(
            &score,
            &EngraveOptions {
                overlap: 0,
                ..EngraveOptions::default()
            },
        )
        .unwrap();
        assert!(plain.page_count() > 1);
        assert_eq!(zero.page_count(), plain.page_count());
        for page in 0..plain.page_count() {
            assert_eq!(zero.page(page), plain.page(page));
        }

        let overlapped = Engraver::from_score_with_options(
            &score,
            &EngraveOptions {
                overlap: 1,
                ..EngraveOptions::default()
            },
        )
        .unwrap();
        assert_eq!(
            overlapped.page(0),
            plain.page(0),
            "the title frame and the first page stay unchanged"
        );
        assert!(overlapped.page_count() >= plain.page_count());
        // The measure range that ended page 0 is redrawn at the head of
        // page 1; it is absent from the plain page 1.
        let last_on_first = plain
            .systems()
            .iter()
            .rfind(|system| system.page == 0)
            .expect("a system on page 0");
        let repeated = last_on_first.first;
        let first_measure = |page: &layout_data::PageLayout| {
            page.measures.iter().map(|measure| measure.ordinal).min()
        };
        assert_eq!(first_measure(&overlapped.page_layout(1)), Some(repeated));
        assert!(!plain
            .page_layout(1)
            .measures
            .iter()
            .any(|measure| measure.ordinal == repeated));
    }

    #[test]
    fn different_rhythms_share_segment_and_barline_x() {
        // A Segment is shared by all staves of a system: one x per segment,
        // its width the maximum over the staves (`horizontalspacing.cpp:
        // 47-89`, `:262-327`). Give the second staff two half notes where the
        // first one has four quarters; their segment x and bar line x must
        // still agree.
        let mut score = one_staff_score();
        let second_part = score.add_part(Part::new("Bass", "B."));
        let second_staff = score.add_staff(second_part);
        let track = Track::new(second_staff, 0);
        for (segment_index, pitch) in [(3, 67), (5, 67)] {
            let note = score.add_note(Note::new(pitch, 14));
            let mut chord = Chord::default();
            chord.notes.push(note);
            let mut rest = ChordRest::chord(Duration::half());
            rest.kind = scoretk_core::model::ChordRestKind::Chord(chord);
            score.measures[0].segments[segment_index]
                .set_element(track, SegmentItem::ChordRest(rest));
        }
        let engraver = Engraver::from_score(&score).unwrap();
        assert_eq!(engraver.staffs().len(), 2);
        let page = engraver.page(0);
        let bar_x: Vec<(i32, i32)> = page
            .items
            .iter()
            .filter(|item| item.kind == ItemKind::BarLine)
            .map(|item| item.origin())
            .collect();
        assert!(bar_x.len() >= 2, "each staff must end with a bar line");
        // The system now begins with one continuous bar line
        // (`createSystemBeginBarLine`, `measurelayout.cpp:2843-2884`), left of
        // every other bar line; this test compares the final ones.
        let start_x = bar_x.iter().map(|bar| bar.0).min().unwrap();
        assert_eq!(
            bar_x.iter().filter(|bar| bar.0 == start_x).count(),
            1,
            "one continuous start bar line: {bar_x:?}"
        );
        // A final bar line draws a thin stroke and a thick one one
        // `barlineSeparation` apart; both staves draw both at the same x.
        let mut xs: Vec<i32> = bar_x
            .iter()
            .filter(|bar| bar.0 != start_x)
            .map(|bar| bar.0)
            .collect();
        xs.sort_unstable();
        assert_eq!(xs.len(), 4, "two strokes on each of two staves: {bar_x:?}");
        assert_eq!(xs[0], xs[1], "thin strokes must share x: {bar_x:?}");
        assert_eq!(xs[2], xs[3], "thick strokes must share x: {bar_x:?}");
        let heads: Vec<(i32, i32)> = page
            .items
            .iter()
            .filter(|item| item.kind == ItemKind::Notehead)
            .map(|item| item.origin())
            .collect();
        assert_eq!(heads.len(), 6); // four quarters, two halves
        let bass_y = heads.iter().map(|head| head.1).max().unwrap();
        let bass: Vec<i32> = heads
            .iter()
            .filter(|head| head.1 == bass_y)
            .map(|head| head.0)
            .collect();
        let treble: Vec<i32> = heads
            .iter()
            .filter(|head| head.1 != bass_y)
            .map(|head| head.0)
            .collect();
        assert_eq!(bass.len(), 2, "heads={heads:?}");
        assert_eq!(treble.len(), 4);
        assert_eq!(bass[0], treble[0], "tick 0 must share its x");
        assert_eq!(bass[1], treble[2], "tick 1/2 must share its x");
    }
}
