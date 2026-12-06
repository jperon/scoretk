// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Fichier de test original : construit un `.mus` binaire de l'ère zlib en
// mémoire, d'après les tables de `finale-mus-reader` (MIT, Copyright (C) 2026
// Robert G. Patterson, <https://github.com/openmusx/finale-mus-reader>).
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

mod common;

use std::io::Write;

use flate2::write::ZlibEncoder;
use flate2::Compression;
use scoretk_core::model::{ChordRestKind, SegmentType};
use scoretk_finale_import::read_mus;

fn u16le(value: u16) -> [u8; 2] {
    value.to_le_bytes()
}

fn u32le(value: u32) -> [u8; 4] {
    value.to_le_bytes()
}

/// CRC-32 téléchargé dans les blocs de l'ère zlib (poly 0xedb88320).
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320u32 & (crc & 1).wrapping_neg());
        }
    }
    !crc
}

/// Un bloc typé zlib : type (2), longueur (4), CRC (4), flux zlib.
fn zlib_block(kind: u16, payload: &[u8]) -> Vec<u8> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(payload).unwrap();
    let compressed = encoder.finish().unwrap();
    let mut block = Vec::new();
    block.extend_from_slice(&u16le(kind));
    block.extend_from_slice(&u32le((10 + compressed.len()) as u32));
    block.extend_from_slice(&u32le(crc32(payload)));
    block.extend_from_slice(&compressed);
    block
}

/// Un enregistrement de classe (ère 2007+) : classe, cmper1, partie, longueur,
/// charge utile, puis la longueur du masque (zéro ici).
fn other_record(class: u16, cmper: u16, words: &[u16]) -> Vec<u8> {
    let mut record = Vec::new();
    record.extend_from_slice(&u16le(class));
    record.extend_from_slice(&u16le(cmper));
    record.extend_from_slice(&u16le(0)); // partie 0 = score
    record.extend_from_slice(&u32le((words.len() * 2) as u32));
    for word in words {
        record.extend_from_slice(&u16le(*word));
    }
    record.extend_from_slice(&u32le(0)); // pas de masque
    record
}

/// Un enregistrement de détail : classe, cmper1, cmper2, partie, longueur,
/// charge utile, longueur du masque.
fn detail_record(class: u16, cmper1: u16, cmper2: u16, words: &[u16]) -> Vec<u8> {
    let mut record = Vec::new();
    record.extend_from_slice(&u16le(class));
    record.extend_from_slice(&u16le(cmper1));
    record.extend_from_slice(&u16le(cmper2));
    record.extend_from_slice(&u16le(0));
    record.extend_from_slice(&u32le((words.len() * 2) as u32));
    for word in words {
        record.extend_from_slice(&u16le(*word));
    }
    record.extend_from_slice(&u32le(0));
    record
}

/// Une entrée de 38 octets (`src/import/entries/entry.cpp:382-481`).
fn entry(number: u32, duration: u16, is_note: bool, tcd: u16) -> [u8; 38] {
    let mut row = [0u8; 38];
    row[0..4].copy_from_slice(&u32le(number));
    row[6..10].copy_from_slice(&u32le(if number == 1 { 0 } else { number - 1 }));
    row[10..14].copy_from_slice(&u32le(0)); // `next` est relu depuis la table plus tard
    row[14..16].copy_from_slice(&u16le(duration));
    let flags = 0x8000_0000u32 | if is_note { 0x4000_0000 } else { 0 };
    row[18..22].copy_from_slice(&u32le(flags));
    row[24..26].copy_from_slice(&u16le(if is_note { 1 } else { 0 }));
    if is_note {
        row[26..28].copy_from_slice(&u16le(tcd));
        row[28..32].copy_from_slice(&u32le(0x8000_0000));
    }
    row
}

