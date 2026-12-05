// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `importCapXml` (`src/importexport/capella/internal/capxml.cpp`
// de MuseScore Studio 4.7.4), Copyright (C) MuseScore Limited and others,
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

//! Point d'entrée : `score.xml` → modèle intermédiaire → modèle pivot.

use scoretk_capella_common::Result;
use scoretk_core::model::Score;

pub fn read(bytes: &[u8]) -> Result<Score> {
    let capella = crate::parse::read(bytes)?;
    crate::convert::convert(&capella)
}
