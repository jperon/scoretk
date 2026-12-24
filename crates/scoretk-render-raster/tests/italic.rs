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

//! Italic text is rasterised with the Edwin italic face, not the upright one.

use scoretk_engrave::display::{DisplayItem, DisplayList, ItemKind};
use scoretk_render_raster::display::draw_display_list;
use scoretk_render_raster::{Gray8, Point};

fn render(italic: bool) -> Vec<u8> {
    let mut list = DisplayList::new(0);
    list.push(DisplayItem::text_styled(
        ItemKind::Text,
        u16::from(b'a'),
        1024,
        5 * 1024,
        4 * 1024,
        false,
        italic,
    ));
    let mut pixels = vec![255u8; 200 * 200];
    let mut buf = Gray8::new(&mut pixels, 200, 200).unwrap();
    draw_display_list(&list, &mut buf, Point::new(0, 0), 28);
    pixels
}

#[test]
fn italic_and_upright_text_give_different_rasters() {
    let (upright, italic) = (render(false), render(true));
    assert!(upright.iter().any(|&p| p < 128));
    assert!(italic.iter().any(|&p| p < 128));
    assert_ne!(upright, italic);
}
