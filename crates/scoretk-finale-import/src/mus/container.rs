// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `src/container/mus_container.cpp` de finale-mus-reader,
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

//! Conteneur `.mus` : reconnaissance par signature, blocs typés et zlib.
//!
//! Référence : `finale-mus-reader/src/container/mus_container.cpp` (MIT) :
//! `recognize` (l. 536-567), `statedByteOrder` (l. 431-440),
//! `tryUncompressed` (l. 170-214), `tryCompressed` (l. 235-341) et
//! `poolOfBlock` (l. 466-487). L'ère DCL (2001-2006) est reconnue mais son
//! décompresseur PKWARE (`blast`) n'est pas porté.

use std::io::Read;

use flate2::read::ZlibDecoder;

use crate::{Error, Result};

/// Famille de conteneur du `.mus` (`mus_container.cpp:18-28`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Epoch {
    /// Finale 1.x-2.6, bannière `Finale(TM)` et pools chaînés.
    CodaBanner,
    /// Finale 3.x-2000, quatre pools non compressés.
    Uncompressed,
    /// Finale 2001-2006, blocs DCL (non portés).
    Dcl,
    /// Finale 2007-2012, blocs zlib.
    Zlib,
}

/// Verdict de la reconnaissance du contenu (`mus_container.cpp:503-567`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MusRecognition {
    /// Aucune signature Finale.
    NotFinale,
    /// Partition binaire exploitable (sous réserve de l'ère).
    Candidate,
    /// Fichier Finale mais pas une partition (ETF, musx, leçon…).
    FinaleNonScore,
    /// Signature finale mais blocs tronqués ou incohérents.
    Damaged,
}

/// Octets de la signature des ères signées (`mus_container.cpp:395-399`).
const SIGNATURE: &[u8; 19] = b"ENIGMA BINARY FILE\0";
/// Décalage du drapeau d'ordre des octets (`mus_container.cpp:47-48`).
const HEADER_FLAGS: usize = 0x62;
/// Décalage de la taille d'en-tête (`mus_container.cpp:36-41`).
const BODY_OFFSET: usize = 0x60;
/// Taille d'en-tête habituelle (`mus_container.cpp:34`).
const DEFAULT_BODY_OFFSET: usize = 0x200;
/// Bit « big-endian » du drapeau (`mus_container.cpp:48`).
const BIG_ENDIAN_FLAG: u8 = 0x01;
/// Taille maximale d'un bloc décompressé (`mus_container.cpp:55`).
pub(crate) const MAX_DECODED_BLOCK: usize = 64 * 1024 * 1024;

/// Ordre des octets déclaré par l'en-tête.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ByteOrder {
    Little,
    Big,
}

/// Un bloc typé déjà décodé.
#[derive(Clone, Debug)]
pub struct Block {
    /// Numéro de type du bloc (`0x001a`, `0x0016`…).
    pub kind: u16,
    /// Charge utile décompressée, sans l'en-tête ni le CRC.
    pub data: Vec<u8>,
}

/// Conteneur reconnu et décodé.
#[derive(Clone, Debug)]
pub struct Container {
    /// Famille de format.
    pub epoch: Epoch,
    /// Ordre des octets déclaré.
    pub byte_order: ByteOrder,
    /// Blocs utiles, dans l'ordre du fichier.
    pub blocks: Vec<Block>,
    /// Région de texte des fichiers à bannière Coda (`mus_container.cpp:343-393`).
    pub text_region: Vec<u8>,
}

/// Lit un entier de 16 bits dans l'ordre déclaré (`mus_container.cpp:57-63`).
pub fn read_u16(bytes: &[u8], order: ByteOrder) -> Option<u16> {
    let pair = bytes.get(..2)?;
    Some(match order {
        ByteOrder::Big => u16::from_be_bytes([pair[0], pair[1]]),
        ByteOrder::Little => u16::from_le_bytes([pair[0], pair[1]]),
    })
}

