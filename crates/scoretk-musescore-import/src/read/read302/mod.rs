// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/rw/read302/read302.cpp` et `engraving/rw/read400/` de
// MuseScore Studio, Copyright (C) MuseScore Limited and others, modifié
// (réécrit en Rust) en 2026.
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

//! Lecteur des fichiers `.mscx` MuseScore 3.x (versions 3.00 à 3.02).
//!
//! Portage de `Read302` (`engraving/rw/read302/read302.cpp`) et des parties de
//! `read400` que ce lecteur réutilise : `staffrw.cpp`, `measurerw.cpp`,
//! `tread.cpp` et `connectorinforeader.cpp`. Le fichier est d'abord analysé en
//! un arbre XML (`xml`), puis lu en deux passes : parties et instruments, puis
//! musique portée par portée.
//!
//! # Périmètre
//!
//! Sont lus : parties, portées, instruments (nom, transposition, programme
//! MIDI), mesures (y compris irrégulières), voix, accords, notes (hauteur,
//! `tpc`, altération, tête, note morte), silences (y compris de mesure entière),
//! durées et points, n-olets imbriqués, armures, chiffrages, clés, liaisons de
//! prolongation, paroles et accords d'agrément. Les annotations simples
//! (nuances, textes, tempos, repères, accords chiffrés, points d'orgue) et les
//! spanners (soufflets, liaisons d'expression, pédales, ottavas, voltas…)
//! remplissent le modèle quand c'est direct ; tout le reste est ignoré sans
//! erreur, avec un `TODO(parité)` à l'endroit concerné.
//!
//! # Temps
//!
//! Les ticks internes suivent le modèle : fractions de ronde exactes, `1/4`
//! pour une noire. Les `<tick>` bruts (ticks MuseScore, 480 par noire) sont
//! convertis avec `<Division>` comme `ReadContext::fileDivision`.

mod annotations;
mod chord;
mod credits;
mod fret;
mod hbox;
mod measure;
mod notations;
mod nuances;
mod part;
mod repeats;
mod spanner;
mod style_206;
mod tables;
mod textlines;
mod vframe;
mod xml;

use crate::container::MscVersion;
use crate::Result;
use scoretk_core::model::{
    BarLineType, Clef, ClefType, Fraction, Measure, Score, SegmentItem, SegmentType, StaffId,
    StyleSettings, Track, Transpose, TupletId, VOICES,
};

use xml::Node;

/// Point d'entrée du lecteur 3.x.
///
/// `version` est la version déclarée par `<museScore version="…">` (voir
/// [`crate::container::detect_version`]) ; elle ne sert qu'aux corrections de
/// compatibilité propres à 3.02.
pub fn read(mscx: &[u8], version: MscVersion) -> Result<Score> {
    read_with_origin(mscx, version, version)
}

/// Variante pour le lecteur 2.x, qui adapte l'arbre puis délègue ici avec une
/// version 3.02 : `origin` garde la version réelle du fichier pour les règles
/// de positionnement des clefs.
pub(crate) fn read_with_origin(
    mscx: &[u8],
    version: MscVersion,
    origin: MscVersion,
) -> Result<Score> {
    // L'arbre XML emprunte le texte : il faut le garder vivant pendant toute
    // la lecture.
    let text = String::from_utf8_lossy(mscx);
    let document = xml::parse(&text)?;
    let mut reader = Reader::new(version, origin);
    let score_node = match document.name() {
        "museScore" => document.child("Score"),
        "Score" => Some(&document),
        _ => None,
    };
    if let Some(node) = score_node {
        reader.read_score(node);
    }
    Ok(reader.finish())
}

