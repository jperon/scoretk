// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original. Les correspondances avec les nœuds EnigmaXML
// suivent `musxdom` (MIT, Copyright (C) Robert Patterson,
// <https://rpatters1.github.io/musxdom>) et les tables de
// `finale-mus-reader` (MIT, Copyright (C) 2026 Robert G. Patterson,
// <https://github.com/openmusx/finale-mus-reader>), réécrites en Rust en 2026.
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

//! Projection des enregistrements `.mus` vers un EnigmaXML minimal.
//!
//! Le document produit a la même racine et les mêmes nœuds que ceux que
//! `Document::parse` et `reader::build_score` consomment pour un `.musx` :
//! le reste de la chaîne (modèle pivot, MusicXML, MIDI…) est réutilisé tel quel.
//! Les champs non nécessaires au modèle pivot ne sont pas émis.

use std::collections::{BTreeMap, BTreeSet};

use super::container::recognize_mus;
use super::container::{parse_container, read_u16, read_u32, ByteOrder, Epoch, MusRecognition};
use super::encoding::{self, Platform};
use super::records::{build_index, pack_tag, Index};
use crate::document::Document;
use crate::reader::build_score;
use crate::{Error, Result};

/// Lot de clefs synthétiques, aligné sur un document Finale 27 usuel.
fn clef_definitions(index: &Index, platform: Platform) -> String {
    let mut result = String::new();
    write_clef_defs(&mut result, index, platform);
    if result.is_empty() {
        // Les ères qui ne portent pas de table utilisent les deux clefs
        // usuelles ; c'est un défaut explicite, pas une lecture hasardeuse.
        result.push_str(
            "<clefDef index=\"0\"><clefYDisp>-6</clefYDisp><adjust>-10</adjust><clefChar>38</clefChar></clefDef>\
             <clefDef index=\"1\"><clefYDisp>-2</clefYDisp><adjust>2</adjust><clefChar>63</clefChar></clefDef>",
        );
    }
    result
}

/// Échappe le texte destiné à un nœud XML.
fn escape(text: &[u8], platform: Platform) -> String {
    let source = encoding::to_utf8(text, platform);
    let mut result = String::with_capacity(source.len());
    for character in source.chars() {
        match character {
            '&' => result.push_str("&amp;"),
            '<' => result.push_str("&lt;"),
            '>' => result.push_str("&gt;"),
            _ => result.push(character),
        }
    }
    result
}

/// Un bloc de texte `^motif(n)…^end` du flux du `.mus`.
#[derive(Clone, Debug)]
struct TextChunk {
    keyword: String,
    number: u16,
    body: Vec<u8>,
}

/// Mots-clés qui terminent un bloc quand `^end` est absent
/// (`text_pool.cpp:81-109`).
const TEXT_KEYWORDS: &[&str] = &[
    "block",
    "verse",
    "chorus",
    "section",
    "smartshape",
    "bookmark",
    "expression",
    "fileInfo",
];

/// Découpe le flux de texte (`text_pool.cpp:185-260`).
fn parse_text_chunks(stream: &[u8]) -> Vec<TextChunk> {
    let mut result = Vec::new();
    let mut at = 0usize;
    while let Some(relative) = stream[at..].iter().position(|byte| *byte == b'^') {
        let start = at + relative;
        let mut cursor = start + 1;
        while cursor < stream.len() && stream[cursor].is_ascii_alphabetic() {
            cursor += 1;
        }
        if cursor == start + 1 || stream.get(cursor) != Some(&b'(') {
            at = start + 1;
            continue;
        }
        let keyword = String::from_utf8_lossy(&stream[start + 1..cursor]).into_owned();
        if !TEXT_KEYWORDS.contains(&keyword.as_str()) {
            at = start + 1;
            continue;
        }
        cursor += 1;
        let digits_start = cursor;
        let mut number = 0u32;
        while cursor < stream.len() && stream[cursor].is_ascii_digit() && cursor - digits_start < 5
        {
            number = number * 10 + u32::from(stream[cursor] - b'0');
            cursor += 1;
        }
        if cursor == digits_start
            || stream.get(cursor) != Some(&b')')
            || number > u32::from(u16::MAX)
        {
            at = start + 1;
            continue;
        }
        let body_start = cursor + 1;
        let remainder = &stream[body_start..];
        let end = remainder
            .windows(4)
            .position(|window| window == b"^end")
            .or_else(|| {
                // Certains flux anciens n'ont pas de terminateur : le bloc
                // suivant commence alors directement.
                let mut found = None;
                for index in 1..remainder.len() {
                    if remainder[index] != b'^' {
                        continue;
                    }
                    let mut word = index + 1;
                    while word < remainder.len() && remainder[word].is_ascii_alphabetic() {
                        word += 1;
                    }
                    let candidate = String::from_utf8_lossy(&remainder[index + 1..word]);
                    if remainder.get(word) == Some(&b'(') && TEXT_KEYWORDS.contains(&&*candidate) {
                        found = Some(index);
                        break;
                    }
                }
                found
            })
            .unwrap_or(remainder.len());
        result.push(TextChunk {
            keyword,
            number: number as u16,
            body: remainder[..end].to_vec(),
        });
        at = body_start + end + 4;
    }
    result
}

