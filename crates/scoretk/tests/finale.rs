// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Fichier de test original : branchement de `musx` dans la façade.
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

use std::io::{Cursor, Write};

use flate2::write::GzEncoder;
use flate2::Compression;
use scoretk::{write, Error, Format, Options};
use scoretk_finale_import::recode_buffer;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

const XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<finale version="27.0" xmlns="http://www.makemusic.com/2012/finale">
<others>
  <instUsed cmper="0" inci="0"><inst>1</inst></instUsed>
  <partDef cmper="0"><partOrder>0</partOrder></partDef>
  <staffSpec cmper="1"><staffLines>5</staffLines></staffSpec>
  <measSpec cmper="1"><beats>4</beats><divbeat>1024</divbeat></measSpec>
  <frameSpec cmper="1" inci="0"><startEntry>1</startEntry><endEntry>1</endEntry></frameSpec>
  <textExprDef cmper="1"><textIDKey>1</textIDKey></textExprDef>
</others>
<details>
  <gfhold cmper1="1" cmper2="1"><clefID>0</clefID><frame1>1</frame1></gfhold>
</details>
<entries>
  <entry entnum="1" next="0"><dura>1024</dura><numNotes>1</numNotes><isNote/><note id="1"><harmLev>0</harmLev><harmAlt>0</harmAlt></note></entry>
</entries>
<texts><expression number="1">p</expression></texts>
</finale>"#;

fn musx() -> Vec<u8> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(XML.as_bytes()).unwrap();
    let mut score_dat = encoder.finish().unwrap();
    recode_buffer(&mut score_dat, 0x2800_6D45);
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .last_modified_time(zip::DateTime::default());
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    writer.start_file("score.dat", options).unwrap();
    writer.write_all(&score_dat).unwrap();
    writer.finish().unwrap().into_inner()
}

#[test]
fn corelli_slur_count_matches_the_finale_export() {
    // `corelli/opus3no1/1grave.xml`, export MusicXML de Finale, contient
    // 20 balises `<slur>` (dix liaisons start+stop). Une liaison Finale ne
    // doit produire qu'un seul spanner et qu'un seul départ/arrêt exporté.
    let Ok(path) = std::env::var("SCORETK_FINALE_CORPUS") else {
        return;
    };
    let bytes = std::fs::read(path).unwrap();
    let score = scoretk::read(&bytes, Format::Musx).unwrap();
    let xml = scoretk::write(&score, Format::MusicXml, &Options::default()).unwrap();
    let text = String::from_utf8(xml).unwrap();
    assert_eq!(text.matches("<slur ").count(), 20);
}

#[test]
fn corelli_tie_convention_matches_the_finale_export() {
    // musx2mxl n'écrit que `<tie>`, alors que l'export MusicXML de Finale
    // (et MuseScore 4.7.4) écrit aussi `<tied>` pour la même liaison. Le
    // tableau corpus 92/48 compare ces deux conventions, pas des liaisons
    // surnuméraires.
    let (Ok(path), Ok(export)) = (
        std::env::var("SCORETK_FINALE_CORPUS"),
        std::env::var("SCORETK_FINALE_EXPORT"),
    ) else {
        return;
    };
    let bytes = std::fs::read(path).unwrap();
    let score = scoretk::read(&bytes, Format::Musx).unwrap();
    let xml = scoretk::write(&score, Format::MusicXml, &Options::default()).unwrap();
    let ours = String::from_utf8(xml).unwrap();
    let reference = std::fs::read_to_string(export).unwrap();
    let count = |text: &str, tag: &str| text.matches(tag).count();
    for tag in [
        "<tie type=\"start\"/>",
        "<tie type=\"stop\"/>",
        "<tied type=\"start\"/>",
        "<tied type=\"stop\"/>",
    ] {
        assert_eq!(count(&ours, tag), count(&reference, tag), "balise {tag}");
    }
    // Aucune liaison surnuméraire : chaque `<tie>` est accompagné de son
    // `<tied>` (doublage propre à la convention MuseScore/Finale).
    assert_eq!(
        count(&ours, "<tie type=\"start\"/>"),
        count(&ours, "<tied type=\"start\"/>")
    );
}

#[test]
fn facade_reads_musx_and_refuses_to_write_it() {
    let bytes = musx();
    assert_eq!(Format::from_extension("musx"), Some(Format::Musx));
    assert_eq!(Format::detect(&bytes), Some(Format::Musx));
    assert!(Format::Musx.supports_read());
    assert!(!Format::Musx.supports_write());

    let score = scoretk::read(&bytes, Format::Musx).unwrap();
    assert_eq!(score.measures.len(), 1);
    assert_eq!(score.notes.len(), 1);
    assert!(scoretk::formats()
        .iter()
        .any(|info| info.format == Format::Musx && info.read));

    assert!(matches!(
        write(&score, Format::Musx, &Options::default()),
        Err(Error::FormatNonPrisEnCharge {
            format: Format::Musx,
            sens: scoretk::Sens::Ecriture,
        })
    ));
}
