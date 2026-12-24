// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/style/styledef.cpp` (styles d'en-tête, de pied de
// page, de copyright et de numéro de page), de
// `engraving/rw/compat/compatutils.cpp` (`mapHeaderFooterStyles`) et de
// `engraving/rw/read114/read114.cpp:3105-3108` de MuseScore Studio, Copyright
// (C) MuseScore Limited and others, modifié (réécrit en Rust) en 2026.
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

//! Style keys of page headers, footers, copyright and page numbers.
//!
//! Kept out of `style.rs` so that the [Style] reader stays a wiring point.

use super::StyleSettings;

fn set_number(field: &mut f64, value: &str) {
    if let Ok(number) = value.trim().parse::<f64>() {
        if number.is_finite() && number >= 0.0 {
            *field = number;
        }
    }
}

fn set_signed(field: &mut f64, value: &str) {
    if let Ok(number) = value.trim().parse::<f64>() {
        if number.is_finite() {
            *field = number;
        }
    }
}

fn set_positive(field: &mut f64, value: &str) {
    if let Ok(number) = value.trim().parse::<f64>() {
        if number.is_finite() && number > 0.0 {
            *field = number;
        }
    }
}

fn set_style(field: &mut u8, value: &str) {
    if let Ok(style) = value.trim().parse::<u8>() {
        *field = style;
    }
}

fn set_point(x: &mut f64, y: &mut f64, value: &str) {
    let mut parts = value.split(',');
    if let Some(first) = parts.next() {
        let second = parts.next();
        if let Some(second) = second {
            set_signed(x, first);
            set_signed(y, second);
        } else {
            set_signed(y, first);
        }
    }
}

fn flag(value: &str) -> bool {
    !matches!(value.trim(), "0" | "false")
}

impl StyleSettings {
    /// Reads a style key belonging to the header/footer family. Returns
    /// `true` when the key was recognised.
    pub(crate) fn set_header_footer_value(&mut self, name: &str, value: &str) -> bool {
        // Booleans and text columns (`styledef.cpp:464-466,593-611`).
        match name {
            "showPageNumber" => self.show_page_number = flag(value),
            "showPageNumberOne" => self.show_page_number_one = flag(value),
            "pageNumberOddEven" => self.page_number_odd_even = flag(value),
            "showHeader" => self.show_header = flag(value),
            "headerFirstPage" => self.header_first_page = flag(value),
            "headerOddEven" => self.header_odd_even = flag(value),
            "evenHeaderL" => self.even_header_l = value.to_owned(),
            "evenHeaderC" => self.even_header_c = value.to_owned(),
            "evenHeaderR" => self.even_header_r = value.to_owned(),
            "oddHeaderL" => self.odd_header_l = value.to_owned(),
            "oddHeaderC" => self.odd_header_c = value.to_owned(),
            "oddHeaderR" => self.odd_header_r = value.to_owned(),
            "showFooter" => self.show_footer = flag(value),
            "footerFirstPage" => self.footer_first_page = flag(value),
            "footerOddEven" => self.footer_odd_even = flag(value),
            "evenFooterL" => self.even_footer_l = value.to_owned(),
            "evenFooterC" => self.even_footer_c = value.to_owned(),
            "evenFooterR" => self.even_footer_r = value.to_owned(),
            "oddFooterL" => self.odd_footer_l = value.to_owned(),
            "oddFooterC" => self.odd_footer_c = value.to_owned(),
            "oddFooterR" => self.odd_footer_r = value.to_owned(),
            // Text styles (`styledef.cpp:1547-1611`): size, style, line
            // spacing, spatium dependency and offset (millimetres in the
            // file; multiplied by DPMM by `styleValue` because the default
            // styles are not spatium-dependent, `engravingobject.cpp:781-794`).
            "headerFontSize" => set_positive(&mut self.header_font_size, value),
            "headerFontStyle" => set_style(&mut self.header_font_style, value),
            "headerLineSpacing" => set_positive(&mut self.header_line_spacing, value),
            "headerFontSpatiumDependent" => {
                self.header_font_spatium_dependent = flag(value);
            }
            "headerOffset" => set_point(
                &mut self.header_offset_x_mm,
                &mut self.header_offset_y_mm,
                value,
            ),
            "footerFontSize" => set_positive(&mut self.footer_font_size, value),
            "footerFontStyle" => set_style(&mut self.footer_font_style, value),
            "footerLineSpacing" => set_positive(&mut self.footer_line_spacing, value),
            "footerFontSpatiumDependent" => {
                self.footer_font_spatium_dependent = flag(value);
            }
            "footerOffset" => set_point(
                &mut self.footer_offset_x_mm,
                &mut self.footer_offset_y_mm,
                value,
            ),
            "copyrightFontSize" => set_positive(&mut self.copyright_font_size, value),
            "copyrightFontStyle" => set_style(&mut self.copyright_font_style, value),
            "copyrightLineSpacing" => set_positive(&mut self.copyright_line_spacing, value),
            "copyrightFontSpatiumDependent" => {
                self.copyright_font_spatium_dependent = flag(value);
            }
            "copyrightOffset" => set_point(
                &mut self.copyright_offset_x_mm,
                &mut self.copyright_offset_y_mm,
                value,
            ),
            "pageNumberFontSize" => set_positive(&mut self.page_number_font_size, value),
            "pageNumberFontStyle" => set_style(&mut self.page_number_font_style, value),
            "pageNumberLineSpacing" => set_positive(&mut self.page_number_line_spacing, value),
            "pageNumberFontSpatiumDependent" => {
                self.page_number_font_spatium_dependent = flag(value);
            }
            "pageNumberOffset" => set_point(
                &mut self.page_number_offset_x_mm,
                &mut self.page_number_offset_y_mm,
                value,
            ),
            "staffHeaderFooterPadding" => {
                set_number(&mut self.staff_header_footer_padding_sp, value);
            }
            _ => return false,
        }
        true
    }

