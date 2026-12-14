// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier ne porte pas de code C++ : il détecte, dans un document LilyPond,
// le second `\score` qui ne produit que du MIDI et dont la musique est la même
// que la partition gravée, enveloppée dans `\transpose`. D'après la Notation
// Reference de LilyPond 2.26 : §1.2.2 (« \transpose frompitch topitch musicexpr
// » transposes the interval), §24.3 (« a \score block that contains music and a
// \midi block but no \layout block produces a MIDI output file only ») et
// §20.2 (plusieurs `\score` dans un même fichier). Réécrit en Rust en 2026.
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

//! Détection structurelle des différences de lecture d'une partition MIDI.
//!
//! La partition gravée fournit le modèle ; un `\score` portant `\midi` ne sert
//! qu'à renseigner la lecture. On ne retient un écart que si, après avoir
//! retiré les enveloppes `\transpose`, `\unfoldRepeats` et `\removeWithTag`,
//! les voix des deux partitions sont **structurellement égales** (mêmes
//! variables, mêmes notes, mêmes durées). Les paroles et les groupes sans
//! notes n'apparaissent souvent que dans la gravure. Toute autre différence —
//! une note changée, un nombre de voix différent — fait renoncer à
//! l'enregistrement : la lecture joue alors simplement la partition gravée.
//!
//! `\unfoldRepeats` ne change que la lecture (`scm/music-functions.scm:408-438`)
//! : l'enveloppe est retirée où qu'elle soit au-dessus des voix avant la
//! comparaison. Les deux écarts peuvent se cumuler : un score MIDI transpose
//! **et** déplie la même musique.

use crate::ast::{Context, Music, PitchSpec, ScoreAst, TagFilter};

/// Écart chromatique en demi-tons d'un `\transpose de vers`.
///
/// Même calcul que `events::transpose_delta` : octave `* 12`, degré selon
/// `[0, 2, 4, 5, 7, 9, 11]`, altération en demi-tons (Notation Reference
/// §1.2.2 : les hauteurs d'entrée sont absolues et les enharmonies comptent).
fn delta(from: &PitchSpec, to: &PitchSpec) -> i32 {
    let semitones = |pitch: &PitchSpec| {
        [0, 2, 4, 5, 7, 9, 11][usize::from(pitch.step.min(6))] + i32::from(pitch.alter)
    };
    semitones(to) - semitones(from) + 12 * (i32::from(to.octave) - i32::from(from.octave))
}

/// Forme jouée : nombre de voix par portée, ignoree pour la lecture.
///
/// Les groupes sans notes (`\new Lyrics`, grilles d'harmonies) et le choix
/// entre `\new Voice` direct et `\new Staff` d'une voix ne changent pas le MIDI
/// (`partituer.ly` grave ses paroles dans quatre `\new Lyrics` que le score
/// MIDI ne reprend pas).
fn shape(score: &ScoreAst) -> Vec<Vec<usize>> {
    score
        .groups
        .iter()
        .map(|group| {
            group
                .staves
                .iter()
                .map(|staff| staff.voices.len())
                .collect::<Vec<_>>()
        })
        .filter(|voices| voices.iter().any(|count| *count > 0))
        .collect()
}

/// Musique de toutes les voix, dans l'ordre des groupes, portées et voix.
fn voices(score: &ScoreAst) -> Vec<&Music> {
    score
        .groups
        .iter()
        .flat_map(|group| group.staves.iter())
        .flat_map(|staff| staff.voices.iter())
        .map(|voice| &voice.music)
        .collect()
}

/// Retire les `\transpose` de tête d'une musique de voix et renvoie leur écart
/// cumulé. Les enveloppes `\fixed` et `\relative` sont conservées à leur
/// place : ce sont les seules que `parser::score_groups_in` empile avec
/// `\transpose` autour d'une voix de `\score`.
fn strip_transposes(music: &Music) -> (i32, Music) {
    match music {
        Music::Context(Context::Transpose {
            from, to, music, ..
        }) => {
            let (reste, interieur) = strip_transposes(music);
            (delta(from, to) + reste, interieur)
        }
        Music::Context(Context::Fixed { reference, music }) => {
            let (ecart, interieur) = strip_transposes(music);
            (
                ecart,
                Music::Context(Context::Fixed {
                    reference: *reference,
                    music: Box::new(interieur),
                }),
            )
        }
        Music::Context(Context::Relative {
            reference,
            chain,
            music,
        }) => {
            let (ecart, interieur) = strip_transposes(music);
            (
                ecart,
                Music::Context(Context::Relative {
                    reference: *reference,
                    chain: *chain,
                    music: Box::new(interieur),
                }),
            )
        }
        _ => (0, music.clone()),
    }
}