/// Deux mesures 4/4, une portée, une note (do4), une parole et une nuance.
pub fn synthetic_mus() -> Vec<u8> {
    let mut staff = vec![0u16; 18];
    staff[8] = 5; // `bottomStaffLinesSlot`
    staff[15] = 1; // `fullNameSlot`
    staff[16] = 2; // `abbrvNameSlot`

    let mut measure = vec![0u16; 13];
    measure[0] = 600; // largeur
    measure[1] = 256; // clé de do (0 quintes)
    measure[2] = 4; // `beats`
    measure[3] = 1024; // `divbeat`
    measure[5] = 1 << 4; // barre normale
    measure[8] = 15 << 4; // barre gauche par défaut

    // `frame.cpp:37-51` : trois paires de 32 bits, marqueur nul.
    let mut frame1 = [0u8; 12];
    frame1[0..4].copy_from_slice(&u32le(1));
    frame1[4..8].copy_from_slice(&u32le(1));
    let mut frame2 = [0u8; 12];
    frame2[0..4].copy_from_slice(&u32le(2));
    frame2[4..8].copy_from_slice(&u32le(2));

    let mut others = Vec::new();
    others.extend(other_record(0x00e7, 1, &staff)); // staffSpec
    others.extend(other_record(0x00b0, 1, &measure)); // measSpec
    others.extend(other_record(0x00b0, 2, &measure));
    others.extend(other_record(0x0092, 1, &words_from_bytes(&frame1)));
    others.extend(other_record(0x0092, 2, &words_from_bytes(&frame2)));

    // `gframe_hold.cpp:47-59,124-126` : clé, drapeaux, pourcentage, puis
    // quatre numéros de frame.
    let gf = [0u16, 0, 75, 1, 0, 0, 0];
    let mut details = Vec::new();
    details.extend(detail_record(0x0414, 1, 1, &gf));
    details.extend(detail_record(0x0414, 1, 2, &[0, 0, 75, 2, 0, 0, 0]));
    // `lyric_details.cpp:80-84` : (numéro de couplet, syllabe, …).
    details.extend(detail_record(0x041a, 0, 1, &[1, 1, 0, 0, 0]));

    let mut entries = Vec::new();
    let mut first = entry(1, 1024, true, 0);
    first[10..14].copy_from_slice(&u32le(2));
    let mut second = entry(2, 2048, false, 0);
    second[6..10].copy_from_slice(&u32le(1));
    entries.extend_from_slice(&first);
    entries.extend_from_slice(&second);

    let texts = b"^fileInfo(1)Test Finale^end^fileInfo(2)Test Composer^end\
                  ^block(1)Violin^end^block(2)Vln^end\
                  ^verse(1)Hel-lo^end^expression(1)mf^end";

    let mut bytes = vec![0u8; 0x200];
    bytes[..19].copy_from_slice(b"ENIGMA BINARY FILE\0");
    bytes[0x60..0x62].copy_from_slice(&u16le(0x200));
    bytes[0x62] = 0; // little-endian
    bytes.extend(zlib_block(0x001a, &others));
    bytes.extend(zlib_block(0x001b, &details));
    bytes.extend(zlib_block(0x0016, &entries));
    bytes.extend(zlib_block(0x0017, texts));
    bytes
}

fn words_from_bytes(bytes: &[u8]) -> Vec<u16> {
    bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect()
}

#[test]
fn legacy_binary_is_recognized_by_signature() {
    let bytes = synthetic_mus();
    assert_eq!(
        scoretk_finale_import::recognize_mus(&bytes),
        scoretk_finale_import::MusRecognition::Candidate
    );
    assert_ne!(
        scoretk_finale_import::recognize_mus(&bytes[..100]),
        scoretk_finale_import::MusRecognition::Candidate
    );
    assert_eq!(
        scoretk_finale_import::recognize_mus(b"unrelated bytes"),
        scoretk_finale_import::MusRecognition::NotFinale
    );
}

#[test]
fn reads_two_measures_notes_and_lyrics_from_a_legacy_mus() {
    let score = read_mus(&synthetic_mus()).unwrap();
    assert_eq!(score.metadata.work_title, "Test Finale");
    assert_eq!(score.metadata.composer, "Test Composer");
    assert_eq!(score.parts.len(), 1);
    assert_eq!(score.parts[0].long_name, "Violin");
    assert_eq!(score.staves.len(), 1);
    assert_eq!(score.measures.len(), 2);
    assert_eq!(score.notes.len(), 1);
    assert_eq!(score.notes[0].pitch, 60);

    let first = score.measures[0]
        .segments_of_type(SegmentType::ChordRest)
        .next()
        .unwrap();
    let track = scoretk_core::model::Track::new(score.staves[0].id, 0);
    let chord = first.chord_rest(track).unwrap();
    assert_eq!(chord.lyrics.len(), 1);
    assert_eq!(chord.lyrics[0].text, "Hel");
    match &chord.kind {
        ChordRestKind::Chord(value) => assert_eq!(value.notes.len(), 1),
        ChordRestKind::Rest(_) => panic!("attendu un accord"),
    }
}