/// Nom de l'attribut `type` d'un `texts/fileInfo` (`Texts.h:89-98`).
fn file_info_type(number: u16) -> Option<&'static str> {
    match number {
        1 => Some("title"),
        2 => Some("composer"),
        3 => Some("copyright"),
        4 => Some("description"),
        5 => Some("lyricist"),
        6 => Some("arranger"),
        7 => Some("subtitle"),
        _ => None,
    }
}

/// Table des barres (`shared/barline_type.h:13-27`).
fn barline(code: u16) -> &'static str {
    match code {
        1 => "normal",
        2 => "double",
        3 => "dashed",
        4 => "solid",
        5 => "final",
        6 => "tick",
        _ => "normal",
    }
}

/// Hauteur diatonique et altération d'une note
/// (`import/entries/entry.cpp:197-202`).
fn pitch_fields(tcd: u16) -> (i64, i64) {
    let harm_lev = i64::from(tcd >> 4) - if tcd & 0x8000 != 0 { 4096 } else { 0 };
    let magnitude = i64::from(tcd & 0x0007);
    let harm_alt = if tcd & 0x0008 != 0 {
        -magnitude
    } else {
        magnitude
    };
    (harm_lev, harm_alt)
}

/// Une entrée et ses lignes de continuation, indexées par numéro.
fn group_entries(index: &Index) -> BTreeMap<u32, Vec<&Vec<u8>>> {
    let mut result: BTreeMap<u32, Vec<&Vec<u8>>> = BTreeMap::new();
    for entry in &index.entries {
        let number = entry.number;
        if number != 0 {
            result.entry(number).or_default().push(&entry.bytes);
        }
    }
    result
}

/// Écrit les entrées de l'ère Coda : 32 octets par ligne, numéro = rang de
/// ligne, notes réparties sur des fragments chaînés
/// (`import/entries/entry.cpp:265-366`).
fn write_coda_entries(out: &mut String, index: &Index, order: ByteOrder) {
    out.push_str("<entries>");
    let rows: BTreeMap<u32, &Vec<u8>> = index
        .entries
        .iter()
        .map(|row| (row.number, &row.bytes))
        .collect();
    let mut fragments = BTreeSet::new();
    for (&number, bytes) in &rows {
        if number == 0 || fragments.contains(&number) || bytes.len() < 32 {
            continue;
        }
        let long = |bytes: &Vec<u8>, offset: usize| {
            read_u32(&bytes[offset..offset + 4], order).unwrap_or(0)
        };
        let flags = long(bytes, 20);
        if flags & 0x8000_0000 == 0 {
            continue;
        }
        let previous = long(bytes, 0);
        let next = long(bytes, 4);
        let duration = read_u16(&bytes[16..18], order).unwrap_or(0);
        let mut note_rows = vec![*bytes];
        let mut previous_fragment = number;
        let mut next_fragment = long(bytes, 12);
        while next_fragment != 0 && note_rows.len() < 6 {
            let Some(candidate) = rows.get(&next_fragment) else {
                break;
            };
            let candidate_flags = long(candidate, 20);
            if fragments.contains(&next_fragment)
                || long(candidate, 8) != previous_fragment
                || long(candidate, 0) != 0
                || long(candidate, 4) != 0
                || candidate_flags & 0x8000_0000 == 0
                || read_u16(&candidate[16..18], order).unwrap_or(0) != duration
            {
                break;
            }
            fragments.insert(next_fragment);
            note_rows.push(candidate);
            previous_fragment = next_fragment;
            next_fragment = long(candidate, 12);
        }
        out.push_str(&format!(
            "<entry entnum=\"{number}\" prev=\"{previous}\" next=\"{next}\"><dura>{duration}</dura>"
        ));
        if flags & 0x4000_0000 != 0 {
            out.push_str("<isNote/>");
        }
        if flags & 0x3000_0000 != 0 {
            out.push_str("<v2/>");
        }
        for note_row in note_rows {
            for offset in [24usize, 28] {
                let note_flags = long(note_row, offset);
                if note_flags & 0x8000_0000 == 0 {
                    continue;
                }
                let (harm_lev, harm_alt) = pitch_fields((note_flags & 0xffff) as u16);
                out.push_str(&format!(
                    "<note><harmLev>{harm_lev}</harmLev><harmAlt>{harm_alt}</harmAlt><isValid/>"
                ));
                for (mask, tag) in [
                    (0x4000_0000u32, "tieStart"),
                    (0x2000_0000, "tieEnd"),
                    (0x0100_0000, "showAcci"),
                    (0x0080_0000, "parenAcci"),
                ] {
                    if note_flags & mask != 0 {
                        out.push('<');
                        out.push_str(tag);
                        out.push_str("/>");
                    }
                }
                out.push_str("</note>");
            }
        }
        out.push_str("</entry>");
    }
    out.push_str("</entries>");
}

