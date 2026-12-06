// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original : il indexe l'EnigmaXML en mémoire pour les lecteurs
// de direction. La structure des nœuds suit le modèle documenté de musxdom
// (MIT, Copyright (C) Robert Patterson, <https://rpatters1.github.io/musxdom>),
// réécrit en Rust en 2026.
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

//! Vue indexée d'un document EnigmaXML.
//!
//! Le document est un arbre : `finale` contient `mappings`, `header`,
//! `options`, `others`, `details`, `entries` et `texts`. Les identifiants
//! Finale (`cmper`, `entnum`) sont des entiers ; les listes sont petites
//! devant la taille du modèle, un `BTreeMap` suffit et garde un ordre stable.

use std::collections::BTreeMap;

use scoretk_xml_common::{parse, Element};

use crate::{Error, Result};

/// Document EnigmaXML analysé et indexé.
#[derive(Clone, Debug)]
pub struct Document {
    /// Racine `finale`.
    pub root: Element,
    /// Sections de premier niveau, par nom local.
    sections: BTreeMap<String, Element>,
}

impl Document {
    /// Analyse un flux EnigmaXML et vérifie sa racine.
    pub fn parse(xml: &[u8]) -> Result<Self> {
        let root = parse(xml)?;
        if root.name != "finale" {
            return Err(Error::InvalidDocument(format!(
                "racine `{}` au lieu de `finale`",
                root.name
            )));
        }
        let mut sections = BTreeMap::new();
        for child in &root.children {
            sections.insert(child.name.clone(), child.clone());
        }
        Ok(Self { root, sections })
    }

    /// Version du format EnigmaXML déclarée par la racine.
    pub fn version(&self) -> Option<&str> {
        self.root.attribute("version")
    }

    /// Section de premier niveau.
    pub fn section(&self, name: &str) -> Option<&Element> {
        self.sections.get(name)
    }

    /// Tous les éléments d'une section portant un nom donné, dans l'ordre.
    pub fn elements<'a>(&'a self, section: &str, name: &'a str) -> Vec<&'a Element> {
        self.section(section)
            .map(|parent| parent.children_named(name).collect())
            .unwrap_or_default()
    }

    /// Indexe les éléments d'une section par un attribut entier.
    ///
    /// Les éléments à `inci`/`part` multiples sont indexés par `(cmper, inci)`
    /// quand `inci` est présent, sinon par `cmper` seul ; l'appelant choisit la
    /// clé qui lui convient.
    pub fn index_by<'a>(
        &'a self,
        section: &str,
        name: &'a str,
        attribute: &str,
    ) -> BTreeMap<i64, &'a Element> {
        let mut map = BTreeMap::new();
        for element in self.elements(section, name) {
            if let Some(value) = element.attribute(attribute).and_then(|v| v.parse().ok()) {
                map.insert(value, element);
            }
        }
        map
    }

    /// Indexe les éléments dont la clé est le couple `(cmper, entnum)`.
    pub fn index_by_pair<'a>(
        &'a self,
        section: &str,
        name: &'a str,
        first: &str,
        second: &str,
    ) -> BTreeMap<(i64, i64), Vec<&'a Element>> {
        let mut map: BTreeMap<(i64, i64), Vec<&Element>> = BTreeMap::new();
        for element in self.elements(section, name) {
            let Some(a) = element.attribute(first).and_then(|v| v.parse().ok()) else {
                continue;
            };
            let b = element
                .attribute(second)
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            map.entry((a, b)).or_default().push(element);
        }
        map
    }

    /// Données de texte (`texts/fileInfo` `type=…`).
    pub fn file_info(&self, kind: &str) -> Option<&str> {
        self.elements("texts", "fileInfo")
            .into_iter()
            .find(|element| element.attribute("type") == Some(kind))
            .map(|element| element.text_trimmed())
    }

    /// Texte d'un `blockText`, indexé par son numéro 1-based.
    pub fn block_text(&self, number: i64) -> Option<&str> {
        self.elements("texts", "blockText")
            .into_iter()
            .find(|element| element.attribute("number") == Some(number.to_string().as_str()))
            .map(|element| element.text_trimmed())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_foreign_root() {
        let xml = b"<score><part/></score>";
        assert!(matches!(
            Document::parse(xml),
            Err(Error::InvalidDocument(_))
        ));
    }
}
