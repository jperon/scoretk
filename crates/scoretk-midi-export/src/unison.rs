// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier ne porte pas de code C++ : il reproduit dans l'écrivain MIDI la
// fusion des unissons de `Midi_walker::do_start_note` (`lily/midi-walker.cc`
// l. 85-115, LilyPond), modifié (réécrit en Rust) en 2026.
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

//! Fusion des attaches à l'unisson sur une même portée.
//!
//! LilyPond crée un `Midi_walker` par `Audio_staff` (`lily/midi-walker.cc`) :
//! deux voix d'une même portée écrivent donc dans la même piste MIDI. Quand
//! une seconde note de même hauteur démarre au même tick,
//! `do_start_note` (l. 95-115) la supprime (`note = 0`, l. 111) et ne garde
//! qu'une attaque. L'extinction retenue est la **plus tardive** :
//!
//! ```cpp
//! if (stop_note_queue[i].key < stop_ticks)
//!   {
//!     Midi_note_event e;
//!     e.val = stop_note_queue[i].val;
//!     e.key = stop_ticks;
//!     stop_note_queue[i].ignore_ = true;
//!     stop_note_queue.insert (e);
//!   }
//! note = 0;
//! ```
//!
//! (l. 104-112). La durée n'est donc ni celle de la première ni celle de la
//! dernière note, mais le maximum des deux.
//!
//! La fusion porte sur un seul `notes`/`syncs` de portée, avant
//! [`super::fixup`] : deux portées restent deux attaques, même d'une même
//! partie. Elle exige en outre le même canal MIDI : un second `Note On` de
//! même hauteur, même tick et même canal est un redoublement du même son,
//! alors que deux canaux peuvent porter deux instruments distincts. Enfin,
//! deux notes de même hauteur à des ticks différents ne sont pas fusionnées.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use super::render::{Event, EventKind};
use super::timemap::NoteSync;