/// Écrit l'élément `<entries>`.
fn write_entries(out: &mut String, index: &Index, order: ByteOrder, epoch: Epoch) {
    if epoch == Epoch::CodaBanner {
        write_coda_entries(out, index, order);
        return;
    }
    let groups = group_entries(index);
    out.push_str("<entries>");
    for (number, rows) in groups {
        let bytes = rows[0];
        let duration = read_u16(&bytes[14..16], order).unwrap_or(0);
        let flags = read_u32(&bytes[18..22], order).unwrap_or(0);
        let note_count = read_u16(&bytes[24..26], order).unwrap_or(0);
        if duration == 0 || flags & 0x8000_0000 == 0 || note_count > 12 {
            continue;
        }
        let previous = read_u32(&bytes[6..10], order).unwrap_or(0);
        let next = read_u32(&bytes[10..14], order).unwrap_or(0);
        out.push_str(&format!(
            "<entry entnum=\"{number}\" prev=\"{previous}\" next=\"{next}\"><dura>{duration}</dura>"
        ));
        if flags & 0x4000_0000 != 0 {
            out.push_str("<isNote/>");
        }
        if flags & 0x1000_0000 != 0 || flags & 0x2000_0000 != 0 {
            out.push_str("<v2/>");
        }
        if flags & 0x0080_0000 != 0 {
            out.push_str("<graceNote/>");
        }
        // Notes : deux par ligne primaire, cinq par ligne de continuation
        // (`entries/entry.cpp:406-429`).
        let mut slots: Vec<(u16, u32)> = Vec::new();
        for slot in 0..usize::from(note_count).min(2) {
            let offset = 26 + slot * 6;
            if let (Some(tcd), Some(note_flags)) = (
                read_u16(&bytes[offset..offset + 2], order),
                read_u32(&bytes[offset + 2..offset + 6], order),
            ) {
                slots.push((tcd, note_flags));
            }
        }
        let mut collected = slots.len();
        for continuation in rows.iter().skip(1) {
            if collected >= usize::from(note_count) {
                break;
            }
            let incidence = read_u16(&continuation[4..6], order).unwrap_or(0);
            if incidence == 0 {
                break;
            }
            for slot in 0..(usize::from(note_count) - collected).min(5) {
                let offset = 6 + slot * 6;
                if let (Some(tcd), Some(note_flags)) = (
                    read_u16(&continuation[offset..offset + 2], order),
                    read_u32(&continuation[offset + 2..offset + 6], order),
                ) {
                    slots.push((tcd, note_flags));
                }
            }
            collected = slots.len();
        }
        for (index, (tcd, note_flags)) in slots.into_iter().enumerate() {
            let (harm_lev, harm_alt) = pitch_fields(tcd);
            out.push_str(&format!(
                "<note id=\"{}\"><harmLev>{harm_lev}</harmLev><harmAlt>{harm_alt}</harmAlt>",
                index + 1
            ));
            if note_flags & 0x8000_0000 != 0 {
                out.push_str("<isValid/>");
            }
            for (mask, tag) in [
                (0x4000_0000u32, "tieStart"),
                (0x2000_0000, "tieEnd"),
                (0x0100_0000, "showAcci"),
                (0x0080_0000, "parenAcci"),
                (0x0040_0000, "noPlayback"),
            ] {
                if note_flags & mask != 0 {
                    out.push('<');
                    out.push_str(tag);
                    out.push_str("/>");
                }
            }
            out.push_str("</note>");
        }
        out.push_str("</entry>");
    }
    out.push_str("</entries>");
}

