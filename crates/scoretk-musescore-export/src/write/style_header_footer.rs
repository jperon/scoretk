// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/style/style.cpp` (`MStyle::save`) et des noms de
// `<Style>` de `engraving/style/styledef.cpp:464-466,593-611,1547-1611` de
// MuseScore Studio, Copyright (C) MuseScore Limited and others, modifié
// (réécrit en Rust) en 2026.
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

//! Header, footer, copyright and page-number properties of `<Style>`.
//!
//! Like `MStyle::save` with `optimize`, a key equal to its 4.7.4 default is
//! omitted. `footerFontSize` is written unconditionally by `staffwrite`, so it
//! is not repeated here.

use scoretk_core::model::StyleSettings;

use crate::text::number;
use crate::xmlwriter::XmlWriter;

pub(crate) fn write_header_footer_properties(xml: &mut XmlWriter, style: &StyleSettings) {
    let defaults = StyleSettings::for_version(4);

    // `styledef.cpp:464-466`.
    bool_if_changed(
        xml,
        "showPageNumber",
        style.show_page_number,
        defaults.show_page_number,
    );
    bool_if_changed(
        xml,
        "showPageNumberOne",
        style.show_page_number_one,
        defaults.show_page_number_one,
    );
    bool_if_changed(
        xml,
        "pageNumberOddEven",
        style.page_number_odd_even,
        defaults.page_number_odd_even,
    );
    // `styledef.cpp:593-611`.
    bool_if_changed(xml, "showHeader", style.show_header, defaults.show_header);
    bool_if_changed(
        xml,
        "headerFirstPage",
        style.header_first_page,
        defaults.header_first_page,
    );
    bool_if_changed(
        xml,
        "headerOddEven",
        style.header_odd_even,
        defaults.header_odd_even,
    );
    string_if_changed(
        xml,
        "evenHeaderL",
        &style.even_header_l,
        &defaults.even_header_l,
    );
    string_if_changed(
        xml,
        "evenHeaderC",
        &style.even_header_c,
        &defaults.even_header_c,
    );
    string_if_changed(
        xml,
        "evenHeaderR",
        &style.even_header_r,
        &defaults.even_header_r,
    );
    string_if_changed(
        xml,
        "oddHeaderL",
        &style.odd_header_l,
        &defaults.odd_header_l,
    );
    string_if_changed(
        xml,
        "oddHeaderC",
        &style.odd_header_c,
        &defaults.odd_header_c,
    );
    string_if_changed(
        xml,
        "oddHeaderR",
        &style.odd_header_r,
        &defaults.odd_header_r,
    );
    bool_if_changed(xml, "showFooter", style.show_footer, defaults.show_footer);
    bool_if_changed(
        xml,
        "footerFirstPage",
        style.footer_first_page,
        defaults.footer_first_page,
    );
    bool_if_changed(
        xml,
        "footerOddEven",
        style.footer_odd_even,
        defaults.footer_odd_even,
    );
    string_if_changed(
        xml,
        "evenFooterL",
        &style.even_footer_l,
        &defaults.even_footer_l,
    );
    string_if_changed(
        xml,
        "evenFooterC",
        &style.even_footer_c,
        &defaults.even_footer_c,
    );
    string_if_changed(
        xml,
        "evenFooterR",
        &style.even_footer_r,
        &defaults.even_footer_r,
    );
    string_if_changed(
        xml,
        "oddFooterL",
        &style.odd_footer_l,
        &defaults.odd_footer_l,
    );
    string_if_changed(
        xml,
        "oddFooterC",
        &style.odd_footer_c,
        &defaults.odd_footer_c,
    );
    string_if_changed(
        xml,
        "oddFooterR",
        &style.odd_footer_r,
        &defaults.odd_footer_r,
    );
    // `styledef.cpp:1547-1611` (font properties). `footerFontSize` is written
    // by `staffwrite::write_style`.
    number_if_changed(
        xml,
        "headerFontSize",
        style.header_font_size,
        defaults.header_font_size,
    );
    int_if_changed(
        xml,
        "headerFontStyle",
        style.header_font_style,
        defaults.header_font_style,
    );
    number_if_changed(
        xml,
        "headerLineSpacing",
        style.header_line_spacing,
        defaults.header_line_spacing,
    );
    bool_if_changed(
        xml,
        "headerFontSpatiumDependent",
        style.header_font_spatium_dependent,
        defaults.header_font_spatium_dependent,
    );
    point_xy_if_changed(
        xml,
        "headerOffset",
        style.header_offset_x_mm,
        style.header_offset_y_mm,
        defaults.header_offset_x_mm,
        defaults.header_offset_y_mm,
    );
    int_if_changed(
        xml,
        "footerFontStyle",
        style.footer_font_style,
        defaults.footer_font_style,
    );
    number_if_changed(
        xml,
        "footerLineSpacing",
        style.footer_line_spacing,
        defaults.footer_line_spacing,
    );
    bool_if_changed(
        xml,
        "footerFontSpatiumDependent",
        style.footer_font_spatium_dependent,
        defaults.footer_font_spatium_dependent,
    );
    point_xy_if_changed(
        xml,
        "footerOffset",
        style.footer_offset_x_mm,
        style.footer_offset_y_mm,
        defaults.footer_offset_x_mm,
        defaults.footer_offset_y_mm,
    );
    number_if_changed(
        xml,
        "copyrightFontSize",
        style.copyright_font_size,
        defaults.copyright_font_size,
    );
    int_if_changed(
        xml,
        "copyrightFontStyle",
        style.copyright_font_style,
        defaults.copyright_font_style,
    );
    number_if_changed(
        xml,
        "copyrightLineSpacing",
        style.copyright_line_spacing,
        defaults.copyright_line_spacing,
    );
    bool_if_changed(
        xml,
        "copyrightFontSpatiumDependent",
        style.copyright_font_spatium_dependent,
        defaults.copyright_font_spatium_dependent,
    );
    point_xy_if_changed(
        xml,
        "copyrightOffset",
        style.copyright_offset_x_mm,
        style.copyright_offset_y_mm,
        defaults.copyright_offset_x_mm,
        defaults.copyright_offset_y_mm,
    );
    number_if_changed(
        xml,
        "pageNumberFontSize",
        style.page_number_font_size,
        defaults.page_number_font_size,
    );
    int_if_changed(
        xml,
        "pageNumberFontStyle",
        style.page_number_font_style,
        defaults.page_number_font_style,
    );
    number_if_changed(
        xml,
        "pageNumberLineSpacing",
        style.page_number_line_spacing,
        defaults.page_number_line_spacing,
    );
    bool_if_changed(
        xml,
        "pageNumberFontSpatiumDependent",
        style.page_number_font_spatium_dependent,
        defaults.page_number_font_spatium_dependent,
    );
    point_xy_if_changed(
        xml,
        "pageNumberOffset",
        style.page_number_offset_x_mm,
        style.page_number_offset_y_mm,
        defaults.page_number_offset_x_mm,
        defaults.page_number_offset_y_mm,
    );
    // `styledef.cpp:54`.
    number_if_changed(
        xml,
        "staffHeaderFooterPadding",
        style.staff_header_footer_padding_sp,
        defaults.staff_header_footer_padding_sp,
    );
}

fn number_if_changed(xml: &mut XmlWriter, name: &str, value: f64, default: f64) {
    if value != default {
        xml.tag(name, &number(value));
    }
}

fn int_if_changed<T: PartialEq + ToString>(xml: &mut XmlWriter, name: &str, value: T, default: T) {
    if value != default {
        xml.tag(name, &value.to_string());
    }
}

fn bool_if_changed(xml: &mut XmlWriter, name: &str, value: bool, default: bool) {
    if value != default {
        xml.tag(name, if value { "1" } else { "0" });
    }
}

fn string_if_changed(xml: &mut XmlWriter, name: &str, value: &str, default: &str) {
    if value != default {
        xml.tag(name, value);
    }
}

fn point_xy_if_changed(
    xml: &mut XmlWriter,
    name: &str,
    x: f64,
    y: f64,
    default_x: f64,
    default_y: f64,
) {
    if x != default_x || y != default_y {
        let x = number(x);
        let y = number(y);
        xml.tag_empty(name, &[("x", &x), ("y", &y)]);
    }
}