/// État de lecture partagé par les sous-modules.
pub(crate) struct Reader {
    /// Version du format.
    pub(crate) version: MscVersion,
    /// Version du fichier d'origine, qui choisit les défauts de style.
    pub(crate) origin: MscVersion,
    /// Version majeure du fichier d'origine (2 pour un `.mscx` 2.x adapté).
    pub(crate) origin_major: u32,
    /// Partition en construction.
    pub(crate) score: Score,
    /// `<Division>` du fichier, pour les `<tick>` en ticks bruts.
    pub(crate) file_division: u32,
    /// Moitiés de connecteurs en attente d'appariement.
    pub(crate) connectors: Vec<spanner::Connector>,
    /// Mesures à répéter, développées en fin de lecture.
    pub(crate) measure_repeats: Vec<super::measure_repeat::MeasureRepeat>,
    /// Clef initiale déclarée par chaque portée (`<defaultClef>`, groupe de
    /// `StaffType`, sinon `<clef>` de l'instrument), appliquée en fin de
    /// lecture.
    pub(crate) staff_clefs: Vec<Option<Clef>>,
    /// Vrai si le style active les silences multi-mesures.
    pub(crate) create_multi_measure_rests: bool,
    /// Vrai si le `<bracket>` du n-olet était explicite dans le fichier.
    pub(crate) explicit_tuplet_brackets: Vec<bool>,
    /// Converted old `StaffText` expressions, to append at the end of their
    /// segment's annotations (`rw/compat/compatutils.cpp:370-412`).
    pub(crate) old_expressions: Vec<crate::read::expression_compat::PendingExpression>,
}

/// Position de lecture dans une voix.
pub(crate) struct VoiceCtx {
    /// Tick absolu courant.
    pub(crate) tick: Fraction,
    /// Mesure courante.
    pub(crate) measure: usize,
    /// Piste courante (`portée * VOICES + voix`).
    pub(crate) track: Track,
    /// Portée courante.
    pub(crate) staff: usize,
    /// N-olets ouverts, du plus externe au plus interne.
    pub(crate) tuplets: Vec<TupletId>,
}

impl Reader {
    fn new(version: MscVersion, origin: MscVersion) -> Self {
        let mut score = Score::new();
        score.engraving.style = StyleSettings::for_msc_version(origin.as_u32());
        score.engraving.draw_repeated_clefs = true;
        Self {
            version,
            origin,
            origin_major: origin.major(),
            score,
            file_division: scoretk_core::model::DEFAULT_DIVISION,
            connectors: Vec::new(),
            measure_repeats: Vec::new(),
            staff_clefs: Vec::new(),
            create_multi_measure_rests: false,
            explicit_tuplet_brackets: Vec::new(),
            old_expressions: Vec::new(),
        }
    }

    fn finish(mut self) -> Score {
        self.apply_default_clefs();
        self.assign_multiple_rests();
        self.adjust_tuplet_brackets();
        super::expression_compat::flush(
            &mut self.score,
            core::mem::take(&mut self.old_expressions),
        );
        spanner::resolve(&mut self);
        // Après `spanner::resolve` : la copie d'une mesure répétée reprend les
        // spanners (glissandos…) de la mesure source.
        self.expand_measure_repeats();
        self.score
    }

    /// Lit un `<Score>` : métadonnées et parties, puis musique des portées.
    fn read_score(&mut self, node: &Node) {
        for child in node.children() {
            match child.name() {
                "Division" => {
                    if let Some(value) = child.int_text() {
                        self.file_division = value.max(1) as u32;
                    }
                }
                "metaTag" => self.read_meta_tag(child),
                "work-title" => self.score.metadata.work_title = child.trimmed_text(),
                "movement-title" => self.score.metadata.movement_title = child.trimmed_text(),
                "work-number" => self.score.metadata.work_number = child.trimmed_text(),
                "copyright" | "rights" => {
                    self.score.metadata.copyright = child.text().trim().to_owned();
                }
                "source" => self.score.metadata.source = child.trimmed_text(),
                "Part" => part::read_part(self, child),
                "Style" => {
                    self.score.engraving.style = credits::read_style(child, self.origin);
                    self.create_multi_measure_rests = child
                        .child("createMultiMeasureRests")
                        .and_then(Node::int_text)
                        .is_some_and(|value| value != 0);
                    // Le style doit aussi rester dans le modèle : MuseScore
                    // reconstruit les `<multiMeasureRest>` seulement quand il
                    // est actif (`Measure::coveringMMRestOrThis`, dom/measure.cpp:2899).
                    self.score.engraving.style.create_multi_measure_rests =
                        self.create_multi_measure_rests;
                }
                // TODO(parité): `<Score>` imbriqué (parties liées),
                // `<Order>`, `<SystemObjects>`, `<PageLocks>`, `<SystemLocks>`,
                // `<SpannerMap>` (5.0)… ne sont pas lus. Les `<Spanner>`
                // complets écrits au niveau du `<Score>` (fichiers antérieurs à
                // 3.01) ne le sont pas non plus.
                _ => {}
            }
        }

        // La musique vient après les déclarations de parties ; les portées sont
        // numérotées par l'attribut `id` (1-based), comme `StaffRead::readStaff`.
        for child in node.children() {
            if child.name() == "Staff" {
                self.read_staff(child);
            }
        }
    }