/// Type de smart shape (`musxdom/SmartShape.h:290-307`). Seuls les
/// trois types de liaison sont utiles au lecteur EnigmaXML.
fn shape_type(value: u16) -> &'static str {
    match value {
        0 => "slurDown",
        1 => "slurUp",
        15 => "slurAuto",
        _ => "other",
    }
}

/// Valeur 32 bits dont le mot bas précède le mot haut (`smart_shape.cpp:243`).
fn low_first_long(words: &[u16], word: usize) -> u32 {
    let low = u32::from(words.get(word).copied().unwrap_or(0));
    let high = u32::from(words.get(word + 1).copied().unwrap_or(0));
    low | (high << 16)
}

/// Écrit les formes et leurs marques d'entrée (`others/smart_shape.cpp`,
/// `details/smart_shape_entry_assign.cpp`). Les deux cadrages (classe 0x00d9
/// et lignes fixes "Sx") ont la même numérotation de mots
/// (`fixedSmartShapeFields`, `smart_shape.cpp:333-343`).
fn write_smart_shapes(out: &mut String, index: &Index) {
    const SHAPE_CLASS: u16 = 0x00d9; // `smart_shape.cpp:31`
    const SHAPE_TAG: u16 = 0x5378; // "Sx"
    let mut shapes: Vec<(u16, Vec<u16>)> = Vec::new();
    for row in index.others(SHAPE_CLASS) {
        if row.cmper1 != 0 && row.words.len() >= 22 {
            shapes.push((row.cmper1, row.words.clone()));
        }
    }
    let mut fixed: BTreeMap<u16, Vec<u16>> = BTreeMap::new();
    for row in index.others(SHAPE_TAG) {
        fixed
            .entry(row.cmper1)
            .or_default()
            .extend_from_slice(&row.words);
    }
    shapes.extend(fixed.into_iter().filter(|(_, words)| words.len() >= 22));
    shapes.sort_by_key(|(cmper, _)| *cmper);

    for (number, words) in shapes {
        let name = shape_type(words[0]);
        let staff = u32::from(words.get(3).copied().unwrap_or(0));
        let measure = u32::from(words.get(4).copied().unwrap_or(0));
        let entry = low_first_long(&words, 5);
        let end_staff = u32::from(words.get(18).copied().unwrap_or(staff as u16));
        let end_measure = u32::from(words.get(19).copied().unwrap_or(measure as u16));
        let end_entry = low_first_long(&words, 20);
        let entry_based = (words.get(1).copied().unwrap_or(0) & 0x4000) != 0
            || (low_first_long(&words, 1) & (1 << 30)) != 0;
        let endpoint = |staff: u32, measure: u32, entry: u32| {
            let tag = if entry_based { "entryNum" } else { "edu" };
            format!("<inst>{staff}</inst><meas>{measure}</meas><{tag}>{entry}</{tag}>")
        };
        out.push_str(&format!(
            "<smartShape cmper=\"{number}\"><shapeType>{name}</shapeType>{}<startTermSeg><endPt>{}</endPt></startTermSeg>\
             <endTermSeg><endPt>{}</endPt></endTermSeg></smartShape>",
            if entry_based { "<entryBased/>" } else { "" },
            endpoint(staff, measure, entry),
            endpoint(end_staff, end_measure, end_entry)
        ));
    }
}

/// Marques d'entrée des formes (`smartShapeEntryMark` dans `details`).
fn write_smart_shape_marks(out: &mut String, index: &Index) {
    const MARK_CLASS: u16 = 0x0428;
    const LYRIC_MARK_CLASS: u16 = 0x0429;
    const MARK_TAG: u16 = 0x4578; // "Ex"
    for tag in [MARK_CLASS, LYRIC_MARK_CLASS, MARK_TAG] {
        for row in index.details(tag).chain(index.others(tag)) {
            let entnum = (u32::from(row.cmper1) << 16) | u32::from(row.cmper2);
            for shape in row.words.as_chunks::<5>().0.iter().map(|chunk| chunk[0]) {
                out.push_str(&format!(
                    "<smartShapeEntryMark entnum=\"{entnum}\" inci=\"0\"><shapeNum>{shape}</shapeNum></smartShapeEntryMark>"
                ));
            }
        }
    }
}