/// Lit un entier de 32 bits dans l'ordre déclaré (`mus_container.cpp:65-73`).
pub fn read_u32(bytes: &[u8], order: ByteOrder) -> Option<u32> {
    let quad = bytes.get(..4)?;
    Some(match order {
        ByteOrder::Big => u32::from_be_bytes([quad[0], quad[1], quad[2], quad[3]]),
        ByteOrder::Little => u32::from_le_bytes([quad[0], quad[1], quad[2], quad[3]]),
    })
}

/// Décalage du corps déclaré par l'en-tête, avec repli sur 0x200
/// (`mus_container.cpp:77-84`).
fn body_offset(bytes: &[u8], order: ByteOrder) -> usize {
    let Some(field) = bytes.get(BODY_OFFSET..BODY_OFFSET + 2) else {
        return DEFAULT_BODY_OFFSET;
    };
    match read_u16(field, order) {
        Some(value) if value as usize >= DEFAULT_BODY_OFFSET && (value as usize) < bytes.len() => {
            value as usize
        }
        _ => DEFAULT_BODY_OFFSET,
    }
}

/// Ordre des octets déclaré (`mus_container.cpp:431-440`).
fn stated_byte_order(bytes: &[u8]) -> Option<ByteOrder> {
    let flags = *bytes.get(HEADER_FLAGS)?;
    Some(if flags & BIG_ENDIAN_FLAG != 0 {
        ByteOrder::Big
    } else {
        ByteOrder::Little
    })
}

/// Famille d'un type de bloc (`mus_container.cpp:457-487`). Un bit par pool.
fn pool_of(kind: u16) -> u8 {
    match kind {
        0x0001 | 0x000f | 0x0014 | 0x0018 | 0x001a => 1,
        0x0002 | 0x0010 | 0x0015 | 0x0019 | 0x001b => 2,
        0x0003 | 0x0011 | 0x0016 => 4,
        0x0004 | 0x0012 | 0x0017 => 8,
        _ => 0,
    }
}

/// Ère nommée par le bloc « others » (`mus_container.cpp:489-496`).
fn epoch_of(kind: u16) -> Epoch {
    match kind {
        0x0001 => Epoch::Uncompressed,
        0x000f => Epoch::Dcl,
        _ => Epoch::Zlib,
    }
}

/// Parcours des en-têtes de blocs, sans lire les charges utiles
/// (`mus_container.cpp:503-532`).
fn walk_blocks(bytes: &[u8], order: ByteOrder) -> Option<(u8, Option<Epoch>)> {
    let mut offset = body_offset(bytes, order);
    let mut pools = 0u8;
    let mut epoch = None;
    while offset < bytes.len() {
        let Some(header) = bytes.get(offset..offset + 6) else {
            break;
        };
        let Some(kind) = read_u16(&header[..2], order) else {
            break;
        };
        if kind == 0xffff {
            break;
        }
        let Some(length) = read_u32(&header[2..6], order) else {
            break;
        };
        let length = length as usize;
        if length < 6 || length > bytes.len() - offset {
            return None;
        }
        let pool = pool_of(kind);
        if pool == 1 && epoch.is_none() {
            epoch = Some(epoch_of(kind));
        }
        pools |= pool;
        offset += length;
    }
    Some((pools, epoch))
}

/// Préfixe d'une bannière des versions 1.x-2.6 (`mus_container.cpp:401-403`,
/// `product_banner.cpp`). Ces fichiers sont reconnus comme partitions mais
/// leur cadrage n'est pas porté.
fn is_coda_banner(bytes: &[u8]) -> bool {
    bytes.starts_with(b"Finale(TM)")
        || (bytes.starts_with(b"Finale") && bytes.get(6) == Some(&0xAA))
}