    fn read_meta_tag(&mut self, node: &Node) {
        let Some(name) = node.attr("name") else {
            return;
        };
        // `Score::setMetaTag` conserve le texte tel quel (retours à la ligne
        // compris).
        let text = node.text();
        let metadata = &mut self.score.metadata;
        match name {
            "workTitle" => metadata.work_title = text,
            "movementNumber" => metadata.movement_number = text,
            "movementTitle" => metadata.movement_title = text,
            "workNumber" => metadata.work_number = text,
            "composer" => metadata.composer = text,
            "lyricist" => metadata.lyricist = text,
            "poet" => metadata.poet = text,
            "translator" => metadata.translator = text,
            "arranger" => metadata.arranger = text,
            "copyright" => metadata.copyright = text,
            "source" => metadata.source = text,
            "creationDate" => metadata.creation_date = text,
            "platform" => metadata.platform = text,
            "subtitle" => metadata.subtitle = text,
            "mscVersion" => metadata.msc_version = text,
            _ => {}
        }
    }

    /// Lit le contenu d'une `<Staff id="…">`.
    fn read_staff(&mut self, node: &Node) {
        let staff = node.attr_i32("id").map_or(0, |id| id.max(1) as usize - 1);
        if staff >= self.score.staves.len() {
            return;
        }

        let mut tick = Fraction::ZERO;
        let mut index = 0usize;
        // Numéro de page courant pour les textes de cadre : un `<LayoutBreak>`
        // de type `page` place l'élément qui le porte sur la page suivante.
        let mut page = 1u32;
        // Un saut de section porte sur la mesure suivante : MuseScore y
        // recommence la numérotation à 1 (et les `<attributes>` MusicXML).
        let mut section_break = false;
        let mut section_keeps_numbering = false;
        let mut section_pause: Option<f64> = None;
        let mut vertical_frame = false;
        for child in node.children() {
            let after_vertical_frame = vertical_frame;
            vertical_frame = matches!(child.name(), "VBox" | "TBox" | "FBox");
            match child.name() {
                "Measure" => {
                    // Une mesure de multi-repos est un marqueur de mise en
                    // page : `StaffRead::readStaff` ne l'ajoute pas à la liste
                    // des mesures et n'avance pas le tick (elle est rattachée à
                    // la mesure précédente par `setMMRest`).
                    if let Some(count) = child
                        .child("multiMeasureRest")
                        .and_then(Node::int_text)
                        .filter(|count| *count > 0)
                    {
                        if index > 0 {
                            let count = u16::try_from(count).unwrap_or(u16::MAX);
                            // `Measure::isEmpty(staffIdx)` (measure.cpp:2286-2330)
                            // : le regroupement est propre à une portée. Le
                            // marqueur n'est lu que dans le `<Staff>` qui le
                            // porte ; conserver cette association.
                            self.score.measures[index - 1]
                                .mmrests
                                .set(StaffId::from_index(staff), count);
                            if staff == 0 {
                                self.score.measures[index - 1].multi_measure_rest = Some(count);
                            }
                        }
                        continue;
                    }
                    let measure = self.ensure_measure(index, tick);
                    if section_break {
                        self.score.measures[measure].section_break_before = true;
                        self.score.measures[measure].section_keeps_numbering =
                            section_keeps_numbering;
                        self.score.measures[measure].section_pause = section_pause;
                    }
                    section_break = Self::has_section_break(child);
                    if section_break {
                        section_keeps_numbering = !Self::section_break_starts_at_one(child);
                        section_pause = Self::section_break_pause(child);
                    }
                    tick = measure::read_measure(self, measure, child, staff);
                    index += 1;
                }
                "tick" => {
                    if let Some(value) = child.int_text() {
                        tick = self.file_tick(value);
                    }
                }
                // Texte de cadre exporté en `<words>` au début de la mesure
                // (`tboxTextAsWords`). Un cadre suivi d'un saut de page est
                // au-dessous du système précédent.
                "TBox" => {
                    if staff == 0 {
                        let frame = vframe::read_frame(child, index);
                        self.score.engraving.vertical_frames.push(frame);
                    }
                    if Self::has_section_break(child) {
                        section_break = true;
                        section_keeps_numbering = !Self::section_break_starts_at_one(child);
                        section_pause = Self::section_break_pause(child);
                    }
                    let below = index > 0 && credits::page_break(child);
                    if let Some(mut text) = textlines::read_tbox(child, index, below) {
                        if below {
                            text.measure =
                                super::mmrest_group_start(&self.score.measures, text.measure);
                        }
                        self.score.add_tbox_text(text);
                    }
                }
                "VBox" => {
                    if Self::has_section_break(child) {
                        section_break = true;
                        section_keeps_numbering = !Self::section_break_starts_at_one(child);
                        section_pause = Self::section_break_pause(child);
                    }
                    // Les textes d'un `VBox` deviennent des `<credit>` ; les
                    // autres cadres n'en portent pas.
                    if staff == 0 {
                        let mut frame = vframe::read_frame(child, index);
                        frame.first_credit = self.score.engraving.credits.len();
                        credits::read_vbox(&mut self.score, child, page);
                        frame.credit_count =
                            self.score.engraving.credits.len() - frame.first_credit;
                        self.score.engraving.vertical_frames.push(frame);
                    }
                }
                // Seuls les sauts de section et la largeur d'un cadre
                // horizontal comptent ; `<FBox>` n'est pas géré.
                "HBox" | "FBox" => {
                    if child.name() == "HBox" && staff == 0 {
                        let mut frame = hbox::read_hbox(child, index);
                        frame.after_vertical_frame = after_vertical_frame;
                        self.score.engraving.horizontal_frames.push(frame);
                    }
                    if Self::has_section_break(child) {
                        section_break = true;
                        section_keeps_numbering = !Self::section_break_starts_at_one(child);
                        section_pause = Self::section_break_pause(child);
                    }
                }
                _ => {}
            }
            // Un saut de page s'applique après l'élément qui le porte : le
            // cadre ou la mesure reste sur la page courante, le suivant
            // commence la page d'après (mise en page de MuseScore). Le
            // numéro de page des crédits en dépend.
            if staff == 0 && credits::page_break(child) {
                page += 1;
                self.score.engraving.style.page_count =
                    self.score.engraving.style.page_count.max(page);
            }
        }
    }