/// Définitions d'articulations (`others/articulation_def.cpp:22-27,160-193`).
fn write_articulation_defs(out: &mut String, index: &Index) {
    const DEF_CLASS: u16 = 0x0079; // "IX"
    const DEF_TAG: u16 = 0x4958;
    for row in index.others(DEF_CLASS).chain(index.others(DEF_TAG)) {
        if row.cmper1 == 0 || row.words.is_empty() {
            continue;
        }
        // Les caractères 32 bits des enregistrements larges sont stockés mot
        // haut d'abord ; les autres utilisent l'octet bas du premier mot.
        let main = if row.payload.len() == 60 {
            let high = u32::from(row.words.first().copied().unwrap_or(0));
            let low = u32::from(row.words.get(1).copied().unwrap_or(0));
            (high << 16) | low
        } else {
            u32::from(row.words[0] & 0x00ff)
        };
        let main = if main <= 0xff {
            (main as u8) as i8 as i64
        } else {
            main as i64
        };
        out.push_str(&format!(
            "<articDef cmper=\"{}\"><charMain>{main}</charMain></articDef>",
            row.cmper1
        ));
    }
}

/// Attributions d'articulations (`details/articulation_assign.cpp:15-67`).
fn write_articulation_assigns(out: &mut String, index: &Index) {
    const ASSIGN_CLASS: u16 = 0x03f1; // "IM"
    const ASSIGN_TAG: u16 = 0x494d;
    for row in index.details(ASSIGN_CLASS).chain(index.details(ASSIGN_TAG)) {
        if row.words.is_empty() {
            continue;
        }
        let entnum = (u32::from(row.cmper1) << 16) | u32::from(row.cmper2);
        let stride = if row.tag == ASSIGN_CLASS { 10 } else { 5 };
        for chunk in row.words.chunks_exact(stride) {
            let def = chunk[0];
            if def == 0 {
                continue;
            }
            out.push_str(&format!(
                "<articAssign entnum=\"{entnum}\" inci=\"0\"><articDef>{def}</articDef></articAssign>"
            ));
        }
    }
}

/// Regroupe les incidences d'une famille en un seul flux de mots/octets
/// (`legacy_mapping.cpp:735-740`). Les enregistrements de classe tiennent
/// déjà tout leur flux dans une ligne ; les lignes fixes s'enchaînent.
fn aggregate_others(index: &Index, tags: &[u16]) -> BTreeMap<u16, (Vec<u16>, Vec<u8>)> {
    let mut result = BTreeMap::new();
    for row in index.others.iter().filter(|row| tags.contains(&row.tag)) {
        let entry = result
            .entry(row.cmper1)
            .or_insert_with(|| (Vec::new(), Vec::new()));
        entry.0.extend_from_slice(&row.words);
        entry.1.extend_from_slice(&row.payload);
    }
    result
}

/// Idem pour une famille de détails indexée par `(cmper1, cmper2)`.
fn aggregate_details(index: &Index, tags: &[u16]) -> BTreeMap<(u16, u16), (Vec<u16>, Vec<u8>)> {
    let mut result = BTreeMap::new();
    for row in index.details.iter().filter(|row| tags.contains(&row.tag)) {
        let entry = result
            .entry((row.cmper1, row.cmper2))
            .or_insert_with(|| (Vec::new(), Vec::new()));
        entry.0.extend_from_slice(&row.words);
        entry.1.extend_from_slice(&row.payload);
    }
    result
}

/// N-olets (`details/tuplet_def.cpp:19-22,66-84`). Les enregistrements
/// courts ont cinq mots ; les longs quinze, avec les mêmes quatre premiers.
fn write_tuplets(out: &mut String, index: &Index) {
    const TUPLET_TAG: u16 = 0x5450; // "TP"
    const TUPLET_CLASS: u16 = 0x0430;
    for row in index.details(TUPLET_TAG).chain(index.details(TUPLET_CLASS)) {
        if row.words.len() < 4 {
            continue;
        }
        let entnum = (u32::from(row.cmper1) << 16) | u32::from(row.cmper2);
        let stride = if row.words.len() >= 15 { 15 } else { 5 };
        for (inci, chunk) in row.words.chunks_exact(stride).enumerate() {
            let symbolic_num = u32::from(chunk[0]);
            let symbolic_dur = u32::from(chunk[1]);
            let ref_num = u32::from(chunk[2]);
            let ref_dur = u32::from(chunk[3]);
            out.push_str(&format!(
                "<tupletDef entnum=\"{entnum}\" inci=\"{inci}\"><symbolicNum>{symbolic_num}</symbolicNum>\
                 <symbolicDur>{symbolic_dur}</symbolicDur><refNum>{ref_num}</refNum><refDur>{ref_dur}</refDur></tupletDef>"
            ));
        }
    }
}