/// Retire **tous** les `\unfoldRepeats` d'une musique de voix et signale s'il
/// en existait un. `unfold-repeats` (`scm/music-functions.scm:408-438`) ne
/// réécrit que la lecture, jamais la musique écrite : pour comparer deux
/// partitions à l'identique, l'enveloppe doit disparaître où qu'elle soit
/// au-dessus des voix. Elle ne l'est pas toujours en tête de la musique de
/// voix : `\new Voice { \voiceOne \unfoldRepeats \soprano }` la place après
/// `\voiceOne`, donc dans une séquence, et `\unfoldRepeats << \new Voice … >>`
/// dans une portée. On descend donc à travers les séquences, les simultanées
/// et les enveloppes transparentes (`\transpose`, `\fixed`, `\relative`,
/// `\tag`, filtres).
fn strip_unfold(music: &Music) -> (Music, bool) {
    match music {
        Music::Context(Context::UnfoldRepeats { music }) => {
            let (interieur, _) = strip_unfold(music);
            (interieur, true)
        }
        Music::Context(Context::Transpose {
            from,
            to,
            absolute,
            music,
        }) => {
            let (interieur, trouve) = strip_unfold(music);
            (
                Music::Context(Context::Transpose {
                    from: *from,
                    to: *to,
                    absolute: *absolute,
                    music: Box::new(interieur),
                }),
                trouve,
            )
        }
        Music::Context(Context::Fixed { reference, music }) => {
            let (interieur, trouve) = strip_unfold(music);
            (
                Music::Context(Context::Fixed {
                    reference: *reference,
                    music: Box::new(interieur),
                }),
                trouve,
            )
        }
        Music::Context(Context::Relative {
            reference,
            chain,
            music,
        }) => {
            let (interieur, trouve) = strip_unfold(music);
            (
                Music::Context(Context::Relative {
                    reference: *reference,
                    chain: *chain,
                    music: Box::new(interieur),
                }),
                trouve,
            )
        }
        Music::Context(Context::Harmonic { semitones, music }) => {
            let (interieur, trouve) = strip_unfold(music);
            (
                Music::Context(Context::Harmonic {
                    semitones: *semitones,
                    music: Box::new(interieur),
                }),
                trouve,
            )
        }
        Music::Context(Context::NonRelative { music }) => {
            let (interieur, trouve) = strip_unfold(music);
            (
                Music::Context(Context::NonRelative {
                    music: Box::new(interieur),
                }),
                trouve,
            )
        }
        // `\unfoldRepeats { … }` et `\unfoldRepeats << … >>` laissent après
        // retrait une séquence ou une simultanée imbriquée dans une autre :
        // les deux constructions sont associatives (`sequential_music`,
        // `simultaneous_music` de `lily/parser.yy`), donc on aplatit pour que
        // la comparaison retrouve la forme de l'autre partition.
        Music::Seq(items) => {
            let (items, trouve) = strip_unfold_list(items);
            let mut aplatis = Vec::with_capacity(items.len());
            for item in items {
                match item {
                    Music::Seq(interieur) => aplatis.extend(interieur),
                    other => aplatis.push(other),
                }
            }
            (Music::Seq(aplatis), trouve)
        }
        Music::Sim(items) => {
            let (items, trouve) = strip_unfold_list(items);
            let mut aplatis = Vec::with_capacity(items.len());
            for item in items {
                match item {
                    Music::Sim(interieur) => aplatis.extend(interieur),
                    other => aplatis.push(other),
                }
            }
            (Music::Sim(aplatis), trouve)
        }
        Music::SimVoices(items) => {
            let (items, trouve) = strip_unfold_list(items);
            (Music::SimVoices(items), trouve)
        }
        Music::Tag { tags, music } => {
            let (interieur, trouve) = strip_unfold(music);
            (
                Music::Tag {
                    tags: tags.clone(),
                    music: Box::new(interieur),
                },
                trouve,
            )
        }
        Music::Filtered {
            filter,
            wanted,
            groups,
            music,
        } => {
            let (interieur, trouve) = strip_unfold(music);
            (
                Music::Filtered {
                    filter: *filter,
                    wanted: wanted.clone(),
                    groups: groups.clone(),
                    music: Box::new(interieur),
                },
                trouve,
            )
        }
        // `<< \new Voice … >>` dans une portée reste une musique de voix
        // contenant les groupes imbriqués : l'enveloppe peut se trouver dans
        // la musique d'un de ces groupes.
        Music::New(group) => {
            let mut group = (**group).clone();
            let mut trouve = false;
            for staff in &mut group.staves {
                for voice in &mut staff.voices {
                    let (music, vu) = strip_unfold(&voice.music);
                    voice.music = music;
                    trouve |= vu;
                }
            }
            (Music::New(Box::new(group)), trouve)
        }
        other => (other.clone(), false),
    }
}