#[test]
fn rejects_truncated_and_foreign_input() {
    let bytes = synthetic_mus();
    assert!(read_mus(&bytes[..bytes.len() / 2]).is_err());
    assert!(read_mus(b"not a Finale file").is_err());
}

#[test]
fn reads_real_corpus_when_available() {
    let Ok(path) = std::env::var("SCORETK_MUS_CORPUS") else {
        return;
    };
    let bytes = std::fs::read(path).unwrap();
    let score = read_mus(&bytes).unwrap();
    println!(
        "parts={} staves={} measures={} notes={}",
        score.parts.len(),
        score.staves.len(),
        score.measures.len(),
        score.notes.len()
    );
    assert!(!score.parts.is_empty());
    assert!(!score.measures.is_empty());
}

#[test]
fn legacy_and_finale_converted_scores_have_the_same_musical_counts() {
    let (Ok(path), Ok(reference)) = (
        std::env::var("SCORETK_MUS_CORPUS"),
        std::env::var("SCORETK_MUS_REFERENCE"),
    ) else {
        return;
    };
    let legacy = read_mus(&std::fs::read(path).unwrap()).unwrap();
    let converted = scoretk_finale_import::read_musx(&std::fs::read(reference).unwrap()).unwrap();
    println!(
        "legacy: parts={} staves={} measures={} notes={} lyrics={}",
        legacy.parts.len(),
        legacy.staves.len(),
        legacy.measures.len(),
        legacy.notes.len(),
        lyric_count(&legacy),
    );
    println!(
        "Finale: parts={} staves={} measures={} notes={} lyrics={}",
        converted.parts.len(),
        converted.staves.len(),
        converted.measures.len(),
        converted.notes.len(),
        lyric_count(&converted),
    );
    fn lyric_count(score: &scoretk_core::model::Score) -> usize {
        score
            .measures
            .iter()
            .flat_map(|measure| measure.segments_of_type(SegmentType::ChordRest))
            .filter_map(|segment| {
                segment.chord_rest(scoretk_core::model::Track::new(score.staves[0].id, 0))
            })
            .map(|chord| chord.lyrics.len())
            .sum()
    }
    assert_eq!(legacy.measures.len(), converted.measures.len());
    assert_eq!(legacy.notes.len(), converted.notes.len());
    assert_eq!(lyric_count(&legacy), lyric_count(&converted));
}

/// Noms des paires versionnées `.mus` / `.musx` utilisées comme oracle.
pub const VERSIONED_FIXTURES: &[&str] = &[
    "F100-note",
    "F100-tuplet",
    "F300-slur",
    "F2002-16ths",
    "F2005-clef-baseline",
    "F2008-16ths",
    "F2008-F2006-lyric-vcs",
    "F2008-BE-text-inserts",
    "F2008-parts-voiced",
    "F2012-slur-part",
    "F2012-chord",
    "F2012-noteartexp",
    "F2012-piano",
    "F2012-jwtempo",
    "F2012-noteartexp-unlnk-move",
    "F263-beatchart",
    "F97-fileinfo-long",
];

#[test]
fn versioned_fixture_pairs_are_present() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/legacy-mus");
    for name in VERSIONED_FIXTURES {
        let legacy = root.join(format!("{name}.mus"));
        let converted = root.join("-finale27").join(format!("{name}.musx"));
        assert!(legacy.is_file(), "fixture manquante : {}", legacy.display());
        assert!(
            converted.is_file(),
            "oracle manquant : {}",
            converted.display()
        );
    }
}

