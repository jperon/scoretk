// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `contrib/blast/blast.c` de zlib (version 1.3, 24 août 2013),
// Copyright (C) 2003, 2012, 2013 Mark Adler, licence zlib, modifié (réécrit
// en Rust) en 2026. Source : <https://github.com/madler/zlib>.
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

//! Décompresseur PKWare DCL (implode), utilisé par les `.mus` de 2001-2006.
//!
//! Référence : `blast.c` (zlib, licence zlib) : `bits` (l. 71-93),
//! `decode` (l. 128-171), `construct` (l. 190-241) et `decomp`
//! (l. 281-379). La fenêtre glissante est représentée par le flux de sortie
//! complet : `dist` indexe toujours `out.len() - dist`, ce qui reproduit les
//! copies chevauchantes.

use super::container::MAX_DECODED_BLOCK;

const MAX_BITS: usize = 13;

/// Tables canoniques d'un code de Huffman (`blast.c:102-105`).
struct Huffman {
    count: Vec<i16>,
    symbol: Vec<i16>,
}

/// Construit les tables depuis la liste compactée de longueurs
/// (`blast.c:190-241`).
fn construct(rep: &[u8]) -> Option<Huffman> {
    let mut lengths = Vec::with_capacity(256);
    for &entry in rep {
        let count = (entry >> 4) + 1;
        let len = i16::from(entry & 0x0f);
        for _ in 0..count {
            lengths.push(len);
        }
    }
    let mut count = vec![0i16; MAX_BITS + 1];
    for &len in &lengths {
        count[len as usize] += 1;
    }
    if count.iter().skip(1).sum::<i16>() == 0 {
        return Some(Huffman {
            count,
            symbol: Vec::new(),
        });
    }
    let mut left = 1i32;
    for count_at in count.iter().skip(1) {
        left <<= 1;
        left -= i32::from(*count_at);
        if left < 0 {
            return None;
        }
    }
    let mut offsets = [0usize; MAX_BITS + 1];
    for bits in 1..MAX_BITS {
        offsets[bits + 1] = offsets[bits] + count[bits] as usize;
    }
    let mut symbol = vec![0i16; lengths.len()];
    for (value, &len) in lengths.iter().enumerate() {
        if len != 0 {
            symbol[offsets[len as usize]] = value as i16;
            offsets[len as usize] += 1;
        }
    }
    Some(Huffman { count, symbol })
}

/// État du flux (`blast.c:40-58`).
struct State<'a> {
    input: &'a [u8],
    pos: usize,
    bit_buf: i32,
    bit_count: i32,
    out: Vec<u8>,
    first: bool,
}

impl<'a> State<'a> {
    /// Lit `need` bits, du moins significatif au plus significatif
    /// (`blast.c:71-93`).
    fn bits(&mut self, need: i32) -> Option<i32> {
        while self.bit_count < need {
            let byte = *self.input.get(self.pos)?;
            self.pos += 1;
            self.bit_buf |= i32::from(byte) << self.bit_count;
            self.bit_count += 8;
        }
        let value = self.bit_buf & ((1 << need) - 1);
        self.bit_buf >>= need;
        self.bit_count -= need;
        Some(value)
    }

    /// Décode un symbole de Huffman (`blast.c:128-171`).
    fn decode(&mut self, h: &Huffman) -> Option<i32> {
        let mut bit_buf = self.bit_buf;
        let mut left = self.bit_count;
        let mut code = 0i32;
        let mut first = 0i32;
        let mut index = 0usize;
        let mut len = 1usize;
        loop {
            while left > 0 {
                left -= 1;
                code |= (bit_buf & 1) ^ 1;
                bit_buf >>= 1;
                let count = i32::from(*h.count.get(len)?);
                if code < first + count {
                    self.bit_buf = bit_buf;
                    self.bit_count = (self.bit_count - len as i32) & 7;
                    return h
                        .symbol
                        .get(index + (code - first) as usize)
                        .copied()
                        .map(i32::from);
                }
                index += count as usize;
                first = (first + count) << 1;
                code <<= 1;
                len += 1;
            }
            left = (MAX_BITS + 1) as i32 - len as i32;
            if left == 0 {
                return None;
            }
            let byte = *self.input.get(self.pos)?;
            self.pos += 1;
            bit_buf = i32::from(byte);
            if left > 8 {
                left = 8;
            }
        }
    }
}