/// Retire les `\removeWithTag` de la partition MIDI et collecte les tags écartés.
///
/// `remove-with-tag` (`scm/music-functions.scm`) applique son prédicat à chaque
/// expression musicale ; comme `\unfoldRepeats`, il ne change que la lecture
/// quand la musique est par ailleurs la même que celle de la gravure. Les notes
/// portant ces tags restent au modèle (la gravure les contient) mais ne doivent
/// plus être jouées : l'écrivain MIDI respecte `Note::playback.play`.
fn strip_removed_tags(music: &Music, removed: &mut Vec<String>) -> Music {
    match music {
        Music::Filtered {
            filter: TagFilter::Remove,
            wanted,
            music,
            ..
        } => {
            for tag in wanted {
                if !removed.contains(tag) {
                    removed.push(tag.clone());
                }
            }
            strip_removed_tags(music, removed)
        }
        Music::Filtered {
            filter,
            wanted,
            groups,
            music,
        } => Music::Filtered {
            filter: *filter,
            wanted: wanted.clone(),
            groups: groups.clone(),
            music: Box::new(strip_removed_tags(music, removed)),
        },
        Music::Tag { tags, music } => Music::Tag {
            tags: tags.clone(),
            music: Box::new(strip_removed_tags(music, removed)),
        },
        Music::Seq(items) => Music::Seq(
            items
                .iter()
                .map(|item| strip_removed_tags(item, removed))
                .collect(),
        ),
        Music::Sim(items) => Music::Sim(
            items
                .iter()
                .map(|item| strip_removed_tags(item, removed))
                .collect(),
        ),
        Music::SimVoices(items) => Music::SimVoices(
            items
                .iter()
                .map(|item| strip_removed_tags(item, removed))
                .collect(),
        ),
        Music::New(group) => {
            let mut group = (**group).clone();
            for staff in &mut group.staves {
                for voice in &mut staff.voices {
                    voice.music = strip_removed_tags(&voice.music, removed);
                }
            }
            Music::New(Box::new(group))
        }
        other => other.clone(),
    }
}

/// Écarts de lecture d'un couple « partition gravée / partition MIDI ».
pub(crate) struct Differences {
    /// `\transpose` de la partition MIDI moins celui de la partition gravée.
    pub transposition: Option<i32>,
    /// La partition MIDI déplie les reprises de la même musique.
    pub unfold_repeats: bool,
    /// Tags retirés par `\removeWithTag` dans la partition MIDI.
    pub removed_tags: Vec<String>,
}

/// Différences structurelles entre la gravure et le score qui écrit le MIDI.
///
/// Renvoie `None` sauf si les deux partitions ont la même forme jouée et la
/// même musique une fois les `\transpose`, `\unfoldRepeats` et
/// `\removeWithTag` retirés. La même musique sans aucun de ces écarts donne
/// des différences vides : le score MIDI peut malgré tout porter un
/// `\midi { \tempo }`. Les paroles du score MIDI peuvent manquer : elles
/// ne changent pas la lecture. L'intervalle renvoyé est celui de la partition
/// MIDI **moins** celui de la partition gravée : les deux peuvent porter un
/// `\transpose` (l'identité `\transpose c c` est courante dans les fichiers de
/// `musicxml2ly`).
pub(crate) fn detect(engraved: &ScoreAst, midi: &ScoreAst) -> Option<Differences> {
    if engraved.groups.is_empty()
        || (!midi.lyrics.is_empty() && engraved.lyrics != midi.lyrics)
        || shape(engraved) != shape(midi)
    {
        return None;
    }
    let graves = voices(engraved);
    let joues = voices(midi);
    if graves.is_empty() || graves.len() != joues.len() {
        return None;
    }
    let mut intervalle: Option<i32> = None;
    let mut transpose_trouve = false;
    let mut unfold_trouve = false;
    let mut removed_tags: Vec<String> = Vec::new();
    for (grave, joue) in graves.iter().zip(joues.iter()) {
        let (grave, _) = strip_unfold(grave);
        let (joue, unfold_joue) = strip_unfold(joue);
        unfold_trouve |= unfold_joue;
        let joue = strip_removed_tags(&joue, &mut removed_tags);
        let (ecart_grave, nu_grave) = strip_transposes(&grave);
        let (ecart_joue, nu_joue) = strip_transposes(&joue);
        if ecart_grave != 0 || ecart_joue != 0 {
            transpose_trouve = true;
        }
        if nu_grave != nu_joue {
            // Une différence ailleurs que dans les enveloppes structurelles :
            // la partition MIDI n'est pas la même musique, on ne retient rien.
            return None;
        }
        let ecart = ecart_joue - ecart_grave;
        match intervalle {
            None => intervalle = Some(ecart),
            Some(precedent) if precedent != ecart => return None,
            Some(_) => {}
        }
    }
    Some(Differences {
        transposition: transpose_trouve.then_some(intervalle.unwrap_or(0)),
        unfold_repeats: unfold_trouve,
        removed_tags,
    })
}

/// [`strip_unfold`] sur une liste de musiques (séquence ou simultanée).
fn strip_unfold_list(items: &[Music]) -> (Vec<Music>, bool) {
    let mut trouve = false;
    let items = items
        .iter()
        .map(|item| {
            let (item, vu) = strip_unfold(item);
            trouve |= vu;
            item
        })
        .collect();
    (items, trouve)
}