    /// Le `<LayoutBreak>` de section d'une mesure ou d'un cadre.
    ///
    /// Une mesure peut en porter plusieurs : `Vingt_danses`, mesure 164, a un
    /// saut de ligne **puis** un saut de section. `MeasureBase::pause()` lit
    /// celui dont `isSectionBreak()` est vrai (`measurebase.cpp:741-752`), pas
    /// le premier de la liste.
    fn section_layout_break<'a, 'b>(node: &'a Node<'b>) -> Option<&'a Node<'b>> {
        node.children_named("LayoutBreak").find(|layout_break| {
            layout_break
                .child("subtype")
                .is_some_and(|subtype| subtype.trimmed_text() == "section")
        })
    }

    /// Vrai si un cadre ou une mesure porte un saut de section.
    fn has_section_break(node: &Node) -> bool {
        Self::section_layout_break(node).is_some()
    }

    /// Durée de la pause du saut de section (`LayoutBreak::pause()`,
    /// `layoutbreak.cpp:138-140`) : `<pause>` en secondes, `None` si absent.
    fn section_break_pause(node: &Node) -> Option<f64> {
        Self::section_layout_break(node)
            .and_then(|layout_break| layout_break.child("pause"))
            .and_then(|pause| pause.trimmed_text().parse().ok())
    }