/// Définitions et affectations d'expressions de mesure
/// (`shared/expression_common.h:21-22`,
/// `others/measure_expr_assign.cpp:21-22,104`).
fn write_expressions(out: &mut String, index: &Index) {
    const DEF_CLASS: u16 = 0x00f1; // "DT"
    const DEF_TAG: u16 = 0x4454;
    const ASSIGN_CLASS: u16 = 0x00b1; // "DY"
    const ASSIGN_TAG: u16 = 0x4459;
    for (cmper, (words, _)) in aggregate_others(index, &[DEF_CLASS, DEF_TAG]) {
        if cmper == 0 || words.len() < 3 {
            continue;
        }
        out.push_str(&format!(
            "<textExprDef cmper=\"{cmper}\"><textIDKey>{}</textIDKey><value>{}</value></textExprDef>",
            words[0], words[2]
        ));
    }
    for (cmper, (words, _)) in aggregate_others(index, &[ASSIGN_CLASS, ASSIGN_TAG]) {
        if cmper == 0 || words.len() < 8 {
            continue;
        }
        for tuple in words.as_chunks::<12>().0 {
            out.push_str(&format!(
                "<measExprAssign cmper=\"{cmper}\"><textExprID>{}</textExprID><staffList>{}</staffList></measExprAssign>",
                tuple[0], tuple[7]
            ));
        }
    }
}

/// Définitions de clefs réelles, lues dans la table d'options 95
/// (`options/clef_options.cpp:32,74-79,121-134`). Le tuple étroit stocke huit
/// mots par clef définie, le large dix depuis Finale 2012.
fn write_clef_defs(out: &mut String, index: &Index, platform: Platform) {
    const CLEF_CLASS: u16 = 95 + 0x0e; // `numericGlobalClass(95)`
    const CLEF_TAG: u16 = 0x3935; // "95"
    for row in index.others(CLEF_CLASS).chain(index.others(CLEF_TAG)) {
        let wide = row.payload.len() % 20 == 0;
        let stride = if wide { 10 } else { 9 };
        if row.words.len() < stride {
            continue;
        }
        for (number, tuple) in row
            .words
            .as_chunks::<10>()
            .0
            .iter()
            .take(row.words.len() / stride)
            .enumerate()
        {
            let char_code = if wide {
                u32::from(tuple[1]) | (u32::from(tuple[2]) << 16)
            } else {
                encoding::codepoint_of((tuple[1] & 0xff) as u8, platform)
            };
            let adjust = tuple[0] as i16;
            let y_disp = if wide {
                tuple[3] as i16
            } else {
                tuple[2] as i16
            };
            out.push_str(&format!(
                "<clefDef index=\"{number}\"><clefChar>{char_code}</clefChar><clefYDisp>{y_disp}</clefYDisp><adjust>{adjust}</adjust></clefDef>"
            ));
        }
    }
}

/// Groupes de portées et accolades de piano (`details/staff_group.cpp:26-27,311-318`).
fn write_staff_groups(out: &mut String, index: &Index) {
    const GROUP_CLASS: u16 = 0x0421; // "NG"
    const GROUP_TAG: u16 = 0x4e47;
    for row in index.details(GROUP_CLASS).chain(index.details(GROUP_TAG)) {
        if row.words.len() < 6 {
            continue;
        }
        let start = row.words[0];
        let end = row.words[1];
        let style = row.words[5];
        out.push_str(&format!(
            "<staffGroup cmper=\"{}\"><startInst>{start}</startInst><endInst>{end}</endInst><bracket><id>{style}</id></bracket></staffGroup>",
            row.cmper1
        ));
    }
}

/// Parties liées : définitions et affectations de portées
/// (`others/part_definitions.cpp:21-35`, `others/staff_used.cpp:31-35`).
fn write_linked_parts(out: &mut String, index: &Index) {
    const PART_DEF_CLASS: u16 = 0x011a;
    const PART_DEF_TAG: u16 = 0x5044; // "PD"
    const STAFF_USED_CLASS: u16 = 0x009f;
    const STAFF_USED_TAG: u16 = 0x4955; // "IU"
    for row in index
        .others(PART_DEF_CLASS)
        .chain(index.others(PART_DEF_TAG))
    {
        if row.words.len() < 2 {
            continue;
        }
        let default_staff = row.words.get(5).copied().unwrap_or(0);
        out.push_str(&format!(
            "<partDef cmper=\"{}\"><partOrder>{}</partOrder><defaultNameStaff>{default_staff}</defaultNameStaff></partDef>",
            row.cmper1, row.words[1]
        ));
    }
    for row in index
        .others(STAFF_USED_CLASS)
        .chain(index.others(STAFF_USED_TAG))
    {
        if row.words.is_empty() {
            continue;
        }
        out.push_str(&format!(
            "<instUsed cmper=\"{}\"><inst>{}</inst></instUsed>",
            row.cmper1, row.words[0]
        ));
    }
}

