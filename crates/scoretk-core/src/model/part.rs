// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/dom/part.h`, `engraving/dom/staff.h` et
// `engraving/dom/instrument.h` de MuseScore Studio, Copyright (C) MuseScore
// Limited and others, modifié (réécrit en Rust) en 2026.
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

//! Parties, portées et instruments.
//!
//! Portage de `Part` (`engraving/dom/part.h`), `Staff`
//! (`engraving/dom/staff.h`) et `Instrument` (`engraving/dom/instrument.h`).
//! Une partie possède une ou plusieurs portées ; la liste `staves` et le champ
//! [`Staff::part`] sont maintenus cohérents par [`super::Score::add_staff`].

use super::fraction::Fraction;
use super::ids::{PartId, StaffId};
use super::segment::{Clef, ClefType};

/// Articulation MIDI d'un instrument.
///
/// Correspond à `MidiArticulation` dans `engraving/dom/instrument.h` : la
/// table lue dans `<Instrument><Articulation>` du `.mscx`. L'entrée sans nom
/// donne la durée de tenue par défaut de l'instrument (`gateTime`), et les
/// entrées nommées (`staccato`, `accent`…) modifient vélocité et durée des
/// notes qui portent l'articulation correspondante. L'export MIDI s'en sert
/// (`Instrument::getVelocityMultiplier`, `Instrument::updateGateTime`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MidiArticulation {
    /// Nom MuseScore de l'articulation (`"staccato"`, `"accent"`…) ; vide
    /// pour l'articulation par défaut de l'instrument.
    pub name: String,
    /// Vélocité relative en pourcentage (`100` = inchangée).
    pub velocity: i16,
    /// Durée de tenue en pourcentage (`95` = 95 % de la durée notée).
    pub gate_time: i16,
}

/// Instrument d'une partie.
///
/// Version minimale de `Instrument` dans `engraving/dom/instrument.h`, limitée
/// à ce que l'export MusicXML utilise pour `<score-part>` et `<transpose>`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Instrument {
    /// Identifiant MusicXML / identifiant MuseScore de l'instrument, par
    /// exemple `"keyboard.piano"`.
    pub id: String,
    /// MuseScore template identifier, the `id` attribute of `<Instrument>`
    /// (`Instrument::m_id`), which gives the instrument family.
    ///
    /// `None` when the source has no such notion (MusicXML, LilyPond, ABC,
    /// MIDI…); `Some("")` for a MuseScore source without the attribute. Only
    /// engraving reads it.
    pub musescore_id: Option<String>,
    /// Nom long de l'instrument.
    pub long_name: String,
    /// Nom court de l'instrument.
    pub short_name: String,
    /// Nom de piste (`Instrument::trackName`) : c'est lui que MuseScore écrit
    /// dans `<instrument-name>`.
    pub track_name: String,
    /// Transposition écrite, si l'instrument est transpositeur.
    pub transpose: Option<Transpose>,
    /// Numéro de programme MIDI (0-127), si connu.
    pub midi_program: Option<u8>,
    /// Canal MIDI assigné au premier canal de l'instrument (`<midiChannel>`,
    /// base zéro), tel que lu dans le fichier.
    ///
    /// Absent quand le fichier ne fixe pas de canal ; MuseScore attribue alors
    /// un canal libre dans l'ordre des instruments (`rebuildMidiMapping`).
    pub midi_channel: Option<u8>,
    /// Nombre de `<Channel>` de l'instrument, canaux secondaires compris
    /// (`Instrument::channels()`). `rebuildMidiMapping` alloue un canal MIDI
    /// à chacun d'eux ; seul le premier est exporté dans `<midi-channel>`.
    pub channel_count: usize,
    /// Canaux MIDI déclarés par l'instrument (`Instrument::channel()`,
    /// `instrument.h:319`), dans l'ordre du fichier. Le premier porte
    /// `midi_channel` / `midi_port` / `volume` / `pan`.
    pub channels: Vec<super::InstrumentChannel>,
    /// Port MIDI du premier canal de l'instrument (`<Channel><midiPort>`, base
    /// zéro), tel que lu dans le fichier. MuseScore l'exporte dans
    /// `<midi-device port>` après l'avoir incrémenté d'un (`midiMapping::port`).
    pub midi_port: Option<u8>,
    /// Volume du canal MIDI (`Channel::controller` 7), 0-127.
    ///
    /// Absent quand le fichier ne règle pas le contrôleur 7 ; MuseScore retient
    /// alors 100, valeur par défaut de son canal.
    pub volume: Option<u8>,
    /// Panoramique du canal MIDI (`Channel::controller` 10), 0-127.
    pub pan: Option<u8>,
    /// Vélocité MIDI par défaut des notes sans nuance explicite pour cet
    /// instrument (LilyPond : `Audio_span_dynamic::DEFAULT_VOLUME` = 90/127,
    /// puis égaliseur). `None` pour les autres formats, qui gardent alors la
    /// valeur historique 80 du rendu MIDI.
    pub default_velocity: Option<u8>,
    /// Table des articulations MIDI de l'instrument
    /// (`<Instrument><Articulation>`), dans l'ordre du fichier.
    pub midi_articulations: Vec<MidiArticulation>,
}

