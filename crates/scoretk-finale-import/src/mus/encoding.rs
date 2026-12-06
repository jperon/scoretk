// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `src/import/support/text_encoding.cpp` de finale-mus-reader,
// Copyright (C) 2026 Robert G. Patterson, licence MIT, modifié (réécrit en
// Rust) en 2026. Source : <https://github.com/openmusx/finale-mus-reader>.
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

//! Décodage exact des textes pré-2012 selon la plateforme du fichier.
//!
//! Référence : `text_encoding.cpp:157-176` (table Mac Roman), `:544-557`
//! (choix de page par plateforme), `header/header.cpp:27-36,145-164`
//! (champ `WIN`/`MAC` de l'en-tête). Les octets 0x80-0xff sont convertis
//! par table, jamais par `from_utf8_lossy`.

use super::container::Epoch;

/// Plateforme d'écriture, déclarée par l'en-tête (`header.cpp:27-36`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Mac,
    Windows,
}

/// Lit une chaîne courte terminée par un zéro dans l'en-tête.
fn header_string(bytes: &[u8], offset: usize) -> Option<&[u8]> {
    let tail = bytes.get(offset..)?;
    let end = tail
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(tail.len());
    Some(&tail[..end])
}

/// Plateforme déclarée par le fichier (`header.cpp:105-164`).
pub fn platform_of(bytes: &[u8], epoch: Epoch) -> Platform {
    if epoch == Epoch::CodaBanner {
        // Une bannière `PC` est le seul marqueur Windows de cette ère.
        return if bytes.windows(2).any(|pair| pair == b"PC") {
            Platform::Windows
        } else {
            Platform::Mac
        };
    }
    for offset in [0x09a, 0x074] {
        if let Some(value) = header_string(bytes, offset) {
            if value == b"WIN" {
                return Platform::Windows;
            }
            if value == b"MAC" {
                return Platform::Mac;
            }
        }
    }
    // Inconnu : le référentiel utilise la table Mac par défaut.
    Platform::Mac
}

/// Table Mac Roman des 128 octets hauts (`text_encoding.cpp:157-176`).
const MAC_ROMAN: [u16; 128] = [
    0x00c4, 0x00c5, 0x00c7, 0x00c9, 0x00d1, 0x00d6, 0x00dc, 0x00e1, 0x00e0, 0x00e2, 0x00e4, 0x00e3,
    0x00e5, 0x00e7, 0x00e9, 0x00e8, 0x00ea, 0x00eb, 0x00ed, 0x00ec, 0x00ee, 0x00ef, 0x00f1, 0x00f3,
    0x00f2, 0x00f4, 0x00f6, 0x00f5, 0x00fa, 0x00f9, 0x00fb, 0x00fc, 0x2020, 0x00b0, 0x00a2, 0x00a3,
    0x00a7, 0x2022, 0x00b6, 0x00df, 0x00ae, 0x00a9, 0x2122, 0x00b4, 0x00a8, 0x2260, 0x00c6, 0x00d8,
    0x221e, 0x00b1, 0x2264, 0x2265, 0x00a5, 0x00b5, 0x2202, 0x2211, 0x220f, 0x03c0, 0x222b, 0x00aa,
    0x00ba, 0x03a9, 0x00e6, 0x00f8, 0x00bf, 0x00a1, 0x00ac, 0x221a, 0x0192, 0x2248, 0x2206, 0x00ab,
    0x00bb, 0x2026, 0x00a0, 0x00c0, 0x00c3, 0x00d5, 0x0152, 0x0153, 0x2013, 0x2014, 0x201c, 0x201d,
    0x2018, 0x2019, 0x00f7, 0x25ca, 0x00ff, 0x0178, 0x2044, 0x20ac, 0x2039, 0x203a, 0xfb01, 0xfb02,
    0x2021, 0x00b7, 0x201a, 0x201e, 0x2030, 0x00c2, 0x00ca, 0x00c1, 0x00cb, 0x00c8, 0x00cd, 0x00ce,
    0x00cf, 0x00cc, 0x00d3, 0x00d4, 0xf8ff, 0x00d2, 0x00da, 0x00db, 0x00d9, 0x0131, 0x02c6, 0x02dc,
    0x00af, 0x02d8, 0x02d9, 0x02da, 0x00b8, 0x02dd, 0x02db, 0x02c7,
];

