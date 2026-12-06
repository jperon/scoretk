// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage partiel de `importexport/musicxml/internal/musicxmlreader.cpp` et de
// `importexport/musicxml/internal/import/importmusicxml.cpp`
// (`importCompressedMusicXml`) de MuseScore Studio, Copyright (C) MuseScore
// Limited and others, modifié (réécrit en Rust) en 2026 : reconnaissance du
// format par suffixe, comme `MusicXmlReader::read` (`xml`/`musicxml` contre
// `mxl`), et détection d'un `.mxl` par `META-INF/container.xml`.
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

//! Formats de partition reconnus par scoretk, et détection.

use std::fmt;
use std::io::Cursor;
use std::path::Path;
use std::str::FromStr;

use crate::error::Error;

/// Sens d'une conversion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Sens {
    /// Fichier → modèle.
    Lecture,
    /// Modèle → fichier.
    Ecriture,
}

impl Sens {
    /// Nom français, pour les messages et `--list-formats`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Lecture => "lecture",
            Self::Ecriture => "écriture",
        }
    }
}

impl fmt::Display for Sens {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Format de partition manipulé par scoretk.
///
/// Chaque format a deux features : `<format>-import` pour [`read`](crate::read)
/// et `<format>-export` pour [`write`](crate::write). Les deux fonctions
/// renvoient [`Error::FormatNonPrisEnCharge`] quand la feature du sens demandé
/// manque.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Format {
    /// Conteneur MuseScore compressé (`.mscz`, archive ZIP avec un `.mscx`).
    Mscz,
    /// Partition MuseScore en XML (`.mscx`).
    Mscx,
    /// MusicXML `partwise`/`timewise` non compressé (`.musicxml`, `.xml`).
    MusicXml,
    /// MusicXML compressé (`.mxl`, archive ZIP avec `META-INF/container.xml`).
    Mxl,
    /// MEI 5.1 (`mei-basic`), espace de noms `music-encoding.org/ns/mei`.
    Mei,
    /// LilyPond (`.ly`).
    Ly,
    /// ABC (`.abc`).
    Abc,
    /// MIDI standard (`.mid`, `.midi`).
    Midi,
    /// Gregorian GABC, syntaxe de Gregorio (`.gabc`).
    Gabc,
    /// CapXML de capella (`.capx`, ZIP contenant `score.xml`).
    Capx,

    /// Finale `.mus` binaire (Finale 1.x-2012, lecture).
    Mus,
    /// Finale `.musx` (Finale 25+, EnigmaXML dans un ZIP).
    Musx,
    /// Gravure SVG d'une page (feature `engrave`, sortie seulement).
    Svg,
}

impl Format {
    /// Tous les formats, dans l'ordre d'affichage de `--list-formats`.
    pub const ALL: [Self; 13] = [
        Self::Mscz,
        Self::Mscx,
        Self::MusicXml,
        Self::Mxl,
        Self::Mei,
        Self::Ly,
        Self::Abc,
        Self::Midi,
        Self::Gabc,
        Self::Capx,
        Self::Mus,
        Self::Musx,
        Self::Svg,
    ];

