// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `engraving/style/styledef.cpp:520-522` and
// `engraving/data/styles/legacy-style-defaults-v450.mss:411-413` of MuseScore
// Studio 4.7.4, Copyright (C) MuseScore Limited and others, modified
// (rewritten in Rust) in 2026.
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

use scoretk_core::model::StyleSettings;

#[test]
fn single_measure_mmrest_style_defaults_and_overrides() {
    // `styledef.cpp:521-522`: both keys default to true. The legacy 1.x–3.x
    // defaults files omit them (`MStyle::value` falls back to the same true
    // defaults); `legacy-style-defaults-v450.mss:412-413` writes both as 1.
    for version in [114, 206, 207, 301, 302, 400, 470] {
        let style = StyleSettings::for_msc_version(version);
        assert!(
            style.single_measure_mm_rest_use_normal_rest,
            "singleMeasureMMRestUseNormalRest default for {version}"
        );
        assert!(
            style.single_measure_mm_rest_show_number,
            "singleMeasureMMRestShowNumber default for {version}"
        );
    }
    let mut style = StyleSettings::for_version(4);
    style.set_value("singleMeasureMMRestUseNormalRest", "0");
    style.set_value("singleMeasureMMRestShowNumber", "0");
    assert!(!style.single_measure_mm_rest_use_normal_rest);
    assert!(!style.single_measure_mm_rest_show_number);
    style.set_value("singleMeasureMMRestUseNormalRest", "1");
    style.set_value("singleMeasureMMRestShowNumber", "1");
    assert!(style.single_measure_mm_rest_use_normal_rest);
    assert!(style.single_measure_mm_rest_show_number);
}
