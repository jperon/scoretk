// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// This program is free software: you can redistribute it and/or modify it
// under the terms of the GNU General Public License version 3 as published by
// the Free Software Foundation.
//
// You should have received a copy of the GNU General Public License along with
// this program. If not, see <https://www.gnu.org/licenses/gpl-3.0.html>.

//! Diagnostic des paires de syllabes trop proches sur une même ligne.
//!
//! Le compteur travaille sur la grille réellement dessinée (`shared_measures`,
//! `shared_event_x`), donc il mesure les mêmes positions x que le SVG, sans
//! dépendre de l'association entre un glyphe et sa syllabe. Il ne modifie pas
//! la gravure : il sert de test et d'outil de mesure.

use alloc::vec::Vec;

use scoretk_core::model::{LyricsSyllabic, StyleSettings};

use crate::atoms::{MeasureAtom, TextMetrics};
use crate::breaking::SystemPlan;
use crate::layout::{shared_event_x, shared_measures, text_ink_bounds, PageSpec};
use crate::style::SP;

/// Une paire de syllabes voisines qui n'a pas sa distance minimale.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LyricCollision {
    pub staff: usize,
    pub system: usize,
    pub verse: usize,
    pub first_measure: usize,
    pub first_text: alloc::string::String,
    pub second_measure: usize,
    pub second_text: alloc::string::String,
    /// Écart d'encre entre les deux syllabes, en 1/1024 de portée.
    pub ink_gap: i32,
    /// Écart minimal exigé (0,25 sp, ou place du trait d'union).
    pub required: i32,
}

#[derive(Clone)]
struct Syllable {
    x: i32,
    measure: usize,
    text: alloc::string::String,
    syllabic: LyricsSyllabic,
}

/// Toutes les paires en défaut, dans l'ordre de gravure.
pub fn collisions(
    atoms: &[Vec<MeasureAtom>],
    systems: &[SystemPlan],
    spec: &PageSpec,
    style: &StyleSettings,
) -> Vec<LyricCollision> {
    let mut out = Vec::new();
    let em = TextMetrics::from_page(spec).lyric_em;
    // L'indentation décale toutes les syllabes d'un système de la même
    // quantité : les écarts entre syllabes n'en dépendent pas.
    let min_distance = ((style.lyrics_min_distance_sp * SP as f64) as i32).max(SP / 10);
    let dash_min = (style.lyrics_dash_min_length_sp * SP as f64) as i32;
    let dash_pad = (style.lyrics_dash_pad_sp * SP as f64) as i32;
    for (system_index, system) in systems.iter().enumerate() {
        let grids = shared_measures(atoms, system);
        for (staff, staff_atoms) in atoms.iter().enumerate() {
            let mut by_verse: Vec<Vec<Syllable>> = Vec::new();
            let mut measure_x = 0;
            for (offset, atom) in staff_atoms[system.first..system.first + system.count]
                .iter()
                .enumerate()
            {
                let grid = &grids[offset];
                measure_x += grid.lead;
                for event in &atom.events {
                    let x = shared_event_x(event, grid, measure_x);
                    for lyric in &event.lyrics {
                        if lyric.text.is_empty() {
                            continue;
                        }
                        if by_verse.len() <= lyric.verse {
                            by_verse.resize(lyric.verse + 1, Vec::new());
                        }
                        by_verse[lyric.verse].push(Syllable {
                            x,
                            measure: atom.ordinal,
                            text: lyric.text.clone(),
                            syllabic: lyric.syllabic,
                        });
                    }
                }
                measure_x += grid.xs.last().copied().unwrap_or(0);
            }
            for (verse, mut syllables) in by_verse.into_iter().enumerate() {
                syllables.sort_by_key(|syllable| syllable.x);
                for pair in syllables.windows(2) {
                    let (a, b) = (&pair[0], &pair[1]);
                    let (al, ar) = text_ink_bounds(&a.text, em, false, false);
                    let (bl, br) = text_ink_bounds(&b.text, em, false, false);
                    // `place_text_kind` centres the syllable on its ink box:
                    // the edge facing the neighbour is half the ink width
                    // from the note x, not the whole advance.
                    let ink_gap = b.x - a.x - (ar - al) / 2 - (br - bl) / 2;
                    let dash = matches!(a.syllabic, LyricsSyllabic::Begin | LyricsSyllabic::Middle);
                    let required = if dash { dash_min } else { min_distance };
                    // A dash needs its own length between the two pads.
                    let measured = if dash {
                        ink_gap - 2 * dash_pad
                    } else {
                        ink_gap
                    };
                    if measured < required {
                        let _ = bl;
                        out.push(LyricCollision {
                            staff,
                            system: system_index,
                            verse,
                            first_measure: a.measure,
                            first_text: a.text.clone(),
                            second_measure: b.measure,
                            second_text: b.text.clone(),
                            ink_gap,
                            required,
                        });
                    }
                }
            }
        }
    }
    out
}