impl Instrument {
    /// Construit un instrument à partir de ses identifiants et de ses noms.
    pub fn new(
        id: impl Into<String>,
        long_name: impl Into<String>,
        short_name: impl Into<String>,
    ) -> Self {
        let id = id.into();
        let long_name = long_name.into();
        let short_name = short_name.into();
        Self {
            id,
            musescore_id: None,
            track_name: long_name.clone(),
            long_name,
            short_name,
            transpose: None,
            midi_program: None,
            midi_channel: None,
            channel_count: 1,
            channels: Vec::new(),
            midi_port: None,
            volume: None,
            pan: None,
            default_velocity: None,
            midi_articulations: Vec::new(),
        }
    }
}

/// Transposition d'un instrument.
///
/// Correspond à `Interval` / aux valeurs de transposition de `Instrument`
/// dans `engraving/dom/instrument.h`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Transpose {
    /// Intervalle diatonique en degrés.
    pub diatonic: i32,
    /// Intervalle chromatique en demi-tons.
    pub chromatic: i32,
}

impl Transpose {
    /// Construit une transposition.
    pub const fn new(diatonic: i32, chromatic: i32) -> Self {
        Self {
            diatonic,
            chromatic,
        }
    }
}

/// Transpose une classe de hauteur tonale par un intervalle, comme
/// `Transpose::transposeTpc` (`engraving/dom/transpose.cpp`).
///
/// Un degré diatonique vaut deux pas dans la spirale des quintes
/// (`F C G D A E B`) ; l'altération est recalculée pour que la hauteur
/// transposée soit juste. Renvoie [`super::note::tpc::INVALID`] hors de
/// `-8..=40`.
pub fn transpose_tpc(value: i8, interval: Transpose) -> i8 {
    const SEMITONES: [i32; 7] = [5, 0, 7, 2, 9, 4, 11];
    const MIN: i32 = -8;
    const MAX: i32 = 40;
    if value == super::note::tpc::INVALID {
        return value;
    }
    let offset = i32::from(value) - MIN;
    let step = offset.rem_euclid(7) as usize;
    let alteration = offset.div_euclid(7) - 3;
    let new_step = (step as i32 + 2 * interval.diatonic).rem_euclid(7) as usize;
    let target = (SEMITONES[step] + alteration + interval.chromatic).rem_euclid(12);
    let mut new_alteration = (target - SEMITONES[new_step]).rem_euclid(12);
    if new_alteration > 6 {
        new_alteration -= 12;
    }
    let result = MIN + (new_alteration + 3) * 7 + new_step as i32;
    if (MIN..=MAX).contains(&result) {
        result as i8
    } else {
        super::note::tpc::INVALID
    }
}

