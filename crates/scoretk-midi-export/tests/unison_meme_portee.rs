// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier ne porte pas de code C++ : il vérifie que l'écrivain MIDI
// reproduit `Midi_walker::do_start_note` (`lily/midi-walker.cc` l. 85-115)
// pour les unissons entre voix d'une même portée, modifié (écrit en Rust)
// en 2026.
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

//! Une attaque de même hauteur au même tick sur la **même portée** est
//! fusionnée (`Midi_walker::do_start_note`, un `Midi_walker` par `Audio_staff`).
//!
//! `lily/midi-walker.cc:104-112` garde la première attaque, ignore la seconde
//! (`note = 0`, l. 111) et retient la **plus longue** extinction :
//! `if (stop_note_queue[i].key < stop_ticks)` déplace l'extinction de la
//! première au tick de la seconde. Une même hauteur à un autre tick reste
//! deux attaques ; deux portées restent deux attaques.

use midly::{MidiMessage, Smf, TrackEventKind};
use scoretk_midi_export::write_midi_with_timemap;
use scoretk_musescore_import::MsczContainer;

/// Une portée, deux voix à l'unisson au tick 0 (noire et blanche), une même
/// hauteur répétée dans la première voix au tick 480, et une seconde portée
/// à l'unisson au tick 0 (deux portées d'une même partie).
fn mscx() -> &'static str {
    r#"<?xml version="1.0" encoding="UTF-8"?>
<museScore version="4.10">
  <Score>
    <Division>480</Division>
    <Part id="1">
      <Staff id="1"><StaffType group="pitched"><name>stdNormal</name></StaffType></Staff>
      <Staff id="2"><StaffType group="pitched"><name>stdNormal</name></StaffType></Staff>
      <trackName>Organ</trackName>
      <Instrument id="keyboard.pipeorgan">
        <longName>Organ</longName><shortName>Org.</shortName><trackName>Organ</trackName>
        <instrumentId>keyboard.pipeorgan</instrumentId><Channel><program value="19"/></Channel>
      </Instrument>
    </Part>
    <Staff id="1">
      <Measure>
        <voice>
          <TimeSig><sigN>4</sigN><sigD>4</sigD></TimeSig>
          <Chord><durationType>quarter</durationType><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord>
          <Chord><durationType>quarter</durationType><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord>
        </voice>
        <voice>
          <Chord><durationType>half</durationType><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord>
        </voice>
      </Measure>
    </Staff>
    <Staff id="2">
      <Measure>
        <voice>
          <Chord><durationType>whole</durationType><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord>
        </voice>
      </Measure>
    </Staff>
  </Score>
</museScore>
"#
}

/// Attaques `(hauteur, tick)` par piste du SMF produit.
fn attaques_par_piste(bytes: &[u8]) -> Vec<Vec<(u8, u32)>> {
    let smf = Smf::parse(bytes).expect("SMF valide");
    smf.tracks
        .iter()
        .map(|piste| {
            let mut tick = 0u32;
            let mut attaques = Vec::new();
            for evenement in piste {
                tick += evenement.delta.as_int();
                if let TrackEventKind::Midi {
                    message: MidiMessage::NoteOn { key, vel },
                    ..
                } = evenement.kind
                {
                    if vel.as_int() > 0 {
                        attaques.push((key.as_int(), tick));
                    }
                }
            }
            attaques
        })
        .collect()
}

#[test]
fn unisson_deux_voix_une_seule_attaque() {
    let conteneur = MsczContainer::from_bytes(mscx().as_bytes()).expect("conteneur");
    let partition = scoretk_musescore_import::read::read_score(&conteneur).expect("lecture");
    let (bytes, timemap) = write_midi_with_timemap(&partition).expect("écriture MIDI");

    // La portée 1 garde l'attaque du tick 0 (la plus longue, blanche) et la
    // répétition du tick 480 ; la portée 2 garde la sienne : 2 + 1 attaques.
    assert_eq!(
        attaques_par_piste(&bytes),
        vec![vec![(60, 0), (60, 480)], vec![(60, 0)]],
        "unisson entre voix d'une même portée fusionné, pas entre portées"
    );

    let syncs: Vec<(u32, i64, u8, i64)> = timemap
        .notes
        .iter()
        .map(|note| (note.staff, note.tick, note.pitch, note.duration_ticks))
        .collect();
    assert_eq!(
        syncs,
        vec![(0, 0, 60, 959), (1, 0, 60, 1919), (0, 480, 60, 479)],
        "la carte de lecture suit les attaques réellement écrites"
    );
}