    /// `CompatUtils::mapHeaderFooterStyles` (`rw/compat/compatutils.cpp:773-818`):
    /// before MuseScore 4.4, copyright and page numbers used the header/footer
    /// text styles. When a header/footer string contains `$c`/`$C` or
    /// `$p`/`$P`/`$n`/`$N`, the matching text style is copied from the
    /// header/footer style. Footer is mapped after header, so it wins when
    /// both carry the macro, exactly as the two `doMap` calls do.
    pub fn map_header_footer_styles(&mut self) {
        let has_macro = |texts: [&str; 6], macros: &[u8]| -> bool {
            texts.iter().any(|text| contains_macro(text, macros))
        };
        let header_strings = [
            self.even_header_l.as_str(),
            self.even_header_c.as_str(),
            self.even_header_r.as_str(),
            self.odd_header_l.as_str(),
            self.odd_header_c.as_str(),
            self.odd_header_r.as_str(),
        ];
        let footer_strings = [
            self.even_footer_l.as_str(),
            self.even_footer_c.as_str(),
            self.even_footer_r.as_str(),
            self.odd_footer_l.as_str(),
            self.odd_footer_c.as_str(),
            self.odd_footer_r.as_str(),
        ];
        let header_copyright = has_macro(header_strings, b"cC");
        let header_number = has_macro(header_strings, b"pPnN");
        let footer_copyright = has_macro(footer_strings, b"cC");
        let footer_number = has_macro(footer_strings, b"pPnN");
        if header_copyright {
            let (size, style, spacing, dep, x, y) = (
                self.header_font_size,
                self.header_font_style,
                self.header_line_spacing,
                self.header_font_spatium_dependent,
                self.header_offset_x_mm,
                self.header_offset_y_mm,
            );
            self.copyright_font_size = size;
            self.copyright_font_style = style;
            self.copyright_line_spacing = spacing;
            self.copyright_font_spatium_dependent = dep;
            self.copyright_offset_x_mm = x;
            self.copyright_offset_y_mm = y;
        }
        if header_number {
            let (size, style, spacing, dep, x, y) = (
                self.header_font_size,
                self.header_font_style,
                self.header_line_spacing,
                self.header_font_spatium_dependent,
                self.header_offset_x_mm,
                self.header_offset_y_mm,
            );
            self.page_number_font_size = size;
            self.page_number_font_style = style;
            self.page_number_line_spacing = spacing;
            self.page_number_font_spatium_dependent = dep;
            self.page_number_offset_x_mm = x;
            self.page_number_offset_y_mm = y;
        }
        if footer_copyright {
            let (size, style, spacing, dep, x, y) = (
                self.footer_font_size,
                self.footer_font_style,
                self.footer_line_spacing,
                self.footer_font_spatium_dependent,
                self.footer_offset_x_mm,
                self.footer_offset_y_mm,
            );
            self.copyright_font_size = size;
            self.copyright_font_style = style;
            self.copyright_line_spacing = spacing;
            self.copyright_font_spatium_dependent = dep;
            self.copyright_offset_x_mm = x;
            self.copyright_offset_y_mm = y;
        }
        if footer_number {
            let (size, style, spacing, dep, x, y) = (
                self.footer_font_size,
                self.footer_font_style,
                self.footer_line_spacing,
                self.footer_font_spatium_dependent,
                self.footer_offset_x_mm,
                self.footer_offset_y_mm,
            );
            self.page_number_font_size = size;
            self.page_number_font_style = style;
            self.page_number_line_spacing = spacing;
            self.page_number_font_spatium_dependent = dep;
            self.page_number_offset_x_mm = x;
            self.page_number_offset_y_mm = y;
        }
    }