/// Reconnaît un `.mus` par son contenu (`mus_container.cpp:536-567`).
pub fn recognize_mus(bytes: &[u8]) -> MusRecognition {
    if bytes.starts_with(SIGNATURE) {
        let Some(order) = stated_byte_order(bytes) else {
            return MusRecognition::Damaged;
        };
        return match walk_blocks(bytes, order) {
            Some((0b1111, _)) => MusRecognition::Candidate,
            Some(_) => MusRecognition::FinaleNonScore,
            None => MusRecognition::Damaged,
        };
    }
    if is_coda_banner(bytes) {
        let order = ByteOrder::Little;
        let Some(prologue) = bytes.get(DEFAULT_BODY_OFFSET + 4..DEFAULT_BODY_OFFSET + 8) else {
            return MusRecognition::Damaged;
        };
        return if read_u32(prologue, order) == Some(DEFAULT_BODY_OFFSET as u32)
            || read_u32(prologue, ByteOrder::Big) == Some(DEFAULT_BODY_OFFSET as u32)
        {
            MusRecognition::Candidate
        } else {
            MusRecognition::Damaged
        };
    }
    for prefix in [
        &b"ENIGMA TRANSPORTABLE FILE"[..],
        &b"ENIGMA t"[..],
        &b"[Lesson "[..],
        &b"FINALE PERFORMANCE ASSESSMENT"[..],
    ] {
        if bytes.starts_with(prefix) {
            return MusRecognition::FinaleNonScore;
        }
    }
    if bytes.starts_with(b"PK") {
        return MusRecognition::FinaleNonScore;
    }
    MusRecognition::NotFinale
}

/// CRC-32 (polynôme réciproque 0xedb88320), comme `crc32` de zlib
/// (`mus_container.cpp:161-168`).
pub fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320u32 & (crc & 1).wrapping_neg());
        }
    }
    !crc
}

/// Décompresse un bloc zlib, avec plafond de taille
/// (`mus_container.cpp:128-159`).
fn inflate_zlib(compressed: &[u8]) -> Option<Vec<u8>> {
    let mut output = Vec::new();
    let mut decoder = ZlibDecoder::new(compressed).take(MAX_DECODED_BLOCK as u64 + 1);
    decoder.read_to_end(&mut output).ok()?;
    if output.len() > MAX_DECODED_BLOCK {
        return None;
    }
    Some(output)
}

/// Vrai pour les types dont la charge utile est compressée
/// (`mus_container.cpp:225-233`).
fn is_compressed(kind: u16, dcl: bool) -> bool {
    if dcl {
        (0x000f..=0x0012).contains(&kind)
    } else {
        matches!(kind, 0x0016 | 0x0017 | 0x001a | 0x001b)
    }
}

/// Décode les blocs d'un `.mus` reconnu (`mus_container.cpp:569-595`).
pub fn parse_container(bytes: &[u8]) -> Result<Container> {
    match recognize_mus(bytes) {
        MusRecognition::NotFinale | MusRecognition::FinaleNonScore => {
            return Err(Error::InvalidDocument("pas une partition .mus".to_owned()))
        }
        MusRecognition::Damaged => {
            return Err(Error::Decode(
                "blocs .mus tronqués ou incohérents".to_owned(),
            ))
        }
        MusRecognition::Candidate => {}
    }
    if is_coda_banner(bytes) {
        return parse_coda_container(bytes);
    }
    let order = stated_byte_order(bytes)
        .ok_or_else(|| Error::Decode("ordre des octets absent de l'en-tête".to_owned()))?;
    let (pools, epoch) = walk_blocks(bytes, order)
        .ok_or_else(|| Error::Decode("blocs .mus invalides".to_owned()))?;
    if pools != 0b1111 {
        return Err(Error::Decode("pools .mus incomplets".to_owned()));
    }
    let epoch = epoch.ok_or_else(|| Error::Decode("ère .mus inconnue".to_owned()))?;
    if epoch == Epoch::CodaBanner {
        return Err(Error::UnsupportedVersion(
            "Finale 1.x-2.6 (bannière Coda)".to_owned(),
        ));
    }
    let dcl = epoch == Epoch::Dcl;
    let mut offset = body_offset(bytes, order);
    let mut blocks = Vec::new();
    while offset < bytes.len() {
        let Some(header) = bytes.get(offset..offset + 6) else {
            break;
        };
        let Some(kind) = read_u16(&header[..2], order) else {
            break;
        };
        if kind == 0xffff {
            break;
        }
        let Some(length) = read_u32(&header[2..6], order) else {
            break;
        };
        let length = length as usize;
        if length < 6 || length > bytes.len() - offset {
            return Err(Error::Decode("longueur de bloc .mus invalide".to_owned()));
        }
        if length == 6 {
            blocks.push(Block {
                kind,
                data: Vec::new(),
            });
            offset += length;
            continue;
        }
        let payload = &bytes[offset + 6..offset + length];
        let data = if is_compressed(kind, dcl) {
            if payload.len() < 4 {
                return Err(Error::Decode("bloc .mus sans CRC".to_owned()));
            }
            let expected = read_u32(&payload[..4], order)
                .ok_or_else(|| Error::Decode("CRC .mus illisible".to_owned()))?;
            let decoded = if dcl {
                super::dcl::blast(&payload[4..])
                    .ok_or_else(|| Error::Decode("décompression DCL .mus impossible".to_owned()))?
            } else {
                inflate_zlib(&payload[4..])
                    .ok_or_else(|| Error::Decode("décompression zlib .mus impossible".to_owned()))?
            };
            if crc32(&decoded) != expected {
                return Err(Error::Decode("CRC .mus invalide".to_owned()));
            }
            decoded
        } else {
            payload.to_vec()
        };
        blocks.push(Block { kind, data });
        offset += length;
    }
    Ok(Container {
        epoch,
        byte_order: order,
        blocks,
        text_region: Vec::new(),
    })
}