    /// `startWithMeasureOne` du saut de section. Absent, le corpus 4.7.4
    /// recommence la numérotation à 1.
    fn section_break_starts_at_one(node: &Node) -> bool {
        Self::section_layout_break(node)
            .and_then(|layout_break| layout_break.child("startWithMeasureOne"))
            .and_then(Node::int_text)
            .unwrap_or(1)
            != 0
    }

    /// Complète les silences multi-mesures d'un seul tenant.
    ///
    /// Avec `<createMultiMeasureRests>`, MuseScore remplace aussi les mesures
    /// vides isolées par un multi-repos de un, sans écrire de marqueur dans le
    /// `.mscx`. Les groupes plus longs viennent des marqueurs lus ; toute
    /// mesure vide non couverte reçoit `multiple-rest 1`.
    fn assign_multiple_rests(&mut self) {
        if !self.create_multi_measure_rests {
            return;
        }
        // Les mesures vides isolées ne deviennent un multi-repos de un que si
        // la partition entière en est faite (mise en page de MuseScore).
        if !self.score.measures.iter().all(is_empty_measure) {
            return;
        }
        let mut covered_until = 0usize;
        for index in 0..self.score.measures.len() {
            if index < covered_until {
                continue;
            }
            if let Some(count) = self.score.measures[index].multi_measure_rest {
                covered_until = index + usize::from(count);
                continue;
            }
            if is_empty_measure(&self.score.measures[index]) {
                self.score.measures[index].multi_measure_rest = Some(1);
                for staff in 0..self.score.staves.len() {
                    self.score.measures[index]
                        .mmrests
                        .set(StaffId::from_index(staff), 1);
                }
                covered_until = index + 1;
            }
        }
    }

    /// Ajuste le crochet des n-olets une fois leur imbrication connue.
    ///
    /// Un n-olet sans enfant ne porte pas de crochet (notes groupées par
    /// ligature) ; un n-olet qui en contient un en porte un. Le `<bracket>`
    /// explicite du fichier reste prioritaire.
    fn adjust_tuplet_brackets(&mut self) {
        let mut has_child = vec![false; self.score.tuplets.len()];
        for tuplet in &self.score.tuplets {
            if let Some(parent) = tuplet.parent {
                if let Some(entry) = has_child.get_mut(parent.index()) {
                    *entry = true;
                }
            }
        }
        for index in 0..self.score.tuplets.len() {
            if self
                .explicit_tuplet_brackets
                .get(index)
                .copied()
                .unwrap_or(false)
            {
                continue;
            }
            if has_child[index] {
                self.score.tuplets[index].bracket = true;
            }
        }
    }

    /// Crée les mesures manquantes jusqu'à `index` et renvoie son index.
    fn ensure_measure(&mut self, index: usize, tick: Fraction) -> usize {
        while self.score.measures.len() <= index {
            let number = self.score.measures.len();
            let (start, nominal_len) = match self.score.measures.last() {
                Some(last) => (last.end_tick(), last.nominal_len),
                None => (tick, Fraction::new(4, 4)),
            };
            self.score
                .add_measure(Measure::new(number, start, nominal_len));
        }
        index
    }

    /// Convertit un tick de fichier (480 par noire) en fraction de ronde.
    ///
    /// `ReadContext::fileDivision` : met à l'échelle par
    /// `Constants::DIVISION` quand `<Division>` diffère de 480.
    fn file_tick(&self, ticks: i32) -> Fraction {
        let division = i64::from(self.file_division.max(1));
        let scaled = (i64::from(ticks) * i64::from(scoretk_core::model::DEFAULT_DIVISION)
            + division / 2)
            / division;
        Fraction::from_ticks(scaled, xml::TICKS_PER_WHOLE)
    }

