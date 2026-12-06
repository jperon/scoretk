// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage partiel de `src/importexport/capella/internal/capella.h` de
// MuseScore Studio 4.7.4, Copyright (C) MuseScore Limited and others,
// modifié (réécrit en Rust) en 2026.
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

//! Modèle intermédiaire privé, calqué sur `Capella`/`CapSystem`/`CapStaff`/
//! `CapVoice` (`capella.h`) : les données CapXML sont lues dans cette forme
//! avant la conversion vers le modèle pivot, comme dans `convertCapella`.

use scoretk_core::model::{BarLineType, ClefType, Duration, Fraction, Tick};

/// Description d'une portée, issue de `<layout><staves><staffLayout>`.
#[derive(Clone, Debug, Default)]
pub struct Layout {
    /// Valeur de `@description`, utilisée par `@layout` des `<staff>`.
    pub description: String,
    /// Nom long de l'instrument.
    pub name: String,
    /// Nom court de l'instrument.
    pub abbrev: String,
    /// Programme MIDI 0-based (`<sound instr>`).
    pub program: u8,
    /// Volume MIDI (`<sound volume>`).
    pub volume: u8,
    /// Clef par défaut (`<notation defaultClef>`).
    pub clef: ClefType,
    /// `@mode` de `<barlines>` : 1 signifie barre commune aux portées.
    pub bar_line_span: bool,
    /// `<distances top>` en unités « staffline distance » (`xsd:Gap`).
    pub distance_top: Option<f64>,
    /// `<distances bottom>` en unités « staffline distance » (`xsd:Gap`).
    pub distance_bottom: Option<f64>,
}

/// `<layout><pages>` : géométrie papier, en millimètres pour le schéma
/// (`CapXML-5.4.0.xsd`, type `Pages`, `Millimeter`).
#[derive(Clone, Copy, Debug, Default)]
pub struct PageSetup {
    /// Le second `<pages>` décrit les pages paires (CapXML 7+).
    pub even: bool,
    pub left_mm: Option<f64>,
    pub top_mm: Option<f64>,
    pub right_mm: Option<f64>,
    pub bottom_mm: Option<f64>,
    /// `@paperSize` reconnu, sinon `@paperSizeX`/`@paperSizeY`.
    pub width_mm: Option<f64>,
    pub height_mm: Option<f64>,
}

/// Contenu d'un `<text>` CapXML (type `Text` du schéma), que l'objet soit
/// ancré à une page, à une durée ou à une barre.
#[derive(Clone, Debug, Default)]
pub struct TextData {
    pub content: String,
    pub face: String,
    pub height: f64,
    pub italic: bool,
    pub bold: bool,
    /// `@align` : `left`, `center` ou `right` (`capxml.cpp:600-606`).
    pub align: String,
    pub x: f64,
    pub y: f64,
}

/// Texte ancré à la page (`<score><pageObjects>`), converti en `Credit`.
#[derive(Clone, Debug)]
pub enum PageText {
    Text(TextData),
    /// `<richText>` : le texte est dans un fichier RTF/HTML externe, absent
    /// de l'archive `.capx` (type `RichText` du schéma).
    RichText,
}

/// Accolade ou crochet de portées (`<layout><brackets><bracket>`).
#[derive(Clone, Copy, Debug)]
pub struct Bracket {
    /// Première portée couverte.
    pub from: usize,
    /// Dernière portée couverte (incluse).
    pub to: usize,
}

/// Objet de dessin rattaché à un accord ou un silence.
#[derive(Clone, Debug)]
pub enum DrawObject {
    /// `<text>` : police, contenu et position (L5 pour la position).
    Text(TextData),
    /// `<richText>` : contenu externe à l'archive, non récupérable.
    RichText { note_range: usize },
    /// `<slur>` ; l'étendue vient du `<basic noteRange>` suivant.
    Slur { note_range: usize },
    /// `<wedge>` ; `decrescendo` donne la direction du soufflet.
    Wedge {
        decrescendo: bool,
        note_range: usize,
    },
    /// `<volta firstNumber lastNumber>`.
    Volta {
        first: u32,
        last: u32,
        note_range: usize,
    },
    /// `<trill tr="…">`.
    Trill { trill_sign: bool, note_range: usize },
    /// `<octaveClef octave>` : ligne d'octave, portée par `SpannerType::Ottava`.
    OctaveClef { octave: i8, note_range: usize },
    /// `<bracket noteRange>` d'un n-olet, consommé par la reconstruction.
    TupletBracket { note_range: usize },
    /// Objet graphique ou autre, non modélisé (perte L5).
    Skipped(String),
}

/// Tête d'accord (`<head>`), avec altération et liaison.
#[derive(Clone, Debug)]
pub struct Head {
    /// Hauteur CapXML (`[A-G][0-9]`), C5 = do central.
    pub pitch: String,
    /// `<alter step>`, en demi-tons.
    pub alter: i32,
    /// `@display` de `<alter>` : `auto`, `force`, `suppress`, `parenth`.
    pub alter_display: String,
    /// `<tie begin="true">`.
    pub tie_begin: bool,
    /// `@shape="none"` : tête en croix.
    pub cross_head: bool,
    /// `@silent` : tête muette.
    pub silent: bool,
}

/// Vers de paroles (`<lyric><verse>`).
#[derive(Clone, Debug)]
pub struct Verse {
    /// Numéro de couplet (`@i`, 0-based).
    pub index: usize,
    /// Texte de la syllabe.
    pub text: String,
    /// `@hyphen` : la syllabe commence un mot.
    pub hyphen: bool,
    /// `@verseNumber`, quand présent.
    pub label: Option<String>,
}

