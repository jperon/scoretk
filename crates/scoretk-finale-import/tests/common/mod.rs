// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Fichier de test original : construit un `.musx` minimal en mémoire.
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

#![allow(dead_code)]

use std::io::{Cursor, Write};

use flate2::write::GzEncoder;
use flate2::Compression;
use scoretk_finale_import::recode_buffer;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

/// Construit une archive `.musx` valide à partir d'un EnigmaXML de test.
pub fn musx_from_xml(xml: &str) -> Vec<u8> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(xml.as_bytes()).unwrap();
    let gzip = encoder.finish().unwrap();
    let mut obfuscated = gzip;
    recode_buffer(&mut obfuscated, 0x2800_6D45);

    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .last_modified_time(zip::DateTime::default());
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    writer.start_file("score.dat", options).unwrap();
    writer.write_all(&obfuscated).unwrap();
    writer.finish().unwrap().into_inner()
}

/// Partition EnigmaXML minimale : une portée, deux mesures, un accord lié,
/// un silence, des paroles, une nuance et une clé.
pub fn fixture_xml() -> String {
    r#"<?xml version="1.0" encoding="UTF-8"?>
<finale version="27.0" xmlns="http://www.makemusic.com/2012/finale">
  <header><headerData><textEncoding>Mac</textEncoding></headerData></header>
  <options><clefOptions>
    <clefDef index="0"><clefYDisp>-6</clefYDisp><adjust>-10</adjust><clefChar>38</clefChar></clefDef>
  </clefOptions></options>
  <others>
    <instUsed cmper="0" inci="0" part="1"><inst>1</inst></instUsed>
    <partDef cmper="1"><partOrder>0</partOrder><defaultNameStaff>1</defaultNameStaff></partDef>
    <staffSpec cmper="1"><staffLines>5</staffLines><fullName>2</fullName><abbrvName>3</abbrvName></staffSpec>
    <measSpec cmper="1"><keySig><key>256</key></keySig><beats>4</beats><divbeat>1024</divbeat><barline>normal</barline></measSpec>
    <measSpec cmper="2"><beats>3</beats><divbeat>1024</divbeat><barline>final</barline></measSpec>
    <frameSpec cmper="1" inci="0"><startEntry>1</startEntry><endEntry>2</endEntry></frameSpec>
    <frameSpec cmper="2" inci="0"><startEntry>3</startEntry><endEntry>4</endEntry></frameSpec>
    <textExprDef cmper="1"><textIDKey>1</textIDKey><categoryID>1</categoryID><value>100</value></textExprDef>
    <measExprAssign cmper="1"><textExprID>1</textExprID><staffList>1</staffList></measExprAssign>
  </others>
  <details>
    <gfhold cmper1="1" cmper2="1"><clefID>0</clefID><frame1>1</frame1></gfhold>
    <gfhold cmper1="1" cmper2="2"><clefID>0</clefID><frame1>2</frame1></gfhold>
    <lyrDataVerse entnum="1" inci="0"><lyricNumber>1</lyricNumber><syll>1</syll></lyrDataVerse>
    <lyrDataVerse entnum="2" inci="0"><lyricNumber>1</lyricNumber><syll>2</syll></lyrDataVerse>
  </details>
  <entries>
    <entry entnum="1" prev="0" next="2"><dura>1024</dura><numNotes>2</numNotes><isValid/><isNote/><lyricDetail/>
      <note id="1"><harmLev>0</harmLev><harmAlt>0</harmAlt><isValid/><tieStart/></note>
      <note id="2"><harmLev>2</harmLev><harmAlt>0</harmAlt><isValid/></note>
    </entry>
    <entry entnum="2" prev="1" next="0"><dura>2048</dura><numNotes>1</numNotes><isValid/><isNote/><lyricDetail/>
      <note id="1"><harmLev>0</harmLev><harmAlt>0</harmAlt><isValid/><tieEnd/></note>
    </entry>
    <entry entnum="3" prev="0" next="4"><dura>1024</dura><numNotes>0</numNotes><isValid/></entry>
    <entry entnum="4" prev="3" next="0"><dura>1024</dura><numNotes>0</numNotes><isValid/></entry>
  </entries>
  <texts>
    <fileInfo type="title">Test Finale</fileInfo>
    <fileInfo type="composer">Test Composer</fileInfo>
    <blockText number="2">Violin</blockText>
    <blockText number="3">Vln</blockText>
    <verse number="1">^size(12)Kyrie eleison</verse>
    <expression number="1">mf</expression>
  </texts>
</finale>"#
        .to_owned()
}