/// Identifiant MusicXML approché d'un instrument (`Instrument::recognizeMusicXmlId`).
///
/// MuseScore cherche l'instrument dans son catalogue par nom puis par
/// programme MIDI. Le modèle n'embarque pas le catalogue : cette table couvre
/// les instruments les plus courants, ce qui suffit à retrouver le
/// `<instrument-sound>` d'un changement d'instrument ancien (3.x) qui ne
/// stocke pas `instrumentId`.
pub fn recognize_musicxml_id(track_name: &str, program: Option<u8>) -> Option<&'static str> {
    let name = track_name.to_lowercase();
    let by_name = [
        ("flute", "wind.flutes.flute"),
        ("piccolo", "wind.flutes.piccolo"),
        ("oboe", "wind.reed.oboe"),
        ("bassoon", "wind.reed.bassoon"),
        ("clarinet", "wind.reed.clarinet.bflat"),
        ("sax", "wind.reed.saxophone"),
        ("trumpet", "brass.trumpet"),
        ("trombone", "brass.trombone"),
        ("tuba", "brass.tuba"),
        ("horn", "brass.french-horn"),
        ("violin", "strings.violin"),
        ("viola", "strings.viola"),
        ("cello", "strings.cello"),
        ("contrabass", "strings.contrabass"),
        ("guitar", "pluck.guitar"),
        ("harp", "pluck.harp"),
        ("piano", "keyboard.piano"),
        ("organ", "keyboard.organ"),
        ("harpsichord", "keyboard.harpsichord"),
        ("timpani", "percussion.timpani"),
        ("voice", "voice"),
    ];
    if let Some((_, id)) = by_name.iter().find(|(needle, _)| name.contains(needle)) {
        return Some(id);
    }
    match program? {
        0 => Some("keyboard.piano"),
        6 => Some("keyboard.harpsichord"),
        19 => Some("keyboard.organ"),
        24 => Some("pluck.guitar"),
        40 => Some("strings.violin"),
        41 => Some("strings.viola"),
        42 => Some("strings.cello"),
        43 => Some("strings.contrabass"),
        46 => Some("pluck.harp"),
        47 => Some("percussion.timpani"),
        56 => Some("brass.trumpet"),
        57 => Some("brass.trombone"),
        58 => Some("brass.tuba"),
        60 => Some("brass.french-horn"),
        68 => Some("wind.reed.oboe"),
        70 => Some("wind.reed.bassoon"),
        71 => Some("wind.reed.clarinet.bflat"),
        73 => Some("wind.flutes.flute"),
        _ => None,
    }
}

/// Partie de la partition.
///
/// Correspond à `Part` dans `engraving/dom/part.h`. Le champ `name` correspond
/// à `partName()` (nom de mixer), `long_name` et `short_name` aux noms affichés.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    /// Identifiant dans [`super::Score::parts`], attribué par
    /// [`super::Score::add_part`].
    pub id: PartId,
    /// Nom de la partie (mixer, identifiant MusicXML).
    pub name: String,
    /// Nom long affiché au début de la portée.
    pub long_name: String,
    /// Nom court affiché sur les portées suivantes.
    pub short_name: String,
    /// Nom du groupe (crochet/accolade nommé) contenant cette partie.
    ///
    /// MEI 5.1 porte ce nom sur le `<staffGrp>` englobant, distinct des
    /// `<label>`/`<labelAbbr>` des `<staffGrp>`/`<staffDef>` qui nomment la
    /// portée. Les portées d'un même groupe portent la même valeur.
    pub group_name: Option<String>,
    /// Abréviation du nom de groupe (`<labelAbbr>` du `<staffGrp>` englobant).
    pub group_abbr: Option<String>,
    /// Instrument principal de la partie.
    pub instrument: Instrument,
    /// Vrai si la partie est affichée dans la partition (`Part::show`,
    /// `<show>`).
    ///
    /// `Staff::show()` vaut `part()->show() && visible()`
    /// (`engraving/dom/staff.cpp:1420-1423`) : une partie masquée l'est pour
    /// toutes ses portées, même sans `<isStaffVisible>`. La mise en page
    /// l'ignore, notamment pour le regroupement des silences multi-mesures.
    pub visible: bool,
    /// Changements d'instrument, triés par tick.
    ///
    /// Correspond aux entrées supplémentaires de `Part::instruments()` dans
    /// MuseScore : chaque `<InstrumentChange>` y ajoute son instrument au tick
    /// du segment (`Segment::add`). L'export en tire `<score-instrument>`,
    /// `<instruments>` et `<instrument>` par note.
    pub instrument_changes: Vec<(Fraction, Instrument)>,
    /// Portées appartenant à la partie, dans l'ordre.
    pub staves: Vec<StaffId>,
}

impl Part {
    /// Construit une partie avec un nom long et un nom court.
    ///
    /// Le nom de mixer reprend le nom long et l'instrument reprend les deux
    /// noms ; l'appelant peut les remplacer ensuite.
    pub fn new(long_name: impl Into<String>, short_name: impl Into<String>) -> Self {
        let long_name = long_name.into();
        let short_name = short_name.into();
        Self {
            id: PartId::from_raw(0),
            name: long_name.clone(),
            instrument: Instrument {
                long_name: long_name.clone(),
                short_name: short_name.clone(),
                track_name: long_name.clone(),
                ..Instrument::default()
            },
            long_name,
            short_name,
            group_name: None,
            group_abbr: None,
            instrument_changes: Vec::new(),
            staves: Vec::new(),
            visible: true,
        }
    }

    /// Enregistre un instrument au tick d'un changement d'instrument.
    ///
    /// Comme `InstrumentList::setInstrument`, une entrée existante au même tick
    /// est remplacée ; les changements restent triés par tick.
    pub fn set_instrument_at(&mut self, tick: Fraction, instrument: Instrument) {
        match self
            .instrument_changes
            .binary_search_by(|(existing, _)| existing.cmp(&tick))
        {
            Ok(index) => self.instrument_changes[index].1 = instrument,
            Err(index) => self.instrument_changes.insert(index, (tick, instrument)),
        }
    }