/// Caractéristiques d'un n-olet portées par une durée.
#[derive(Clone, Copy, Debug)]
pub struct TupletSpec {
    /// `@count` de `<tuplet>`.
    pub count: u32,
    /// `@tripartite`.
    pub tripartite: bool,
    /// `@prolong`.
    pub prolong: bool,
    /// `<bracket noteRange>` sur cette durée : nombre de notes **suivantes**.
    pub bracket: Option<usize>,
}

/// Objet de durée (`<chord>` ou `<rest>`).
#[derive(Clone, Debug)]
pub struct DurEvent {
    /// Vrai pour un accord, faux pour un silence.
    pub is_chord: bool,
    /// Figure et points écrits.
    pub duration: Duration,
    /// Durée jouée, après application du n-olet.
    pub played: Fraction,
    /// `noDuration` + visible : accord d'agrément.
    pub grace: bool,
    /// `@noDuration` de `<duration>`.
    pub no_duration: bool,
    /// `@postGrace` de `<display>` : ornement après la note principale.
    pub post_grace: bool,
    /// `@tremoloBars` de `<stem>` : une barre signifie une acciaccature.
    pub tremolo_bars: u8,
    /// Objet invisible (les objets invisibles de durée nulle sont retirés).
    pub invisible: bool,
    /// Nombre de mesures entières d'un silence (`base` entier).
    pub full_measures: u32,
    /// Têtes de l'accord.
    pub heads: Vec<Head>,
    /// Paroles du couplet.
    pub verses: Vec<Verse>,
    /// Code d'articulation `readCapxArticulation` (7/8 non convertis).
    pub articulation: u8,
    /// Direction de hampe (`up`, `down`, `none`).
    pub stem: Option<String>,
    /// N-olet porté par cette durée.
    pub tuplet: Option<TupletSpec>,
    /// Objets de dessin attachés.
    pub draw: Vec<DrawObject>,
    /// Rempli pendant la conversion : identifiant du n-olet reconstruit.
    pub tuplet_id: Option<usize>,
}

/// Objet d'une voix, dans l'ordre du document.
#[derive(Clone, Debug)]
pub enum Event {
    /// `<clefSign>`.
    Clef(ClefType),
    /// `<keySign fifths>`.
    Key(i8),
    /// `<timeSign time>` : numérateur, dénominateur, alla breve.
    Time(i32, i32, bool),
    /// `<barline type>`, avec sa position.
    Bar(BarLineType, Tick),
    /// `<chord>` ou `<rest>`, avec sa position.
    Dur(DurEvent, Tick),
}

/// Voix d'une portée : une suite d'objets, avec un curseur de temps propre.
#[derive(Clone, Debug, Default)]
pub struct Voice {
    /// Événements dans l'ordre, portant leur tick absolu.
    pub events: Vec<Event>,
    /// Temps courant à la fin de la voix, dans un système.
    pub tick: Fraction,
}

/// Portée d'un système, identifiée par son layout.
#[derive(Clone, Debug)]
pub struct Staff {
    /// Index dans `Capella::staffLayouts`.
    pub layout: usize,
    /// Indication de mesure par défaut (`@defaultTime`).
    pub default_time: (i32, i32, bool),
    /// Voix de cette portée dans ce système.
    pub voices: Vec<Voice>,
}

/// Système : une tranche de temps contenant toutes les portées.
#[derive(Clone, Debug)]
pub struct System {
    /// Portées du système.
    pub staves: Vec<Staff>,
    /// `@tempo`, non repris par MuseScore 4.7.4 (perte documentée).
    pub tempo: Option<String>,
    /// `@pageBreak` : rupture de page explicite.
    pub page_break: bool,
    /// `@leftIndent` du système, en unités « staffline distance » ; `-1`
    /// (défaut du schéma) signifie indent automatique.
    pub left_indent: Option<i32>,
}

/// Contenu de `<info>` (`CapXML-2.0.0.xsd`, type `Info`).
#[derive(Clone, Debug, Default)]
pub struct CapInfo {
    /// Auteur/compositeur.
    pub author: String,
    /// Mots-clés, utilisés comme titre dans la convention de scoretk.
    pub keywords: String,
    /// Commentaire, utilisé comme parolier dans la convention de scoretk.
    pub comment: String,
    /// Logiciel d'origine, conservé comme version source.
    pub encoding_software: String,
}

/// Partition CapXML intermédiaire.
#[derive(Clone, Debug, Default)]
pub struct Capella {
    /// Métadonnées `<info>`.
    pub info: CapInfo,
    /// `<layout><pages>` (un ou deux éléments, le second pour les pages paires).
    pub pages: Vec<PageSetup>,
    /// `<layout><distances><staffLines small normal>` (millimètres).
    pub staff_lines: Option<(f64, f64)>,
    /// `<layout><distances><systems top between>` (unités de portée).
    pub system_distances: Option<(f64, f64)>,
    /// Textes ancrés à la page (`<pageObjects>`).
    pub page_texts: Vec<PageText>,
    /// Layouts de portées, dans l'ordre.
    pub layouts: Vec<Layout>,
    /// Accolades et crochets.
    pub brackets: Vec<Bracket>,
    /// Systèmes, dans l'ordre.
    pub systems: Vec<System>,
}

impl Voice {
    /// Ajoute un objet non duratif au tick courant.
    pub fn push(&mut self, event: Event) {
        self.events.push(event);
    }
}