/// Table Windows-1252 (page ANSI par défaut, `text_encoding.cpp:467-470`).
const WINDOWS_1252: [u16; 128] = [
    0x20ac, 0x0081, 0x201a, 0x0192, 0x201e, 0x2026, 0x2020, 0x2021, 0x02c6, 0x2030, 0x0160, 0x2039,
    0x0152, 0x008d, 0x017d, 0x008f, 0x0090, 0x2018, 0x2019, 0x201c, 0x201d, 0x2022, 0x2013, 0x2014,
    0x02dc, 0x2122, 0x0161, 0x203a, 0x0153, 0x009d, 0x017e, 0x0178, 0x00a0, 0x00a1, 0x00a2, 0x00a3,
    0x00a4, 0x00a5, 0x00a6, 0x00a7, 0x00a8, 0x00a9, 0x00aa, 0x00ab, 0x00ac, 0x00ad, 0x00ae, 0x00af,
    0x00b0, 0x00b1, 0x00b2, 0x00b3, 0x00b4, 0x00b5, 0x00b6, 0x00b7, 0x00b8, 0x00b9, 0x00ba, 0x00bb,
    0x00bc, 0x00bd, 0x00be, 0x00bf, 0x00c0, 0x00c1, 0x00c2, 0x00c3, 0x00c4, 0x00c5, 0x00c6, 0x00c7,
    0x00c8, 0x00c9, 0x00ca, 0x00cb, 0x00cc, 0x00cd, 0x00ce, 0x00cf, 0x00d0, 0x00d1, 0x00d2, 0x00d3,
    0x00d4, 0x00d5, 0x00d6, 0x00d7, 0x00d8, 0x00d9, 0x00da, 0x00db, 0x00dc, 0x00dd, 0x00de, 0x00df,
    0x00e0, 0x00e1, 0x00e2, 0x00e3, 0x00e4, 0x00e5, 0x00e6, 0x00e7, 0x00e8, 0x00e9, 0x00ea, 0x00eb,
    0x00ec, 0x00ed, 0x00ee, 0x00ef, 0x00f0, 0x00f1, 0x00f2, 0x00f3, 0x00f4, 0x00f5, 0x00f6, 0x00f7,
    0x00f8, 0x00f9, 0x00fa, 0x00fb, 0x00fc, 0x00fd, 0x00fe, 0x00ff,
];

/// Convertit des octets Enigma en UTF-8 (`text_encoding.cpp:633-636`).
pub fn to_utf8(bytes: &[u8], platform: Platform) -> String {
    let table = match platform {
        Platform::Mac => &MAC_ROMAN,
        Platform::Windows => &WINDOWS_1252,
    };
    let mut result = String::with_capacity(bytes.len());
    for &byte in bytes {
        if byte < 0x80 {
            result.push(byte as char);
        } else if let Some(codepoint) = char::from_u32(table[(byte - 0x80) as usize] as u32) {
            result.push(codepoint);
        }
    }
    result
}

/// Point de code d'un octet Enigma dans la page de la plateforme
/// (`text_encoding.cpp:659-664`).
pub fn codepoint_of(byte: u8, platform: Platform) -> u32 {
    if byte < 0x80 {
        return u32::from(byte);
    }
    let table = match platform {
        Platform::Mac => &MAC_ROMAN,
        Platform::Windows => &WINDOWS_1252,
    };
    u32::from(table[(byte - 0x80) as usize])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mac_roman_and_windows_1252_disagree_as_upstream_tests_state() {
        // `finale-mus-reader/tests/text_encoding_tests.cpp:49-50,64`.
        assert_eq!(to_utf8(b"C\x8elino", Platform::Mac), "Célino");
        assert_eq!(to_utf8(b"C\x8elino", Platform::Windows), "CŽlino");
        assert_eq!(to_utf8(b"\xb0", Platform::Mac), "∞");
        assert_eq!(to_utf8(b"\xb0", Platform::Windows), "°");
    }

    #[test]
    fn platform_comes_from_the_header() {
        let mut bytes = vec![0u8; 0x200];
        bytes[0x074..0x077].copy_from_slice(b"MAC");
        assert_eq!(platform_of(&bytes, Epoch::Zlib), Platform::Mac);
        bytes[0x09a..0x09d].copy_from_slice(b"WIN");
        assert_eq!(platform_of(&bytes, Epoch::Zlib), Platform::Windows);
    }
}