/// Chaîne de pools de l'ère Coda (`mus_container.cpp:349-393`) : chaque
/// prologue de huit octets porte un nombre de pages de 512 octets et leur
/// taille. Ce qui suit le dernier pool est la région de texte.
fn parse_coda_container(bytes: &[u8]) -> Result<Container> {
    let order = coda_byte_order(bytes)
        .ok_or_else(|| Error::Decode("ordre des octets Coda introuvable".to_owned()))?;
    let mut blocks = Vec::new();
    let mut offset = DEFAULT_BODY_OFFSET;
    let mut kind = 1u16;
    while offset + 8 <= bytes.len() {
        let pages = read_u32(&bytes[offset..offset + 4], order).unwrap_or(0) as usize;
        let page_size = read_u32(&bytes[offset + 4..offset + 8], order).unwrap_or(0);
        if page_size != DEFAULT_BODY_OFFSET as u32 {
            break;
        }
        let body = offset + 8;
        let span = pages * DEFAULT_BODY_OFFSET;
        if span > MAX_DECODED_BLOCK || body + span > bytes.len() {
            break;
        }
        blocks.push(Block {
            kind,
            data: bytes[body..body + span].to_vec(),
        });
        offset = body + span;
        kind += 1;
    }
    Ok(Container {
        epoch: Epoch::CodaBanner,
        byte_order: order,
        blocks,
        text_region: bytes.get(offset..).unwrap_or_default().to_vec(),
    })
}

/// L'ordre d'une bannière Coda se lit dans la taille de page du premier
/// prologue (`mus_container.cpp:415-427`).
fn coda_byte_order(bytes: &[u8]) -> Option<ByteOrder> {
    let field = bytes.get(DEFAULT_BODY_OFFSET + 4..DEFAULT_BODY_OFFSET + 8)?;
    if read_u32(field, ByteOrder::Little) == Some(DEFAULT_BODY_OFFSET as u32) {
        return Some(ByteOrder::Little);
    }
    if read_u32(field, ByteOrder::Big) == Some(DEFAULT_BODY_OFFSET as u32) {
        return Some(ByteOrder::Big);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32_of_empty_is_zero() {
        assert_eq!(crc32(b""), 0);
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
    }

    #[test]
    fn signature_without_four_pools_is_not_a_score() {
        let mut bytes = vec![0u8; 0x200 + 6];
        bytes[..19].copy_from_slice(SIGNATURE);
        bytes[BODY_OFFSET..BODY_OFFSET + 2].copy_from_slice(&(0x200u16).to_le_bytes());
        // Un seul pool : c'est un fichier Finale mais pas une partition.
        bytes[0x200..0x202].copy_from_slice(&1u16.to_le_bytes());
        bytes[0x202..0x206].copy_from_slice(&6u32.to_le_bytes());
        assert_eq!(recognize_mus(&bytes), MusRecognition::FinaleNonScore);
    }
}
