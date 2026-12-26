// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/rw/xmlwriter.cpp` de MuseScore Studio, Copyright (C)
// MuseScore Limited and others, modifié (réécrit en Rust) en 2026.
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

//! Écriture XML indentée, calquée sur `muse::XmlStreamWriter`.
//!
//! MuseScore écrit chaque élément sur sa propre ligne, avec deux espaces par
//! niveau. Particularité reproduite ici : la balise fermante est écrite au
//! niveau d'indentation des enfants, c'est-à-dire un cran plus loin que la
//! balise ouvrante. Les références du corpus ont exactement cette forme.
//!
//! Le tampon est une `String` : aucune entrée/sortie, le module reste
//! compilable pour `wasm32-unknown-unknown`.

/// Écriture XML minimale et déterministe.
pub struct XmlWriter {
    buffer: String,
    indent: usize,
    open_elements: Vec<String>,
}

impl XmlWriter {
    /// Construit un écrivain vide.
    pub fn new() -> Self {
        Self {
            buffer: String::new(),
            indent: 0,
            open_elements: Vec::new(),
        }
    }

    /// Termine le document et renvoie son contenu.
    pub fn finish(mut self) -> String {
        if !self.buffer.is_empty() && !self.buffer.ends_with('\n') {
            self.buffer.push('\n');
        }
        self.buffer
    }

    /// Écrit la déclaration `<?xml version="1.0" encoding="UTF-8"?>`.
    pub fn start_document(&mut self) {
        self.buffer
            .push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>");
    }

    /// Écrit une déclaration `DOCTYPE`.
    pub fn doctype(&mut self, declaration: &str) {
        self.start_line();
        self.buffer.push_str("<!DOCTYPE ");
        self.buffer.push_str(declaration);
        self.buffer.push('>');
    }

    /// Écrit une instruction de traitement, p. ex. `<?xml-model …?>`.
    pub fn processing_instruction(&mut self, instruction: &str) {
        self.start_line();
        self.buffer.push_str("<?");
        self.buffer.push_str(instruction);
        self.buffer.push_str("?>");
    }

    /// Ouvre un élément et augmente l'indentation.
    pub fn start_element(&mut self, name: &str, attributes: &[(&str, &str)]) {
        self.start_line();
        self.buffer.push('<');
        self.buffer.push_str(name);
        self.write_attributes(attributes);
        self.buffer.push('>');
        self.indent += 1;
        self.open_elements.push(name.to_owned());
    }

    /// Ferme l'élément ouvert en dernier.
    ///
    /// # Panics
    ///
    /// Panique si aucun élément n'est ouvert.
    pub fn end_element(&mut self) {
        let name = self
            .open_elements
            .pop()
            .expect("fermeture d'un élément XML inexistant");
        self.start_line();
        self.buffer.push_str("</");
        self.buffer.push_str(&name);
        self.buffer.push('>');
        self.indent -= 1;
    }

    /// Écrit un élément vide auto-fermant avec attributs (`<x a="b"/>`).
    pub fn tag_empty(&mut self, name: &str, attributes: &[(&str, &str)]) {
        self.start_line();
        self.buffer.push('<');
        self.buffer.push_str(name);
        self.write_attributes(attributes);
        self.buffer.push_str("/>");
    }

    /// Écrit un élément avec attributs et contenu sur une seule ligne.
    pub fn tag_with(&mut self, name: &str, attributes: &[(&str, &str)], body: &str) {
        self.start_line();
        self.buffer.push('<');
        self.buffer.push_str(name);
        self.write_attributes(attributes);
        self.buffer.push('>');
        escape_text_into(&mut self.buffer, body);
        self.buffer.push_str("</");
        self.buffer.push_str(name);
        self.buffer.push('>');
    }

    /// Écrit un élément sans attribut avec contenu sur une seule ligne.
    pub fn tag(&mut self, name: &str, body: &str) {
        self.tag_with(name, &[], body);
    }

    /// Écrit un élément avec attributs et contenu **brut** (déjà échappé).
    pub fn tag_raw(&mut self, name: &str, attributes: &[(&str, &str)], body: &str) {
        self.start_line();
        self.buffer.push('<');
        self.buffer.push_str(name);
        self.write_attributes(attributes);
        self.buffer.push('>');
        self.buffer
            .extend(body.chars().filter(|c| !is_xml_10_forbidden(*c)));
        self.buffer.push_str("</");
        self.buffer.push_str(name);
        self.buffer.push('>');
    }

