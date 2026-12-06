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

//! The one line-protocol loop shared by the binary and the C ABI.
//!
//! Both front ends speak exactly the same protocol: the executable connects
//! it to stdin/stdout, while `scoretk_ffi_serve` connects it to two inherited
//! pipe descriptors in the forked KOReader child. There is no second copy of
//! the command dispatch or of the reply formatting.

use std::io::{BufRead, BufWriter, Write};

use crate::Server;

/// Serves the line protocol on `input` and `output` until `quit` or EOF.
///
/// `output` is buffered like in the standalone process, and every reply is
/// flushed by [`Server`]. Diagnostics are not written here: the caller decides
/// where to report an I/O error (stderr for both current front ends).
pub fn serve<R: BufRead, W: Write>(input: R, output: W) -> std::io::Result<()> {
    let mut server = Server::new(BufWriter::new(output));
    server.serve(input)
}