    /// Nom canonique (celui de `--from`/`--to`).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Mscz => "mscz",
            Self::Mscx => "mscx",
            Self::MusicXml => "musicxml",
            Self::Mxl => "mxl",
            Self::Mei => "mei",
            Self::Ly => "ly",
            Self::Abc => "abc",
            Self::Midi => "midi",
            Self::Gabc => "gabc",
            Self::Capx => "capx",
            Self::Mus => "mus",
            Self::Musx => "musx",
            Self::Svg => "svg",
        }
    }

    /// Extensions associées, sans le point, dans l'ordre de préférence.
    pub const fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::Mscz => &["mscz"],
            Self::Mscx => &["mscx"],
            Self::MusicXml => &["musicxml", "xml"],
            Self::Mxl => &["mxl"],
            Self::Mei => &["mei"],
            Self::Ly => &["ly"],
            Self::Abc => &["abc"],
            Self::Midi => &["mid", "midi"],
            Self::Gabc => &["gabc"],
            Self::Capx => &["capx"],
            Self::Mus => &["mus"],
            Self::Musx => &["musx"],
            Self::Svg => &["svg"],
        }
    }

    /// Vrai si [`read`](crate::read) sait lire ce format.
    ///
    /// Chaque format dépend de sa feature `<format>-import` : MuseScore
    /// `musescore-import` (`.mscz`, `.mscx`), MusicXML `musicxml-import`
    /// (`.musicxml`, `.xml`, `.mxl`), LilyPond `lilypond-import`, ABC
    /// `abc-import`, MIDI `midi-import`, GABC `gabc-import`.
    pub const fn supports_read(self) -> bool {
        match self {
            Self::Mscz | Self::Mscx => cfg!(feature = "musescore-import"),
            Self::MusicXml | Self::Mxl => cfg!(feature = "musicxml-import"),
            Self::Mei => cfg!(feature = "mei-import"),
            Self::Ly => cfg!(feature = "lilypond-import"),
            Self::Abc => cfg!(feature = "abc-import"),
            Self::Midi => cfg!(feature = "midi-import"),
            Self::Gabc => cfg!(feature = "gabc-import"),
            Self::Capx => cfg!(feature = "capella-import"),
            Self::Mus | Self::Musx => cfg!(feature = "finale-import"),
            Self::Svg => false,
        }
    }

    /// Vrai si [`write`](crate::write) sait écrire ce format.
    ///
    /// Chaque format dépend de sa feature `<format>-export` : MuseScore
    /// `musescore-export` (`.mscx`, `.mscz`), MusicXML `musicxml-export`,
    /// LilyPond `lilypond-export`, ABC `abc-export`, MIDI `midi-export`.
    pub const fn supports_write(self) -> bool {
        match self {
            Self::MusicXml | Self::Mxl => cfg!(feature = "musicxml-export"),
            Self::Mei => cfg!(feature = "mei-export"),
            Self::Mscz | Self::Mscx => cfg!(feature = "musescore-export"),
            Self::Midi => cfg!(feature = "midi-export"),
            Self::Ly => cfg!(feature = "lilypond-export"),
            Self::Abc => cfg!(feature = "abc-export"),
            Self::Gabc => cfg!(feature = "gabc-export"),
            Self::Capx => cfg!(feature = "capella-export"),
            // Écrire un .musx exigerait de rechiffrer score.dat et de produire
            // un EnigmaXML accepté par Finale, sans oracle disponible.
            Self::Mus | Self::Musx => false,
            Self::Svg => cfg!(feature = "engrave"),
        }
    }

    /// Reconnaît un format à partir d'une extension, sans le point.
    ///
    /// Insensible à la casse ; `xml` désigne MusicXML et `mid` MIDI, comme
    /// dans MuseScore (`MusicXmlReader::read`).
    pub fn from_extension(extension: &str) -> Option<Self> {
        match extension.trim().to_ascii_lowercase().as_str() {
            "mscz" => Some(Self::Mscz),
            "mscx" => Some(Self::Mscx),
            "musicxml" | "xml" => Some(Self::MusicXml),
            "mxl" => Some(Self::Mxl),
            "mei" => Some(Self::Mei),
            "ly" | "lilypond" => Some(Self::Ly),
            "abc" => Some(Self::Abc),
            "mid" | "midi" => Some(Self::Midi),
            "gabc" => Some(Self::Gabc),
            "capx" => Some(Self::Capx),
            "mus" => Some(Self::Mus),
            "musx" => Some(Self::Musx),
            "svg" => Some(Self::Svg),
            _ => None,
        }
    }

    /// Reconnaît un format à partir du nom (ou chemin) d'un fichier.
    ///
    /// Aucun accès au disque n'est fait : seule l'extension est examinée.
    pub fn from_path(path: impl AsRef<Path>) -> Option<Self> {
        path.as_ref()
            .extension()
            .and_then(|extension| extension.to_str())
            .and_then(Self::from_extension)
    }

    /// Devine un format d'après les premiers octets du contenu.
    ///
    /// Ordre des tests :
    ///
    /// 1. signature ZIP : `.musx` s'il contient `score.dat`, sinon `.mscz`
    ///    s'il contient un `.mscx`, sinon `.mxl` s'il contient
    ///    `META-INF/container.xml` ou un
    ///    `.xml`/`.musicxml` ;
    /// 2. `MThd` : MIDI ;
    /// 3. `<museScore` : `.mscx` ;
    /// 4. l'espace de noms MEI (`music-encoding.org/ns/mei`) : MEI ;
    /// 5. `<score-partwise`/`<score-timewise` ou `<?xml` : MusicXML ;
    /// 6. `\version` : LilyPond ;
    /// 7. `%abc` ou un en-tête `X:` : ABC ;
    /// 8. un en-tête `name:` suivi d'une ligne `%%` : GABC
    ///    (`Gabc.tex:51,58,79-82`), ou un corps sans en-tête commençant par un
    ///    groupe de clé ou une syllabe suivie d'un groupe de notes (export
    ///    brut GregoBase, tolérance décrite dans `docs/agents/gabc.md` §15).
    ///
    /// Les tests sont mutuellement exclusifs : un document MEI porte
    /// l'espace de noms MEI (jamais de GABC `%%`), et un `.gabc` ne contient
    /// ni balise XML ni en-tête ABC. Les snippets ABC et LilyPond sont
    /// reconnus aux étapes 6 et 7, avant le corps GABC.
    ///
    /// Renvoie `None` si rien ne correspond : la façade préfère une erreur à
    /// une supposition fausse.
    pub fn detect(bytes: &[u8]) -> Option<Self> {
        if is_zip(bytes) {
            return detect_zip(bytes);
        }
        if bytes.starts_with(b"MThd") {
            return Some(Self::Midi);
        }
        // Signature `ENIGMA BINARY FILE\0` des `.mus` binaires (Finale
        // 3.x-2012) ; les versions 1.x-2.6 portent une bannière `Finale(TM)`.
        if bytes.starts_with(b"ENIGMA BINARY FILE\0") || bytes.starts_with(b"Finale(TM)") {
            return Some(Self::Mus);
        }

        let text = strip_bom_and_space(bytes);
        if contains(text, b"<museScore") {
            return Some(Self::Mscx);
        }
        if contains(text, b"music-encoding.org/ns/mei") || contains(text, b"<mei ") {
            return Some(Self::Mei);
        }
        // Le namespace CapXML distingue un `score.xml` d'un MusicXML générique
        // (`CapXML-5.4.0.xsd`, `targetNamespace`).
        if contains(text, b"capella.de/CapXML") {
            return Some(Self::Capx);
        }
        if contains(text, b"<score-partwise") || contains(text, b"<score-timewise") {
            return Some(Self::MusicXml);
        }
        if contains(text, b"<?xml") {
            // XML non identifié plus précisément : MusicXML est le format
            // XML par défaut ; l'appelant peut toujours forcer `--from`.
            return Some(Self::MusicXml);
        }
        if text.starts_with(b"\\version") {
            return Some(Self::Ly);
        }
        if text.starts_with(b"%abc") || text.starts_with(b"X:") || contains(text, b"\nX:") {
            return Some(Self::Abc);
        }
        if is_gabc(text) {
            return Some(Self::Gabc);
        }
        None
    }
}