#[test]
fn dcl_era_fixtures_are_read() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/legacy-mus");
    for name in ["F2002-16ths", "F2005-clef-baseline"] {
        let bytes = std::fs::read(root.join(format!("{name}.mus"))).unwrap();
        let score = read_mus(&bytes).unwrap_or_else(|error| panic!("{name}: {error}"));
        assert!(!score.measures.is_empty(), "{name}");
    }
}

#[test]
fn coda_banner_era_fixtures_are_read() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/legacy-mus");
    for name in ["F100-note", "F100-tuplet", "F263-beatchart"] {
        let bytes = std::fs::read(root.join(format!("{name}.mus"))).unwrap();
        let score = read_mus(&bytes).unwrap_or_else(|error| panic!("{name}: {error}"));
        assert!(!score.measures.is_empty(), "{name}");
    }
}

#[test]
fn legacy_header_metadata_and_platform_specific_text_are_recovered() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/legacy-mus");
    let bytes = std::fs::read(root.join("F97-fileinfo-long.mus")).unwrap();
    let score = read_mus(&bytes).unwrap();
    assert_eq!(score.metadata.work_title, "File Info Long");
    assert_eq!(score.metadata.composer, "Robert Patterson");
    // Le text pool de cette fixture contient un © (0xa9) en MacRoman.
    let xml = scoretk_finale_import::mus::enigma::enigma_xml(
        &scoretk_finale_import::mus::records::build_index(
            &scoretk_finale_import::mus::container::parse_container(&bytes).unwrap(),
        ),
        scoretk_finale_import::mus::container::parse_container(&bytes)
            .unwrap()
            .byte_order,
        scoretk_finale_import::mus::container::parse_container(&bytes)
            .unwrap()
            .epoch,
        &bytes,
        scoretk_finale_import::mus::encoding::platform_of(
            &bytes,
            scoretk_finale_import::mus::container::parse_container(&bytes)
                .unwrap()
                .epoch,
        ),
    );
    assert!(
        xml.contains('©'),
        "le texte MacRoman doit être décodé exactement"
    );
}

#[test]
fn legacy_measure_expressions_are_projected() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/legacy-mus");
    let bytes = std::fs::read(root.join("F2012-noteartexp.mus")).unwrap();
    let container = scoretk_finale_import::mus::container::parse_container(&bytes).unwrap();
    let index = scoretk_finale_import::mus::records::build_index(&container);
    let xml = scoretk_finale_import::mus::enigma::enigma_xml(
        &index,
        container.byte_order,
        container.epoch,
        &bytes,
        scoretk_finale_import::mus::encoding::platform_of(&bytes, container.epoch),
    );
    assert!(
        xml.contains("<textExprDef"),
        "definition d'expression manquante"
    );
    assert!(
        xml.contains("<measExprAssign"),
        "affectation d'expression manquante"
    );
}

#[test]
fn legacy_clefs_match_finale_conversion() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/legacy-mus");
    let legacy = read_mus(&std::fs::read(root.join("F2012-piano.mus")).unwrap()).unwrap();
    let converted = scoretk_finale_import::read_musx(
        &std::fs::read(root.join("-finale27/F2012-piano.musx")).unwrap(),
    )
    .unwrap();
    let clefs = |score: &scoretk_core::model::Score| {
        score
            .staves
            .iter()
            .map(|staff| staff.default_clef.concert)
            .collect::<Vec<_>>()
    };
    assert_eq!(clefs(&legacy), clefs(&converted));
}

#[test]
fn legacy_linked_part_records_are_projected() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/legacy-mus");
    let bytes = std::fs::read(root.join("F2008-parts-voiced.mus")).unwrap();
    let container = scoretk_finale_import::mus::container::parse_container(&bytes).unwrap();
    let index = scoretk_finale_import::mus::records::build_index(&container);
    let xml = scoretk_finale_import::mus::enigma::enigma_xml(
        &index,
        container.byte_order,
        container.epoch,
        &bytes,
        scoretk_finale_import::mus::encoding::platform_of(&bytes, container.epoch),
    );
    assert!(
        xml.contains("<partDef"),
        "définition de partie liée manquante"
    );
    assert!(xml.contains("<instUsed"), "affectation de portée manquante");
}