    /// Donne une clef explicite aux portées dont la première mesure n'en a pas.
    ///
    /// MuseScore n'écrit ni `<Clef>` dans la première mesure ni l'information
    /// équivalente dans le modèle : la clef par défaut de la portée (déclarée
    /// par `<defaultClef>` ou le groupe de `StaffType`, sinon sol) est celle que
    /// l'export MusicXML écrit dans `<attributes>`. On la matérialise par un
    /// segment `HeaderClef`, seul endroit où le modèle sait ranger une clef.
    fn apply_default_clefs(&mut self) {
        if self.score.measures.is_empty() {
            return;
        }
        let start = self.score.measures[0].start_tick;
        for staff in 0..self.score.staves.len() {
            let clef = self
                .staff_clefs
                .get(staff)
                .copied()
                .flatten()
                .unwrap_or(Clef::new(ClefType::G));
            let track = Track::from_raw((staff * VOICES) as u32);
            let has_clef = self.score.measures[0].segments.iter().any(|segment| {
                segment.kind.is_clef_type()
                    && segment.tick == start
                    && segment.element(track).is_some()
            });
            if has_clef {
                continue;
            }
            measure::segment_mut(&mut self.score.measures[0], SegmentType::HeaderClef, start)
                .set_element(track, SegmentItem::Clef(clef));
        }
    }

    /// Développe les mesures `<RepeatMeasure>`.
    ///
    /// Le contenu de la mesure répétée est recopié depuis la précédente, comme
    /// le fait l'export de MuseScore en repointant la mesure ; voir
    /// [`super::measure_repeat::expand`].
    fn expand_measure_repeats(&mut self) {
        for repeat in std::mem::take(&mut self.measure_repeats) {
            super::measure_repeat::expand(&mut self.score, &repeat);
        }
    }
}

/// Vrai si la mesure ne contient qu'un silence de mesure entière.
fn is_empty_measure(measure: &Measure) -> bool {
    if !measure.repeat_marks.is_empty() {
        return false;
    }
    if measure.start_bar_line != BarLineType::Normal || measure.end_bar_line != BarLineType::Normal
    {
        return false;
    }
    let mut rest = false;
    for segment in &measure.segments {
        for (_, item) in segment.iter_elements() {
            match item {
                SegmentItem::ChordRest(chord_rest) if chord_rest.is_full_measure_rest() => {
                    rest = true;
                }
                SegmentItem::ChordRest(_) => return false,
                _ => {}
            }
        }
    }
    rest
}

/// Transposition de l'instrument porté par une portée.
pub(crate) fn instrument_transpose(score: &Score, staff: usize) -> Transpose {
    score
        .staves
        .get(staff)
        .map(|staff| staff.part.index())
        .and_then(|part| score.parts.get(part))
        .and_then(|part| part.instrument.transpose)
        .unwrap_or_default()
}

#[cfg(test)]
mod meta_tests {
    /// `ExportMusicXml::work` (`exportmusicxml.cpp:6522-6524`) écrit
    /// `<movement-number>` depuis le metaTag `movementNumber`. Le lecteur 4.x
    /// le lit déjà ; le lecteur 3.x l'ignorait (4 fichiers Vivaldi RV 594).
    #[test]
    fn mouvement_numero_du_metatag_3x() {
        let xml = br#"<museScore version="3.01"><Score>
          <metaTag name="movementNumber">2</metaTag>
          <metaTag name="movementTitle">Donec ponam</metaTag>
          <Division>480</Division>
          </Score></museScore>"#;
        let container = crate::MsczContainer::from_bytes(xml).expect("conteneur");
        let score = crate::read::read_score(&container).expect("lecture");
        assert_eq!(score.metadata.movement_number, "2");
        assert_eq!(score.metadata.movement_title, "Donec ponam");
    }
}