/// Une ligne `name:` et une ligne `%%` suffisent à reconnaître un `.gabc`
/// (`Gabc.tex:51,58,79-82`). Les commentaires et les espaces précédant le
/// nom sont autorisés, comme dans les exemples de Gregorio.
///
/// Un corps sans `%%` est aussi reconnu quand il commence par un groupe de
/// clé ou une syllabe suivie d'un groupe de notes : la même règle que celle
/// du lecteur (`scoretk-gabc-common::syntax::looks_like_gabc_body`), partagée
/// pour éviter que la détection et la lecture divergent. Les autres formats
/// ont des signatures plus fortes et sont testés avant celle-ci dans
/// [`Format::detect`].
fn is_gabc(text: &[u8]) -> bool {
    let source = String::from_utf8_lossy(text);
    let mut has_name = false;
    let mut has_separator = false;
    for line in source.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("name:") {
            has_name = true;
        }
        if trimmed == "%%" {
            has_separator = true;
        }
        if has_name && has_separator {
            return true;
        }
    }
    #[cfg(feature = "gabc-import")]
    {
        scoretk_gabc_common::syntax::looks_like_gabc_body(&source)
    }
    #[cfg(not(feature = "gabc-import"))]
    {
        false
    }
}

impl fmt::Display for Format {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Format {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::from_extension(text).ok_or_else(|| Error::FormatInconnu(text.trim().to_owned()))
    }
}

fn is_zip(bytes: &[u8]) -> bool {
    bytes.starts_with(b"PK\x03\x04")
        || bytes.starts_with(b"PK\x05\x06")
        || bytes.starts_with(b"PK\x07\x08")
}

