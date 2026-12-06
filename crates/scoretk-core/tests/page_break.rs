// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original : tests du drapeau de saut de page du modèle pivot.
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

//! Un saut de page est un saut de système d'une sorte particulière
//! (`LayoutBreak::PAGE` : `engraving/dom/layoutbreak.h:66`,
//! `engraving/types/types.h:396-398`).

use scoretk_core::model::{Fraction, Measure, Tick};

#[test]
fn a_page_break_is_also_a_line_break() {
    let mut measure = Measure::new(0, Tick::default(), Fraction::ONE);
    assert!(!measure.line_break);
    assert!(!measure.page_break);
    measure.set_page_break();
    assert!(measure.page_break);
    assert!(
        measure.line_break,
        "une page se termine nécessairement par un système"
    );
}

#[test]
fn a_line_break_is_not_a_page_break() {
    let mut measure = Measure::new(0, Tick::default(), Fraction::ONE);
    measure.line_break = true;
    assert!(!measure.page_break);
}
