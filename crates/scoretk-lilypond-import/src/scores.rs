// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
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

//! Liste des partitions candidates d'un fichier LilyPond.
//!
//! Un même fichier porte souvent plusieurs `\score` : la gravure, un `\score`
//! `\midi` seul (fréquemment sous `\unfoldRepeats` et/ou `\transpose`), puis les
//! variantes d'autres `\book`. Le lecteur choisit aujourd'hui la gravure ; ce
//! module rend ce choix visible et permet à l'appelant de sélectionner une
//! autre partition par son index, sans modifier l'ordre des jetons ni la
//! numérotation des `\book`.

use std::cmp::Reverse;

use crate::ast::{GroupKind, Music, ScoreAst};

/// Une partition lisible dans le fichier, avec les indices de son choix.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScoreCandidate {
    /// Index stable, dans l'ordre du fichier (`\book` compris). C'est la clé
    /// de `--ly-score`, de `lyScore` et de `set ly-score`.
    pub index: usize,
    /// `\book`/`\bookpart` d'appartenance, 0-basé dans l'ordre du fichier ;
    /// `None` pour un `\score` ou une musique de haut niveau hors `\book`.
    pub book: Option<usize>,
    /// `bookOutputSuffix` du `\header` du `\book`, s'il est déclaré.
    pub book_output_suffix: Option<String>,
    /// Titre (`title` du `\header` du `\score`, du `\book` ou du fichier).
    pub title: Option<String>,
    /// Movement/piece (`piece` du `\header` du `\score`, s'il est déclaré).
    pub piece: Option<String>,
    /// Nombre de portées du groupe construit par le lecteur.
    pub staves: usize,
    /// Types de groupes dans l'ordre du fichier (`Staff`, `PianoStaff`…).
    pub group_types: Vec<String>,
    /// Nombre d'éléments rythmiques (notes et silences), mesure de complétude.
    pub elements: usize,
    /// Bloc `\layout` présent : LilyPond grave cette partition.
    pub has_layout: bool,
    /// Bloc `\midi` seul, sans `\layout` : partition jouée, non gravée.
    pub midi_only: bool,
    /// `\unfoldRepeats` enveloppe la musique de cette partition.
    pub unfold_repeats: bool,
    /// `\transpose` enveloppe la musique de cette partition.
    pub transpose: bool,
    /// Bloc `\score` explicite, par opposition à une expression de haut niveau.
    pub explicit: bool,
    /// Ligne du premier jeton, 1-basée.
    pub line: u32,
    /// Colonne du premier jeton, 1-basée.
    pub column: u32,
    /// Vrai pour la partition recommandée (une seule par fichier).
    pub recommended: bool,
}

/// Liste complète des partitions d'un fichier et recommandation du lecteur.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScoreCandidates {
    /// Candidats, dans l'ordre du fichier.
    pub scores: Vec<ScoreCandidate>,
    /// Index recommandé, ou `None` pour un fichier sans musique lisible.
    pub recommended: Option<usize>,
}

impl ScoreCandidates {
    /// Marque la recommandation et renvoie la liste. Appelé par le lecteur
    /// après le choix effectif : les champs `recommended` restent cohérents
    /// même quand l'appelant sélectionne une autre partition.
    pub(crate) fn with_recommendation(mut self) -> Self {
        self.recommended = recommend(&self.scores);
        for (index, candidate) in self.scores.iter_mut().enumerate() {
            candidate.recommended = Some(index) == self.recommended;
        }
        self
    }

    /// Liste d'une ligne par candidat, avec `*` sur la recommandation.
    ///
    /// Format stable partagé par la CLI (`--ly-list-scores`) et par le
    /// protocole du serveur de gravure (`scores <chemin>`).
    pub fn to_lines(&self) -> Vec<String> {
        self.scores
            .iter()
            .map(|candidate| {
                let mut flags = Vec::new();
                if candidate.has_layout {
                    flags.push("layout");
                }
                if candidate.midi_only {
                    flags.push("midi-only");
                }
                if candidate.unfold_repeats {
                    flags.push("unfold-repeats");
                }
                if candidate.transpose {
                    flags.push("transpose");
                }
                if !candidate.explicit {
                    flags.push("implicit");
                }
                let book = candidate
                    .book
                    .map_or_else(|| "-".to_owned(), |book| book.to_string());
                let groups = candidate.group_types.join(",");
                let mut line = format!(
                    "{:>2} {} book={book} staves={} elements={} groups={groups}",
                    candidate.index,
                    if candidate.recommended { "*" } else { " " },
                    candidate.staves,
                    candidate.elements,
                );
                if !flags.is_empty() {
                    line.push_str(" flags=");
                    line.push_str(&flags.join(","));
                }
                for (name, value) in [
                    ("title", &candidate.title),
                    ("piece", &candidate.piece),
                    ("suffix", &candidate.book_output_suffix),
                ] {
                    if let Some(value) = value {
                        line.push_str(&format!(" {name}={}", quote(value)));
                    }
                }
                line
            })
            .collect()
    }

