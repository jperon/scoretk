// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `src/importexport/capella/internal/capxml.cpp` et `capella.cpp`
// de MuseScore Studio 4.7.4, Copyright (C) MuseScore Limited and others,
// modifié (réécrit en Rust) en 2026.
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

//! Lecture du CapXML (`.capx`) : archive ZIP contenant `score.xml`.

use scoretk_core::model::Score;

pub use scoretk_capella_common::Error;

mod capabilities;
mod convert;
mod model;
mod parse;
mod reader;

pub use capabilities::CAPABILITIES;

/// Lit une archive `.capx` en mémoire.
pub fn read_capx(bytes: &[u8]) -> Result<Score, Error> {
    reader::read(bytes)
}