/// Longueurs compactées des codes (`blast.c:298-308`).
const LIT_LEN: &[u8] = &[
    11, 124, 8, 7, 28, 7, 188, 13, 76, 4, 10, 8, 12, 10, 12, 10, 8, 23, 8, 9, 7, 6, 7, 8, 7, 6, 55,
    8, 23, 24, 12, 11, 7, 9, 11, 12, 6, 7, 22, 5, 7, 24, 6, 11, 9, 6, 7, 22, 7, 11, 38, 7, 9, 8,
    25, 11, 8, 11, 9, 12, 8, 12, 5, 38, 5, 38, 5, 11, 7, 5, 6, 21, 6, 10, 53, 8, 7, 24, 10, 27, 44,
    253, 253, 253, 252, 252, 252, 13, 12, 45, 12, 45, 12, 61, 12, 45, 44, 173,
];
const LEN_LEN: &[u8] = &[2, 35, 36, 53, 38, 23];
const DIST_LEN: &[u8] = &[2, 20, 53, 230, 247, 151, 248];
/// Base des codes de longueur (`blast.c:309-312`).
const BASE: [i32; 16] = [3, 2, 4, 5, 6, 7, 8, 9, 10, 12, 16, 24, 40, 72, 136, 264];
const EXTRA: [i32; 16] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8];

/// Décompresse un flux PKWare DCL (`blast.c:281-379`).
pub fn blast(input: &[u8]) -> Option<Vec<u8>> {
    let lit_code = construct(LIT_LEN)?;
    let len_code = construct(LEN_LEN)?;
    let dist_code = construct(DIST_LEN)?;
    let mut state = State {
        input,
        pos: 0,
        bit_buf: 0,
        bit_count: 0,
        out: Vec::new(),
        first: true,
    };
    let lit = state.bits(8)?;
    if lit > 1 {
        return None;
    }
    let dict = state.bits(8)?;
    if !(4..=6).contains(&dict) {
        return None;
    }
    loop {
        if state.bits(1)? == 1 {
            let symbol = state.decode(&len_code)?;
            let mut len =
                BASE.get(symbol as usize).copied()? + state.bits(EXTRA[symbol as usize])?;
            if len == 519 {
                break;
            }
            let shift = if len == 2 { 2 } else { dict } as u32;
            let symbol = state.decode(&dist_code)?;
            let dist = ((symbol as u32) << shift) + state.bits(shift as i32)? as u32 + 1;
            if state.first && dist as usize > state.out.len() {
                return None;
            }
            if len as usize > MAX_DECODED_BLOCK.saturating_sub(state.out.len()) {
                return None;
            }
            while len > 0 {
                let byte = *state.out.get(state.out.len() - dist as usize)?;
                state.out.push(byte);
                len -= 1;
            }
        } else {
            let symbol = if lit == 1 {
                state.decode(&lit_code)?
            } else {
                state.bits(8)?
            };
            if state.out.len() >= MAX_DECODED_BLOCK {
                return None;
            }
            state.out.push(symbol as u8);
        }
        if state.out.len() >= 4096 {
            state.first = false;
        }
    }
    Some(state.out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blast_decompresses_the_reference_example() {
        // `blast.c:8-17` : « AIAIAIAIAIAIA ».
        let input = [0x00, 0x04, 0x82, 0x24, 0x25, 0x8f, 0x80, 0x7f];
        assert_eq!(blast(&input).as_deref(), Some(&b"AIAIAIAIAIAIA"[..]));
    }

    #[test]
    fn rejects_invalid_dictionary() {
        assert!(blast(&[0, 3, 0]).is_none());
    }
}