    /// Instrument en vigueur à un tick donné (`Part::instrument`).
    ///
    /// C'est le dernier changement dont le tick ne dépasse pas `tick`, ou
    /// l'instrument principal.
    pub fn instrument_at(&self, tick: Fraction) -> &Instrument {
        self.instrument_changes
            .iter()
            .rev()
            .find(|(change, _)| *change <= tick)
            .map_or(&self.instrument, |(_, instrument)| instrument)
    }

    /// Instruments de la partie, principal puis changements dans l'ordre des
    /// ticks (`Part::instruments()`).
    pub fn instruments(&self) -> impl Iterator<Item = &Instrument> {
        std::iter::once(&self.instrument).chain(
            self.instrument_changes
                .iter()
                .map(|(_, instrument)| instrument),
        )
    }

    /// Rang d'un instrument dans [`Self::instruments`], pour son identifiant
    /// `P<n>-I<rang+1>`.
    pub fn instrument_index_at(&self, tick: Fraction) -> usize {
        self.instrument_changes
            .iter()
            .filter(|(change, _)| *change <= tick)
            .count()
    }
}

/// Accolade ou crochet d'une portée (`<bracket>`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StaffBracket {
    /// Type MuseScore : 0 crochet, 1 accolade, 2 trait, 3 crochet carré.
    pub kind: i8,
    /// Nombre de portées couvertes.
    pub span: usize,
    /// Vrai si l'accolade est visible.
    pub visible: bool,
}

/// Portée d'une partie.
///
/// Correspond à `Staff` dans `engraving/dom/staff.h`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Staff {
    /// Identifiant dans [`super::Score::staves`], attribué par
    /// [`super::Score::add_staff`].
    pub id: StaffId,
    /// Partie à laquelle la portée appartient.
    pub part: PartId,
    /// Nombre de lignes de la portée (5 pour une portée standard).
    pub lines: u8,
    /// Visibilité de la portée (`Staff::visible`, `<isStaffVisible>`).
    ///
    /// Une portée invisible est signalée `print-object="no"` dans
    /// `<staff-details>` à l'export MusicXML (`writeStaffDetails`).
    pub visible: bool,
    /// Portée gravée mais muette en lecture (`Part::mute` /
    /// `staff->playbackVoice()` dans `compatmidirenderinternal.cpp`).
    /// Le modèle reste complet pour tous les formats : seul l'écrivain MIDI
    /// ignore ses notes.
    pub muted: bool,
    /// Vrai si la portée est en petit format.
    pub small: bool,
    /// Agrandissement utilisateur en pourcentage (`StaffType::userMag`,
    /// `<mag>`) : 100 par défaut.
    pub user_mag_percent: i32,
    /// Étirement temporel de la portée (`Staff::timeStretch`, indication de
    /// mesure locale). Vaut un hors indication locale.
    pub time_stretch: Fraction,
    /// Barre de mesure commune avec la portée suivante de la partie
    /// (`Staff::barLineSpan()`), pour `group-barline`.
    pub bar_line_span: bool,
    /// `Staff::shouldMergeMatchingRests()` (`<mergeMatchingRests>`) : when
    /// every voice of a segment has the same rest, MuseScore draws one rest
    /// instead of stacking them (`restlayout.cpp:724-753`).
    pub merge_matching_rests: bool,
    /// Accolades et crochets de la portée (`<bracket>`), dans l'ordre des
    /// colonnes.
    pub brackets: Vec<StaffBracket>,
    /// Clef par défaut de la portée (`Staff::defaultClefType()`).
    ///
    /// MuseScore s'en sert quand aucun `<Clef>` n'ouvre la partition : la mise
    /// en page génère alors une clef de ce type au début de la première mesure.
    /// Par défaut, la paire vaut sol/sol comme `ClefTypeList`.
    pub default_clef: Clef,
}

impl Staff {
    /// Construit une portée standard de cinq lignes pour une partie.
    pub const fn new(part: PartId) -> Self {
        Self {
            id: StaffId::from_raw(0),
            part,
            lines: 5,
            visible: true,
            muted: false,
            small: false,
            user_mag_percent: 100,
            bar_line_span: false,
            merge_matching_rests: false,
            brackets: Vec::new(),
            time_stretch: Fraction::ONE,
            default_clef: Clef::new(ClefType::G),
        }
    }
}