    /// Sérialisation JSON (sans dépendance, pour l'API wasm).
    pub fn to_json(&self) -> String {
        let scores = self
            .scores
            .iter()
            .map(|candidate| {
                format!(
                    "{{\"index\":{},\"book\":{},\"bookOutputSuffix\":{},\"title\":{},\
                     \"piece\":{},\"staves\":{},\"groupTypes\":{},\"elements\":{},\
                     \"layout\":{},\"midiOnly\":{},\"unfoldRepeats\":{},\"transpose\":{},\
                     \"explicit\":{},\"line\":{},\"column\":{},\"recommended\":{}}}",
                    candidate.index,
                    json_option_usize(candidate.book),
                    json_option_str(candidate.book_output_suffix.as_deref()),
                    json_option_str(candidate.title.as_deref()),
                    json_option_str(candidate.piece.as_deref()),
                    candidate.staves,
                    json_strings(&candidate.group_types),
                    candidate.elements,
                    candidate.has_layout,
                    candidate.midi_only,
                    candidate.unfold_repeats,
                    candidate.transpose,
                    candidate.explicit,
                    candidate.line,
                    candidate.column,
                    candidate.recommended,
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        format!(
            "{{\"recommended\":{},\"scores\":[{scores}]}}",
            json_option_usize(self.recommended)
        )
    }
}

/// Nom lisible d'un type de groupe, tel qu'annoncé dans la liste.
pub(crate) fn group_type_name(kind: &GroupKind) -> &'static str {
    match kind {
        GroupKind::Staff => "Staff",
        GroupKind::PianoStaff => "PianoStaff",
        GroupKind::ChoirStaff => "ChoirStaff",
        GroupKind::StaffGroup => "StaffGroup",
        GroupKind::Voice => "Voice",
        GroupKind::ChordNames { .. } => "ChordNames",
        GroupKind::Other => "Other",
    }
}

/// Compte les éléments rythmiques d'une expression musicale.
pub(crate) fn count_elements(music: &Music) -> usize {
    match music {
        Music::Empty | Music::Context(_) | Music::Lyrics(_) | Music::Unknown(_) => 0,
        Music::Chord(_) => 1,
        Music::Seq(items) | Music::Sim(items) | Music::SimVoices(items) => {
            items.iter().map(count_elements).sum()
        }
        Music::New(group) => group
            .staves
            .iter()
            .flat_map(|staff| staff.voices.iter())
            .map(|voice| count_elements(&voice.music))
            .sum(),
        Music::Tag { music, .. } | Music::Filtered { music, .. } => count_elements(music),
    }
}

/// Statistiques d'une partition, calculées à partir de son arbre.
pub(crate) fn score_stats(score: &ScoreAst) -> (usize, Vec<String>, usize) {
    let staves = score.groups.iter().map(|group| group.staves.len()).sum();
    let group_types = score
        .groups
        .iter()
        .map(|group| group_type_name(&group.kind).to_owned())
        .collect();
    let elements = score
        .groups
        .iter()
        .flat_map(|group| group.staves.iter())
        .flat_map(|staff| staff.voices.iter())
        .map(|voice| count_elements(&voice.music))
        .sum();
    (staves, group_types, elements)
}

/// Choix de la partition à lire.
///
/// Les partitions `\midi` seules et celles qui déplient les reprises sont
/// exclues : ce sont des vues de lecture d'une gravure, pas la partition à
/// afficher. Parmi les survivantes, la règle historique reste la base (les
/// `\score` explicites avant la musique de haut niveau), puis `\layout` est
/// préféré et enfin la partition qui porte le plus de portées. À égalité, la
/// première du fichier gagne ; le nombre d'éléments est annoncé mais ne
/// départage pas (une voix fournie par une variable n'est pas comptée). Si
/// toutes les partitions sont exclues, on
/// retombe sur la règle historique plutôt que de ne rien lire.
pub(crate) fn recommend(scores: &[ScoreCandidate]) -> Option<usize> {
    if scores.is_empty() {
        return None;
    }
    let eligible: Vec<&ScoreCandidate> = scores
        .iter()
        .filter(|candidate| !candidate.midi_only && !candidate.unfold_repeats)
        .collect();
    if !eligible.is_empty() {
        let mut best = eligible[0];
        for candidate in eligible.iter().skip(1) {
            if rank(candidate) < rank(best) {
                best = candidate;
            }
        }
        return Some(best.index);
    }
    // Repli : règle historique, pour un fichier qui ne contient qu'un `\score`
    // MIDI ou qu'une musique dépliée.
    let engraved = |candidate: &ScoreCandidate| candidate.has_layout || !candidate.midi_only;
    scores
        .iter()
        .find(|candidate| candidate.explicit && engraved(candidate))
        .or_else(|| scores.iter().find(|candidate| engraved(candidate)))
        .or_else(|| scores.iter().find(|candidate| candidate.explicit))
        .map(|candidate| candidate.index)
        .or(Some(0))
}

fn rank(candidate: &ScoreCandidate) -> (u8, Reverse<u8>, Reverse<usize>) {
    // La règle historique reste la base : `\score` explicite gravé, puis
    // musique de haut niveau gravée, puis les scores de jeu. `\layout` est
    // préféré à l'intérieur d'une classe, puis le nombre de portées ; à égalité
    // le premier du fichier gagne (les éléments sont annoncés mais ne
    // départagent pas : une voie fournie par une variable n'est pas comptée).
    let engraved = candidate.has_layout || !candidate.midi_only;
    let class = match (candidate.explicit, engraved) {
        (true, true) => 0,
        (false, true) => 1,
        (true, false) => 2,
        (false, false) => 3,
    };
    (
        class,
        Reverse(u8::from(candidate.has_layout)),
        Reverse(candidate.staves),
    )
}

fn json_option_usize(value: Option<usize>) -> String {
    value.map_or_else(|| "null".to_owned(), |value| value.to_string())
}

fn json_option_str(value: Option<&str>) -> String {
    value.map_or_else(|| "null".to_owned(), json_string)
}

fn json_strings(values: &[String]) -> String {
    format!(
        "[{}]",
        values
            .iter()
            .map(|value| json_string(value))
            .collect::<Vec<_>>()
            .join(",")
    )
}

fn json_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if ch.is_control() => out.push_str(&format!("\\u{:04x}", ch as u32)),
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}

fn quote(value: &str) -> String {
    format!("\"{}\"", value.replace('"', "\\\""))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(
        index: usize,
        explicit: bool,
        layout: bool,
        midi: bool,
        unfold: bool,
    ) -> ScoreCandidate {
        ScoreCandidate {
            index,
            book: None,
            book_output_suffix: None,
            title: None,
            piece: None,
            staves: 1,
            group_types: vec!["Staff".to_owned()],
            elements: 4,
            has_layout: layout,
            midi_only: midi,
            unfold_repeats: unfold,
            transpose: false,
            explicit,
            line: 1,
            column: 1,
            recommended: false,
        }
    }

    #[test]
    fn recommendation_skips_midi_only_and_unfolded_scores() {
        let scores = vec![
            candidate(0, true, true, false, false),
            candidate(1, true, false, true, true),
            candidate(2, true, false, true, false),
            candidate(3, false, true, false, false),
        ];
        assert_eq!(recommend(&scores), Some(0));
    }

    #[test]
    fn recommendation_prefers_layout_then_completeness() {
        let mut scores = vec![
            candidate(0, true, false, false, false),
            candidate(1, true, true, false, false),
        ];
        scores[0].staves = 4;
        scores[0].elements = 100;
        assert_eq!(recommend(&scores), Some(1), "layout wins over completeness");
        scores[1].has_layout = false;
        assert_eq!(recommend(&scores), Some(0), "the richer score then wins");
    }

    #[test]
    fn recommendation_falls_back_to_the_historical_rule() {
        let scores = vec![candidate(0, true, false, true, true)];
        assert_eq!(recommend(&scores), Some(0));
    }

    #[test]
    fn json_escapes_titles_and_uses_null_for_absent_fields() {
        let mut candidates = ScoreCandidates::default();
        candidates
            .scores
            .push(candidate(0, true, true, false, false));
        candidates.scores[0].title = Some("A \"quoted\" title".to_owned());
        let json = candidates.with_recommendation().to_json();
        assert!(json.contains("\"recommended\":0"));
        assert!(json.contains("\"title\":\"A \\\"quoted\\\" title\""));
        assert!(json.contains("\"book\":null"));
        assert!(json.contains("\"recommended\":true"));
    }
}