    /// Nombre de niveaux ouverts, pour les tests et le débogage.
    pub fn depth(&self) -> usize {
        self.open_elements.len()
    }

    fn start_line(&mut self) {
        if !self.buffer.is_empty() {
            self.buffer.push('\n');
        }
        for _ in 0..self.indent {
            self.buffer.push_str("  ");
        }
    }

    fn write_attributes(&mut self, attributes: &[(&str, &str)]) {
        for (name, value) in attributes {
            self.buffer.push(' ');
            self.buffer.push_str(name);
            self.buffer.push_str("=\"");
            escape_attribute_into(&mut self.buffer, value);
            self.buffer.push('"');
        }
    }
}

impl Default for XmlWriter {
    fn default() -> Self {
        Self::new()
    }
}

/// Caractère interdit par la production `Char` de XML 1.0.
///
/// Portage du prédicat de `XmlStreamWriter::escapeCodePoint`
/// (`src/framework/global/serialization/xmlstreamwriter.cpp:90-108` de
/// MuseScore Studio) : les caractères de contrôle C0 (hors tabulation, saut de
/// ligne et retour chariot) sont ignorés ; on y ajoute `U+FFFE` et `U+FFFF`,
/// également interdits.
pub fn is_xml_10_forbidden(character: char) -> bool {
    (character < '\x20' && character != '\t' && character != '\n' && character != '\r')
        || character == '\u{FFFE}'
        || character == '\u{FFFF}'
}

/// Échappe le contenu textuel d'un élément.
fn escape_text_into(buffer: &mut String, text: &str) {
    for character in text.chars() {
        if is_xml_10_forbidden(character) {
            continue;
        }
        match character {
            '&' => buffer.push_str("&amp;"),
            '<' => buffer.push_str("&lt;"),
            '>' => buffer.push_str("&gt;"),
            '"' => buffer.push_str("&quot;"),
            other => buffer.push(other),
        }
    }
}

/// Échappe la valeur d'un attribut (guillemets doubles compris).
fn escape_attribute_into(buffer: &mut String, text: &str) {
    for character in text.chars() {
        if is_xml_10_forbidden(character) {
            continue;
        }
        match character {
            '&' => buffer.push_str("&amp;"),
            '<' => buffer.push_str("&lt;"),
            '>' => buffer.push_str("&gt;"),
            '"' => buffer.push_str("&quot;"),
            '\'' => buffer.push_str("&apos;"),
            other => buffer.push(other),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indentation_comme_musescore() {
        let mut xml = XmlWriter::new();
        xml.start_document();
        xml.doctype("score-partwise");
        xml.start_element("score-partwise", &[("version", "4.0")]);
        xml.start_element("work", &[]);
        xml.tag("work-title", "Titre");
        xml.end_element();
        xml.tag_empty("divisions", &[("x", "1")]);
        xml.end_element();

        let expected = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE score-partwise>\n<score-partwise version=\"4.0\">\n  <work>\n    <work-title>Titre</work-title>\n    </work>\n  <divisions x=\"1\"/>\n  </score-partwise>\n";
        assert_eq!(xml.finish(), expected);
    }

    #[test]
    fn echappement() {
        let mut xml = XmlWriter::new();
        xml.tag("words", "a & b < c");
        xml.tag("words", "dit \"bonjour\"");
        xml.tag_empty("x", &[("v", "\"quoted\"")]);
        assert_eq!(
            xml.finish(),
            "<words>a &amp; b &lt; c</words>\n\
             <words>dit &quot;bonjour&quot;</words>\n\
             <x v=\"&quot;quoted&quot;\"/>\n"
        );
    }

    #[test]
    fn tag_raw_drops_forbidden() {
        let mut xml = XmlWriter::new();
        xml.tag_raw("words", &[], "a\x00&amp;\u{FFFE}b");
        assert!(xml.finish().contains("<words>a&amp;b</words>"));
    }

    #[test]
    fn escape_text_into_drops_forbidden() {
        let mut buffer = String::new();
        escape_text_into(&mut buffer, "a\x00b\tc\u{FFFE}d\u{FFFF}e");
        assert_eq!(buffer, "ab\tcde");
    }

    #[test]
    fn escape_attribute_into_drops_forbidden() {
        let mut buffer = String::new();
        escape_attribute_into(&mut buffer, "a\x00b\"c\u{FFFE}d\u{FFFF}e");
        assert_eq!(buffer, "ab&quot;cde");
    }
}