/// Construit l'EnigmaXML minimal à partir de l'index.
pub fn enigma_xml(
    index: &Index,
    order: ByteOrder,
    epoch: Epoch,
    source: &[u8],
    platform: Platform,
) -> String {
    const STAFF: u16 = 0x00e7; // `others/staff.cpp:172`
    const MEASURE: u16 = 0x00b0; // `shared/measure_records.h:10`
    const FRAME: u16 = 0x0092; // `others/frame.cpp:17`
    const GFRAME: u16 = 0x0414; // `details/gframe_hold.cpp:33`
    const VERSE: u16 = 0x041a; // `details/lyric_details.cpp:24`
    const LATER_VERSE: u16 = 0x0454; // `details/lyric_details.cpp:27`

    let mut out =
        String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?><finale version=\"27.0\">");
    out.push_str("<options><clefOptions>");
    out.push_str(&clef_definitions(index, platform));
    out.push_str("</clefOptions></options><others>");

    for (cmper, (words, _)) in aggregate_others(index, &[STAFF, 0x4953]) {
        if cmper == 0 || cmper >= 32767 {
            continue;
        }
        let lines = words.get(8).copied().unwrap_or(5);
        let full_name = words.get(15).copied().unwrap_or(0);
        let short_name = words.get(16).copied().unwrap_or(0);
        out.push_str(&format!(
            "<staffSpec cmper=\"{cmper}\"><staffLines>{}</staffLines><fullName>{full_name}</fullName><abbrvName>{short_name}</abbrvName></staffSpec>",
            lines.clamp(1, 32)
        ));
    }
    for (cmper, (words, _)) in aggregate_others(index, &[MEASURE, 0x4d53]) {
        if cmper == 0 {
            continue;
        }
        let key = words.get(1).copied().unwrap_or(256);
        let beats = words.get(2).copied().unwrap_or(4);
        let divbeat = words.get(3).copied().unwrap_or(1024);
        let right_bar = barline((words.get(5).copied().unwrap_or(1) >> 4) & 0x0f);
        let left_bar = barline((words.get(8).copied().unwrap_or(0xf0) >> 4) & 0x0f);
        out.push_str(&format!(
            "<measSpec cmper=\"{cmper}\"><keySig><key>{key}</key></keySig><beats>{beats}</beats><divbeat>{divbeat}</divbeat><barline>{right_bar}</barline><leftBarline>{left_bar}</leftBarline></measSpec>"
        ));
    }
    for (cmper, (_, payload)) in aggregate_others(index, &[FRAME, 0x4652]) {
        if cmper == 0 {
            continue;
        }
        for chunk in payload.as_chunks::<12>().0 {
            let start = read_u32(&chunk[0..4], order).unwrap_or(0);
            let end = read_u32(&chunk[4..8], order).unwrap_or(0);
            let marker = read_u16(&chunk[10..12], order).unwrap_or(0);
            if marker == 0 {
                out.push_str(&format!(
                    "<frameSpec cmper=\"{cmper}\"><startEntry>{start}</startEntry><endEntry>{end}</endEntry></frameSpec>"
                ));
            }
        }
    }
    for chunk in parse_text_chunks(&index.texts) {
        if chunk.keyword == "block" {
            out.push_str(&format!(
                "<textBlock cmper=\"{}\"><textID>{}</textID></textBlock>",
                chunk.number, chunk.number
            ));
        }
    }
    write_smart_shapes(&mut out, index);
    write_articulation_defs(&mut out, index);
    write_expressions(&mut out, index);
    write_linked_parts(&mut out, index);
    out.push_str("</others><details>");
    // `details/gframe_hold.cpp:47-59` : la position du clef et des frames
    // dépend de l'ère, pas de la version marketing.
    let (clef_slot, frames_slot, frame_count) = match epoch {
        Epoch::CodaBanner | Epoch::Uncompressed => (1usize, 0usize, 1usize),
        Epoch::Dcl => (0, 2, 4),
        Epoch::Zlib => (0, 3, 4),
    };
    for ((staff, measure), (words, _)) in aggregate_details(index, &[GFRAME, 0x4746]) {
        if staff == 0 || measure == 0 || staff >= 32767 {
            continue;
        }
        let flags = words.get(1).copied().unwrap_or(0);
        let clef = words.get(clef_slot).copied().unwrap_or(0);
        let clef_id = if flags & 0x0400 != 0 { 0 } else { clef };
        let frame = |index: usize| words.get(frames_slot + index).copied().unwrap_or(0);
        out.push_str(&format!(
            "<gfhold cmper1=\"{staff}\" cmper2=\"{measure}\"><clefID>{clef_id}</clefID><frame1>{}</frame1><frame2>{}</frame2><frame3>{}</frame3><frame4>{}</frame4></gfhold>",
            frame(0),
            if frame_count > 1 { frame(1) } else { 0 },
            if frame_count > 2 { frame(2) } else { 0 },
            if frame_count > 3 { frame(3) } else { 0 }
        ));
    }
    for tag in [VERSE, LATER_VERSE] {
        for row in index.details(tag) {
            let entnum = (u32::from(row.cmper1) << 16) | u32::from(row.cmper2);
            let number = row.words.first().copied().unwrap_or(1);
            let syllable = row.words.get(1).copied().unwrap_or(1);
            out.push_str(&format!(
                "<lyrDataVerse entnum=\"{entnum}\"><lyricNumber>{number}</lyricNumber><syll>{syllable}</syll></lyrDataVerse>"
            ));
        }
    }
    write_smart_shape_marks(&mut out, index);
    write_articulation_assigns(&mut out, index);
    write_tuplets(&mut out, index);
    write_staff_groups(&mut out, index);
    out.push_str("</details>");
    write_entries(&mut out, index, order, epoch);
    out.push_str("<texts>");
    {
        // Les champs File Info vivent à des offsets fixes de l'en-tête
        // (`texts/file_info_text.cpp:50-55`) dans toutes les ères binaires ;
        // un `^fileInfo(n)` du flux de texte les remplace s'il existe.
        for (offset, kind) in [
            (0x0d8usize, "title"),
            (0x118, "composer"),
            (0x138, "copyright"),
            (0x178, "description"),
        ] {
            let raw = source.get(offset..).unwrap_or_default();
            let end = raw
                .iter()
                .position(|byte| *byte == 0)
                .unwrap_or(raw.len().min(0x80));
            let value = escape(&raw[..end], platform);
            if !value.is_empty() {
                out.push_str(&format!("<fileInfo type=\"{kind}\">{value}</fileInfo>"));
            }
        }
    }
    for chunk in parse_text_chunks(&index.texts) {
        let body = escape(&chunk.body, platform);
        match chunk.keyword.as_str() {
            "fileInfo" => {
                if let Some(kind) = file_info_type(chunk.number) {
                    out.push_str(&format!("<fileInfo type=\"{kind}\">{body}</fileInfo>"));
                }
            }
            "block" => out.push_str(&format!(
                "<blockText number=\"{}\">{body}</blockText>",
                chunk.number
            )),
            "verse" => out.push_str(&format!(
                "<verse number=\"{}\">{body}</verse>",
                chunk.number
            )),
            "expression" => out.push_str(&format!(
                "<expression number=\"{}\">{body}</expression>",
                chunk.number
            )),
            _ => {}
        }
    }
    out.push_str("</texts></finale>");
    out
}

