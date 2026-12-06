// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `src/records/legacy_record_index.cpp` de finale-mus-reader,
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

//! Index des enregistrements `.mus` normalisés.
//!
//! Référence : `legacy_record_index.cpp` (MIT), `decodeRows` (l. 121-162),
//! `decodeClassRecords` (l. 230-290) et `LegacyRecordIndex::build`
//! (l. 443-504). Les enregistrements de partie sont ignorés : le lecteur ne
//! construit que la partition de score, comme les extraits d'EnigmaXML que
//! consomme `read_musx`.

use super::container::{read_u16, read_u32, ByteOrder, Container, Epoch};

/// Une ligne normalisée (`legacy_record_index.h:54-89`), limitée aux champs
/// dont le projectionniste a besoin.
#[derive(Clone, Debug)]
pub struct Row {
    /// Identifiant : deux caractères empaquetés avant 2007, classe sinon.
    pub tag: u16,
    /// Premier comparateur (portée, mesure, numéro d'entrée…).
    pub cmper1: u16,
    /// Second comparateur (mesure d'un détail, numéro bas d'une entrée…).
    pub cmper2: u16,
    /// Mots 16 bits de la charge utile, dans l'ordre logique.
    pub words: Vec<u16>,
    /// Octets bruts de la charge utile (les champs de texte ne sont pas des mots).
    pub payload: Vec<u8>,
}

/// Une entrée musicale : 38 octets (`legacy_record_index.h:174-180`).
#[derive(Clone, Debug)]
pub struct EntryRow {
    /// Les octets de l'entrée (38 pour les ères signées, 32 pour Coda).
    pub bytes: Vec<u8>,
    /// Numéro d'entrée, lu dans la ligne ou déduit de sa position.
    pub number: u32,
}

/// Index complet d'un fichier `.mus`.
#[derive(Clone, Debug)]
pub struct Index {
    /// Enregistrements « others » du score.
    pub others: Vec<Row>,
    /// Enregistrements « details » du score.
    pub details: Vec<Row>,
    /// Lignes d'entrées musicales.
    pub entries: Vec<EntryRow>,
    /// Flux de texte `^motif(n) … ^end` (`legacy_record_index.h:215-225`).
    pub texts: Vec<u8>,
}

impl Index {
    /// Toutes les lignes d'une famille, dans l'ordre du fichier.
    pub fn others(&self, tag: u16) -> impl Iterator<Item = &Row> {
        self.others.iter().filter(move |row| row.tag == tag)
    }

    /// Une ligne d'une famille, par premier comparateur.
    pub fn other(&self, tag: u16, cmper: u16) -> Option<&Row> {
        self.others(tag).find(|row| row.cmper1 == cmper)
    }

    /// Toutes les lignes de détail d'une famille.
    pub fn details(&self, tag: u16) -> impl Iterator<Item = &Row> {
        self.details.iter().filter(move |row| row.tag == tag)
    }

    /// Nombre d'entrées musicales.
    pub fn entry_count(&self) -> usize {
        self.entries.len()
    }
}

/// Empaquette deux caractères dans l'ordre logique (`legacy_record_index.h:31-34`).
pub fn pack_tag(text: &[u8; 2]) -> u16 {
    u16::from_be_bytes(*text)
}

/// Décode les lignes à largeur fixe d'une ère antérieure à 2007
/// (`legacy_record_index.cpp:121-162`).
fn decode_fixed_rows(block: &[u8], order: ByteOrder, detail: bool) -> Vec<Row> {
    let mut rows = Vec::new();
    for chunk in block.as_chunks::<16>().0 {
        let cmper1 = read_u16(&chunk[0..2], order).unwrap_or(0);
        let tag_offset = if detail { 4 } else { 2 };
        let cmper2 = if detail {
            read_u16(&chunk[2..4], order).unwrap_or(0)
        } else {
            0
        };
        let tag = if order == ByteOrder::Big {
            pack_tag(&[chunk[tag_offset], chunk[tag_offset + 1]])
        } else {
            pack_tag(&[chunk[tag_offset + 1], chunk[tag_offset]])
        };
        let count = if detail { 5 } else { 6 };
        let payload = chunk[tag_offset + 2..tag_offset + 2 + count * 2].to_vec();
        let words = payload
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| read_u16(pair, order).unwrap_or(0))
            .collect();
        rows.push(Row {
            tag,
            cmper1,
            cmper2,
            words,
            payload,
        });
    }
    rows
}