/// Distingue un `.musx` d'un `.mscz` et d'un `.mxl` par les entrées de l'archive.
///
/// `score.dat` identifie Finale. Un `.mscz` est reconnu au premier `.mscx`
/// rencontré : il contient lui aussi un `META-INF/container.xml`, d'où l'ordre
/// des tests. Un `.mxl` est reconnu à son `META-INF/container.xml`, ou à défaut
/// à un `.xml`/`.musicxml` hors du conteneur.
fn detect_zip(bytes: &[u8]) -> Option<Format> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).ok()?;
    let mut has_mscx = false;
    let mut has_musx = false;
    let mut has_container = false;
    let mut has_xml = false;
    let mut has_capella = false;

    for index in 0..archive.len() {
        let name = archive.by_index(index).ok()?.name().to_ascii_lowercase();
        has_mscx |= name.ends_with(".mscx");
        has_musx |= name == "score.dat";
        has_container |= name == "meta-inf/container.xml";
        has_xml |= name.ends_with(".xml") || name.ends_with(".musicxml");
        // Un `.capx` est un ZIP dont l'unique entrée est `score.xml`
        // (MuseScore, `capxml.cpp:1414`) ; `.mxl` a un `container.xml`.
        has_capella |= name == "score.xml";
    }

    if has_musx {
        // Un .musx contient lui aussi META-INF/container.xml : score.dat
        // l'emporte pour ne pas confondre Finale avec un .mxl.
        Some(Format::Musx)
    } else if has_mscx {
        Some(Format::Mscz)
    } else if has_capella && !has_container {
        // Un `.capx` ne contient que `score.xml`. Dès qu'un
        // `META-INF/container.xml` est présent, c'est un `.mxl`, même si sa
        // partition s'appelle aussi `score.xml`.
        Some(Format::Capx)
    } else if has_container || has_xml {
        Some(Format::Mxl)
    } else {
        None
    }
}

fn strip_bom_and_space(bytes: &[u8]) -> &[u8] {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let start = bytes
        .iter()
        .position(|byte| !byte.is_ascii_whitespace())
        .unwrap_or(bytes.len());
    &bytes[start..]
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

#[cfg(test)]
mod tests {
    use super::Format;

    #[test]
    fn capx_zip_and_namespace_are_detected() {
        let mut bytes = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut bytes));
            zip.start_file("score.xml", zip::write::SimpleFileOptions::default())
                .unwrap();
            std::io::Write::write_all(
                &mut zip,
                b"<score xmlns=\"http://www.capella.de/CapXML/2.0\"/>",
            )
            .unwrap();
            zip.finish().unwrap();
        }
        assert_eq!(Format::detect(&bytes), Some(Format::Capx));

        // Un `.mxl` peut aussi contenir un `score.xml` : le conteneur
        // `META-INF/container.xml` l'emporte sur l'entrée CapXML.
        let mut compressed_mxl = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut compressed_mxl));
            zip.start_file(
                "META-INF/container.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            std::io::Write::write_all(
                &mut zip,
                b"<container><rootfile full-path=\"score.xml\"/></container>",
            )
            .unwrap();
            zip.start_file("score.xml", zip::write::SimpleFileOptions::default())
                .unwrap();
            std::io::Write::write_all(&mut zip, b"<score-partwise/>").unwrap();
            zip.finish().unwrap();
        }
        assert_eq!(Format::detect(&compressed_mxl), Some(Format::Mxl));

        assert_eq!(
            Format::detect(b"<score xmlns=\"http://www.capella.de/CapXML/5.4\"/>"),
            Some(Format::Capx)
        );
        assert_eq!(Format::from_extension("capx"), Some(Format::Capx));
        assert_eq!("capx".parse::<Format>().unwrap(), Format::Capx);
    }

    #[test]
    fn mei_and_gabc_content_detection_is_unambiguous() {
        let mei = b"<?xml version=\"1.0\"?>\n<mei xmlns=\"http://www.music-encoding.org/ns/mei\"><score/></mei>\n";
        assert_eq!(Format::detect(mei), Some(Format::Mei));

        let gabc = b"name: Veni;\nlanguage: latin;\n%%\n(f3)\nVE(g)ni(h) (,)\n";
        assert_eq!(Format::detect(gabc), Some(Format::Gabc));

        // The MEI namespace wins over a GABC-looking header: an XML document
        // is never mistaken for plain-text GABC (and vice versa).
        let mixed = b"<?xml version=\"1.0\"?>\n<mei xmlns=\"http://www.music-encoding.org/ns/mei\">name: x;\n%%</mei>";
        assert_eq!(Format::detect(mixed), Some(Format::Mei));

        // A lone header without the `%%` separator is not enough
        // (`Gabc.tex:51,58,79-82`).
        assert_eq!(Format::detect(b"name: Veni;\n(f3)\n"), None);
    }
}
