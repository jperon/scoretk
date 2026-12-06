// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Fichier de test original.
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

//! Branchement du lecteur `.mus` binaire dans la façade.

use scoretk::Format;

#[test]
fn mus_extension_name_and_signature_detection() {
    assert_eq!(Format::from_extension("mus"), Some(Format::Mus));
    assert_eq!(Format::from_extension("MUS"), Some(Format::Mus));
    assert_eq!("mus".parse::<Format>().unwrap(), Format::Mus);
    assert_eq!(Format::Mus.as_str(), "mus");
    assert!(Format::Mus.supports_read());
    assert!(!Format::Mus.supports_write());

    let mut signature = vec![0u8; 0x200];
    signature[..18].copy_from_slice(b"ENIGMA BINARY FILE\0");
    assert_eq!(Format::detect(&signature), Some(Format::Mus));
    assert_eq!(Format::detect(b"ENIGMA BINARY FILE"), None);
}

#[test]
fn mus_cannot_be_written() {
    let error = scoretk::write(&scoretk::Score::new(), Format::Mus, &Default::default())
        .expect_err("l'écriture .mus n'est pas branchée");
    assert!(error.to_string().contains("non pris en charge"));
}