/// Lit un `.mus` binaire en mémoire et construit une partition.
///
/// Le `.mus` est décodé en un EnigmaXML minimal, puis exactement le même
/// lecteur que pour un `.musx` construit le modèle pivot.
pub fn read_mus(bytes: &[u8]) -> Result<scoretk_core::model::Score> {
    if recognize_mus(bytes) == MusRecognition::NotFinale {
        return Err(Error::InvalidDocument(
            "pas une partition Finale .mus".to_owned(),
        ));
    }
    let container = parse_container(bytes)?;
    let index = build_index(&container);
    if index.others(pack_tag(b"IS")).next().is_none() && index.others(0x00e7).next().is_none() {
        return Err(Error::InvalidDocument(
            "aucune portée Finale dans le .mus".to_owned(),
        ));
    }
    let platform = encoding::platform_of(bytes, container.epoch);
    let xml = enigma_xml(
        &index,
        container.byte_order,
        container.epoch,
        bytes,
        platform,
    );
    let document = Document::parse(xml.as_bytes())?;
    build_score(&document)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pitch_fields_decode_tcd() {
        assert_eq!(pitch_fields(0x0000), (0, 0));
        assert_eq!(pitch_fields(0x0019), (1, -1));
        assert_eq!(pitch_fields(0x8001), (-2048, 1));
    }

    #[test]
    fn text_chunks_keep_buffered_numbers() {
        let chunks = parse_text_chunks(b"^fileInfo(1)Title^end^verse(1)Hel-lo^end");
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[0].keyword, "fileInfo");
        assert_eq!(chunks[0].body, b"Title");
        assert_eq!(chunks[1].number, 1);
    }
}
