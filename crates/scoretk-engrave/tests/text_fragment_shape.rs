// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// This file is original: tests of the text-fragment shape measured by
// autoplace.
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

//! `TextLayout::layoutTextBlock` (`textlayout.cpp:300-373`) gives a text one
//! rectangle per `TextFragment`. `computeTextHighResShape` (`:139-172`), one
//! box per character, is for lyrics only.

use scoretk_engrave::display::{DisplayItem, DisplayList, Geometry, ItemKind};
use scoretk_engrave::identity::SourceRef;
use scoretk_engrave::text_shape::boxes;

const EM: i32 = 2048;

fn text(kind: ItemKind, character: char) -> DisplayItem {
    DisplayItem::text_styled(kind, character as u16, 0, 0, EM, false, false)
}

/// A fragment of a text: only its first glyph starts it.
fn fragment(kind: ItemKind, text_run: &str, x0: i32, advance: i32) -> Vec<DisplayItem> {
    text_run
        .chars()
        .enumerate()
        .map(|(index, character)| {
            let mut item = text(kind, character);
            if let Geometry::Text { ref mut x, .. } = item.geometry {
                *x = x0 + index as i32 * advance;
            }
            item.text_fragment_start = index == 0;
            item
        })
        .collect()
}

#[test]
fn a_descender_far_inside_a_fragment_lowers_the_whole_frame() {
    // "a" has no descender, "p" far to its right has one. The fragment frame
    // spans from the left of "a" to the right of the next glyph and its
    // bottom is "p"'s descender, so an obstacle under "a" alone sees the
    // descender too (`Autoplace::autoplaceSegmentElement`, autoplace.cpp:101-
    // 119).
    let list = DisplayList::new(0);
    let mut a = fragment(ItemKind::StaffText, "a", 0, 900).remove(0);
    let mut p = fragment(ItemKind::StaffText, "p", 4000, 900).remove(0);
    p.text_fragment_start = false;
    a.text_fragment_start = true;
    let a_box = a.bbox(&list).unwrap();
    let p_box = p.bbox(&list).unwrap();
    let frames = boxes(&[a, p], &list);
    assert_eq!(frames.len(), 1);
    assert_eq!(
        frames[0],
        (
            a_box.0.min(p_box.0),
            a_box.1.min(p_box.1),
            a_box.2.max(p_box.2),
            a_box.3.max(p_box.3)
        )
    );
    assert_eq!(frames[0].3, p_box.3);
    assert!(
        frames[0].3 > a_box.3,
        "the descender lowers the frame bottom"
    );
}

#[test]
fn two_distinct_texts_are_never_reunited() {
    // Two separate texts drawn one after the other on the same baseline: both
    // first glyphs carry the fragment start flag, so they stay two frames.
    let list = DisplayList::new(0);
    let mut first = text(ItemKind::StaffText, 'a');
    let mut second = text(ItemKind::StaffText, 'p');
    if let Geometry::Text { ref mut x, .. } = first.geometry {
        *x = 0;
    }
    if let Geometry::Text { ref mut x, .. } = second.geometry {
        *x = 2000;
    }
    first.text_fragment_start = true;
    second.text_fragment_start = true;
    let frames = boxes(&[first, second], &list);
    assert_eq!(frames.len(), 2);
    let b1 = first.bbox(&list).unwrap();
    let b2 = second.bbox(&list).unwrap();
    assert_ne!(b1, b2);
    assert_eq!(frames[0], b1);
    assert_eq!(frames[1], b2);
}

#[test]
fn a_bold_run_in_the_middle_makes_three_frames() {
    let list = DisplayList::new(0);
    let mut items = fragment(ItemKind::StaffText, "aa", 0, 900);
    for item in &mut items {
        if let Geometry::Text { bold, .. } = &mut item.geometry {
            *bold = false;
        }
    }
    let mut bold = fragment(ItemKind::StaffText, "bb", 4000, 900);
    for item in &mut bold {
        if let Geometry::Text { bold, .. } = &mut item.geometry {
            *bold = true;
        }
    }
    let tail = fragment(ItemKind::StaffText, "cc", 8000, 900);
    items.extend(bold);
    items.extend(tail);
    let frames = boxes(&items, &list);
    assert_eq!(frames.len(), 3, "one frame per TextFragment");
    assert!(frames[0].0 < frames[1].0 && frames[1].0 < frames[2].0);
    assert!(frames[0].2 <= frames[1].0 && frames[1].2 <= frames[2].0);
}

#[test]
fn lyrics_keep_one_frame_per_character() {
    // `computeTextHighResShape` (textlayout.cpp:139-172) is used for lyrics
    // (`lyricslayout.cpp:665,716,732`), so a lyric syllable stays per-letter.
    let list = DisplayList::new(0);
    let mut items = fragment(ItemKind::Lyrics, "abc", 0, 900);
    items[1].text_fragment_start = false;
    items[2].text_fragment_start = false;
    let frames = boxes(&items, &list);
    assert_eq!(frames.len(), 3);
    for (frame, item) in frames.iter().zip(&items) {
        assert_eq!(*frame, item.bbox(&list).unwrap());
    }
}

#[test]
fn a_metronome_symbol_is_a_frame_of_its_own() {
    // A tempo text is a text fragment, then a music-symbol fragment and
    // another text fragment; the symbol item stays its own frame.
    let list = DisplayList::new(0);
    let mut items = Vec::new();
    let mut before = text(ItemKind::Tempo, 'A');
    before.text_fragment_start = true;
    if let Geometry::Text { ref mut x, .. } = before.geometry {
        *x = 0;
    }
    items.push(before);
    let symbol = DisplayItem::glyph(
        ItemKind::Tempo,
        scoretk_smufl::text_symbol_index("metNoteQuarterUp").expect("metronome glyph"),
        1000,
        0,
    );
    let symbol_box = symbol.bbox(&list).unwrap();
    items.push(symbol);
    let mut after = text(ItemKind::Tempo, 'B');
    after.text_fragment_start = true;
    if let Geometry::Text { ref mut x, .. } = after.geometry {
        *x = 2000;
    }
    items.push(after);
    let frames = boxes(&items, &list);
    assert_eq!(frames.len(), 3);
    assert_eq!(frames[1], symbol_box);
    assert_eq!(frames[0], before.bbox(&list).unwrap());
    assert_eq!(frames[2], after.bbox(&list).unwrap());
}

#[test]
fn the_fragment_flag_does_not_grow_display_item() {
    // The new bool fits in the existing padding, next to `skyline_ignored`.
    #[allow(dead_code)]
    struct Previous {
        kind: ItemKind,
        geometry: Geometry,
        source: SourceRef,
        skyline_ignored: bool,
    }
    assert_eq!(
        core::mem::size_of::<DisplayItem>(),
        core::mem::size_of::<Previous>()
    );
}