/// Fusionne les attaques simultanées de même hauteur et de même canal dans
/// les évènements d'une **seule** portée, et met à jour leurs synchronisations.
///
/// `syncs` contient les attaques de cette portée dans l'ordre d'insertion du
/// rendu, donc une par `NoteOn` de `notes` (la carte est vide quand l'appelant
/// ne la demande pas : dans ce cas seule la performance est modifiée).
pub(crate) fn merge_same_staff_unisons(notes: &mut Vec<Event>, syncs: &mut Vec<NoteSync>) {
    // Appariement des `NoteOn` et des `NoteOff` dans l'ordre d'insertion :
    // `render_chord` écrit toujours l'extinction juste après son attaque, et
    // les portées sont rendues séparément. Une file par (canal, hauteur)
    // suffit même quand deux voix se chevauchent.
    let mut open: HashMap<(u8, u8), VecDeque<usize>> = HashMap::new();
    let mut ends: Vec<Option<(usize, i64)>> = vec![None; notes.len()];
    let mut onsets: Vec<(usize, u8, u8)> = Vec::new();
    for (seq, event) in notes.iter().enumerate() {
        match event.kind {
            EventKind::NoteOn {
                channel,
                key,
                velocity,
            } if velocity > 0 => {
                onsets.push((seq, channel, key));
                open.entry((channel, key)).or_default().push_back(seq);
            }
            EventKind::NoteOff { channel, key } => {
                if let Some(index) = open.entry((channel, key)).or_default().pop_front() {
                    ends[index] = Some((seq, event.tick));
                }
            }
            _ => {}
        }
    }
    // Le rendu enregistre une attaque dans la carte pour chaque `NoteOn`
    // local (les accords chiffrés sont ajoutés à la piste avant `notes`, et
    // n'ont pas de `NoteSync`).
    let sync_of: Vec<Option<usize>> = if syncs.is_empty() {
        vec![None; notes.len()]
    } else {
        onsets.iter().enumerate().fold(
            vec![None; notes.len()],
            |mut map, (position, &(seq, _, _))| {
                map[seq] = Some(position);
                map
            },
        )
    };
    debug_assert!(
        syncs.is_empty() || syncs.len() == onsets.len(),
        "attaques de la carte et NoteOn désalignés : {} vs {}",
        syncs.len(),
        onsets.len()
    );

    // groupes (tick, canal, hauteur) : seuls les groupes d'au moins deux
    // évènements sont des unissons à fusionner.
    let mut groups: BTreeMap<(i64, u8, u8), Vec<usize>> = BTreeMap::new();
    for &(seq, channel, key) in &onsets {
        groups
            .entry((notes[seq].tick, channel, key))
            .or_default()
            .push(seq);
    }

    let mut drop_events = HashSet::new();
    let mut drop_syncs = HashSet::new();
    for group in groups.values().filter(|group| group.len() > 1) {
        // Conservateur : la première attaque, comme dans `do_start_note`.
        let first = group[0];
        // Extinction conservée : celle du tick le plus tardif.
        let mut kept_off: Option<(usize, i64)> = None;
        let mut longest = sync_of[first]
            .map(|position| syncs[position].duration_ticks)
            .unwrap_or(0);
        for &seq in group {
            if let Some((off_seq, off_tick)) = ends[seq] {
                if kept_off.is_none_or(|(_, tick)| off_tick > tick) {
                    kept_off = Some((off_seq, off_tick));
                }
            }
            if let Some(position) = sync_of[seq] {
                longest = longest.max(syncs[position].duration_ticks);
            }
        }
        for &seq in group {
            if seq != first {
                drop_events.insert(seq);
            }
            if let Some((off_seq, _)) = ends[seq] {
                if kept_off.is_none_or(|(kept, _)| kept != off_seq) {
                    drop_events.insert(off_seq);
                }
            }
            if let Some(position) = sync_of[seq] {
                if position != sync_of[first].unwrap_or(position) {
                    drop_syncs.insert(position);
                }
            }
        }
        // L'extinction conservée est déjà datée du tick le plus tardif : les
        // autres sont supprimées ci-dessous (`do_start_note` déplace la fin de
        // la première note à `stop_ticks`, l. 105-109).
        debug_assert!(kept_off.is_none_or(|(_, tick)| tick >= notes[first].tick));
        if let Some(position) = sync_of[first] {
            syncs[position].duration_ticks = longest;
        }
    }

    let mut kept_events = Vec::with_capacity(notes.len() - drop_events.len().min(notes.len()));
    for (seq, event) in notes.drain(..).enumerate() {
        if !drop_events.contains(&seq) {
            kept_events.push(event);
        }
    }
    *notes = kept_events;
    if !syncs.is_empty() {
        let mut position = 0usize;
        syncs.retain(|_| {
            let keep = !drop_syncs.contains(&position);
            position += 1;
            keep
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(tick: i64, channel: u8, key: u8) -> Event {
        Event {
            tick,
            kind: EventKind::NoteOn {
                channel,
                key,
                velocity: 80,
            },
        }
    }
    fn off(tick: i64, channel: u8, key: u8) -> Event {
        Event {
            tick,
            kind: EventKind::NoteOff { channel, key },
        }
    }
    fn sync(tick: i64, pitch: u8, duration: i64) -> NoteSync {
        NoteSync {
            tick,
            time_us: 0,
            duration_ticks: duration,
            measure: 0,
            staff: 1,
            voice: 0,
            chord: 0,
            note: 0,
            pitch,
            pass: 1,
            grace: false,
            grace_index: None,
            grace_before: false,
            tremolo: false,
            source_offset: None,
            source_end: None,
        }
    }
    fn attacks(notes: &[Event]) -> Vec<(i64, u8)> {
        notes
            .iter()
            .filter_map(|event| match event.kind {
                EventKind::NoteOn { key, velocity, .. } if velocity > 0 => Some((event.tick, key)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn longest_off_wins_and_other_voices_are_dropped() {
        let mut notes = vec![on(0, 0, 60), off(479, 0, 60), on(0, 0, 60), off(959, 0, 60)];
        let mut syncs = vec![sync(0, 60, 479), sync(0, 60, 959)];
        merge_same_staff_unisons(&mut notes, &mut syncs);
        assert_eq!(attacks(&notes), vec![(0, 60)]);
        assert_eq!(notes[1], off(959, 0, 60));
        assert_eq!(syncs.len(), 1);
        assert_eq!(syncs[0].duration_ticks, 959);
    }

    #[test]
    fn repeated_pitch_and_other_channel_are_kept() {
        let mut notes = vec![
            on(0, 0, 60),
            off(479, 0, 60),
            on(480, 0, 60),
            off(959, 0, 60),
            on(0, 1, 60),
            off(959, 1, 60),
        ];
        let mut syncs = vec![sync(0, 60, 479), sync(480, 60, 479), sync(0, 60, 959)];
        merge_same_staff_unisons(&mut notes, &mut syncs);
        assert_eq!(attacks(&notes), vec![(0, 60), (480, 60), (0, 60)]);
        assert_eq!(syncs.len(), 3);
    }

    #[test]
    fn no_sync_capture_still_merges() {
        let mut notes = vec![on(0, 0, 60), off(479, 0, 60), on(0, 0, 60), off(959, 0, 60)];
        let mut syncs = Vec::new();
        merge_same_staff_unisons(&mut notes, &mut syncs);
        assert_eq!(attacks(&notes), vec![(0, 60)]);
    }
}