/// Décode les enregistrements de classe de l'ère zlib
/// (`legacy_record_index.cpp:230-290`).
fn decode_class_records(block: &[u8], order: ByteOrder, detail: bool) -> Vec<Row> {
    let header_size = if detail { 12 } else { 10 };
    let mut rows = Vec::new();
    let mut offset = 0usize;
    while offset + header_size <= block.len() {
        let header = &block[offset..offset + header_size];
        let Some(tag) = read_u16(&header[0..2], order) else {
            break;
        };
        let Some(length) = read_u32(&header[header_size - 4..header_size], order) else {
            break;
        };
        let length = length as usize;
        if tag == 0 || length > block.len() - offset - header_size {
            break;
        }
        let body_start = offset + header_size;
        let mask_length_offset = body_start + length;
        let Some(mask_length) = read_u32(
            block
                .get(mask_length_offset..mask_length_offset + 4)
                .unwrap_or(&[]),
            order,
        ) else {
            break;
        };
        let mask_length = mask_length as usize;
        let mask_offset = mask_length_offset + 4;
        if (mask_length != 0 && mask_length != length)
            || mask_length > block.len().saturating_sub(mask_offset)
        {
            break;
        }
        let cmper1 = read_u16(&header[2..4], order).unwrap_or(0);
        let (cmper2, part_id) = if detail {
            (
                read_u16(&header[4..6], order).unwrap_or(0),
                read_u16(&header[6..8], order).unwrap_or(0),
            )
        } else {
            (0, read_u16(&header[4..6], order).unwrap_or(0))
        };
        // Les enregistrements de partie (masqués ou non) ne décrivent pas la
        // partition de score ; `read_musx` ne lit que celle-ci.
        if part_id == 0 {
            let payload = block[body_start..body_start + length].to_vec();
            let words = payload
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| read_u16(pair, order).unwrap_or(0))
                .collect();
            rows.push(Row {
                tag,
                cmper1,
                cmper2,
                words,
                payload,
            });
        }
        offset = mask_offset + mask_length;
    }
    rows
}

/// Construit l'index (`legacy_record_index.cpp:443-504`).
pub fn build_index(container: &Container) -> Index {
    let order = container.byte_order;
    let block_data = |kind: u16| -> Vec<u8> {
        let mut result = Vec::new();
        for block in &container.blocks {
            if block.kind == kind {
                result.extend_from_slice(&block.data);
            }
        }
        result
    };

    let (others_kind, details_kind, entries_kind, texts_kind) = match container.epoch {
        Epoch::Uncompressed => (0x0001, 0x0002, 0x0003, 0x0004),
        Epoch::Zlib => (0x001a, 0x001b, 0x0016, 0x0017),
        Epoch::Dcl => (0x000f, 0x0010, 0x0011, 0x0012),
        Epoch::CodaBanner => (0x0001, 0x0002, 0x0003, 0x0004),
    };
    let class_records = container.epoch == Epoch::Zlib;
    let (others, details) = if class_records {
        (
            decode_class_records(&block_data(others_kind), order, false),
            decode_class_records(&block_data(details_kind), order, true),
        )
    } else {
        (
            decode_fixed_rows(&block_data(others_kind), order, false),
            decode_fixed_rows(&block_data(details_kind), order, true),
        )
    };
    let entry_bytes = block_data(entries_kind);
    let coda = container.epoch == Epoch::CodaBanner;
    let row_size = if coda { 32 } else { 38 };
    let entries = entry_bytes
        .chunks(row_size)
        .filter(|chunk| chunk.len() == row_size)
        .enumerate()
        .map(|(index, chunk)| {
            let number = if coda {
                index as u32
            } else {
                read_u32(&chunk[0..4], order).unwrap_or(0)
            };
            EntryRow {
                bytes: chunk.to_vec(),
                number,
            }
        })
        .collect();
    let mut texts = block_data(texts_kind);
    if coda && texts.is_empty() {
        texts = container.text_region.clone();
    }
    Index {
        others,
        details,
        entries,
        texts,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_are_repacked_in_logical_order() {
        assert_eq!(pack_tag(b"GF"), 0x4746);
    }
}

#[cfg(test)]
mod debug_tests {
    use super::*;
    use crate::mus::container::parse_container;

    #[test]
    fn dump_tuplet_rows() {
        let bytes = include_bytes!("../../tests/data/legacy-mus/F263-beatchart.mus");
        let c = parse_container(bytes).unwrap();
        let idx = build_index(&c);
        for row in idx.details(0x5450).chain(idx.details(0x0430)) {
            println!(
                "TP cmper {} {} words {:?}",
                row.cmper1, row.cmper2, row.words
            );
        }
    }
}