    /// `read114.cpp:3105-3108`: in score files up to 1.14, the boolean
    /// `showPageNumberOne` turns the footer side page numbers into `$P`
    /// (shown on page 1 too).
    pub fn apply_legacy_page_number_rules(&mut self, version: u32) {
        if version <= 114 && self.show_page_number_one {
            self.even_footer_l = "$P".to_owned();
            self.odd_footer_r = "$P".to_owned();
        }
    }
}

/// Matches the C++ regular expressions `\$[cC]` and `\$[pPnN]`: a `$`
/// immediately followed by one of `macros`.
fn contains_macro(text: &str, macros: &[u8]) -> bool {
    let bytes = text.as_bytes();
    bytes
        .windows(2)
        .any(|pair| pair[0] == b'$' && macros.contains(&pair[1]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_defaults_place_the_number_in_the_footer_or_header() {
        // `legacy-style-defaults-v{1,2,3}.mss:329-345,814-862`: footer sides
        // with `$p`, copyright centred, 8 pt text 5 mm under the content.
        for version in [114, 206, 301] {
            let style = StyleSettings::for_msc_version(version);
            assert!(!style.show_header, "{version}");
            assert!(style.show_footer, "{version}");
            assert_eq!(style.even_footer_l, "$p");
            assert_eq!(style.odd_footer_r, "$p");
            assert_eq!(style.even_footer_c, "$:copyright:");
            assert_eq!(style.odd_footer_c, "$:copyright:");
            assert_eq!(style.footer_font_size, 8.0);
            assert_eq!(style.footer_offset_y_mm, 5.0);
            // Mapped from the footer style (`$p` matches the page macro).
            assert_eq!(style.page_number_font_size, 8.0);
            assert_eq!(style.page_number_offset_y_mm, 5.0);
            assert_eq!(style.copyright_font_size, 8.0);
            assert_eq!(style.copyright_offset_y_mm, 5.0);
        }
        // `legacy-style-defaults-v302.mss:355-370,937-992`: header sides with
        // `$p` in 11 pt bold, footer copyright in 9 pt, offset 5 mm for the
        // footer and none for the header.
        let style = StyleSettings::for_msc_version(302);
        assert!(style.show_header);
        assert_eq!(style.even_header_l, "$p");
        assert_eq!(style.odd_header_r, "$p");
        assert_eq!(style.even_footer_l, "");
        assert_eq!(style.odd_footer_r, "");
        assert_eq!(style.footer_font_size, 9.0);
        assert_eq!(style.header_font_size, 11.0);
        assert_eq!(style.header_font_style, 1);
        assert_eq!(style.footer_offset_y_mm, 5.0);
        assert_eq!(style.page_number_font_size, 11.0);
        assert_eq!(style.page_number_font_style, 1);
        assert_eq!(style.page_number_offset_y_mm, 0.0);
        assert_eq!(style.copyright_font_size, 9.0);
        assert_eq!(style.copyright_offset_y_mm, 5.0);
    }

    #[test]
    fn current_defaults_and_pre_4_4_mapping_follow_styledef() {
        let style = StyleSettings::for_version(4);
        assert!(style.show_header && style.show_footer);
        assert_eq!(style.even_header_l, "$p");
        assert_eq!(style.odd_header_r, "$p");
        assert_eq!(style.even_footer_c, "$C");
        assert_eq!(style.footer_font_size, 9.0);
        assert_eq!(style.page_number_font_size, 11.0);
        assert_eq!(style.page_number_font_style, 1);
        assert_eq!(style.footer_offset_y_mm, 0.0);
        // 4.00-4.39 still map page number/copyright from header/footer.
        let mapped = StyleSettings::for_msc_version(400);
        assert_eq!(mapped.page_number_font_size, 9.0);
        assert_eq!(mapped.page_number_font_style, 0);
        assert_eq!(mapped.copyright_font_size, 9.0);
        let current = StyleSettings::for_msc_version(470);
        assert_eq!(current.page_number_font_size, 11.0);
        assert_eq!(current.page_number_font_style, 1);
    }

    #[test]
    fn legacy_show_page_number_one_turns_the_footer_into_dollar_p() {
        let mut style = StyleSettings::for_msc_version(114);
        style.set_value("showPageNumberOne", "1");
        assert!(style.show_page_number_one);
        style.apply_legacy_page_number_rules(114);
        assert_eq!(style.even_footer_l, "$P");
        assert_eq!(style.odd_footer_r, "$P");
        // From 1.15 on the compatibility rule no longer applies.
        let mut modern = StyleSettings::for_msc_version(206);
        modern.set_value("showPageNumberOne", "1");
        modern.apply_legacy_page_number_rules(206);
        assert_eq!(modern.even_footer_l, "$p");
    }
}
