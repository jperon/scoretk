// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/dom/` de MuseScore Studio, Copyright (C) MuseScore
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

//! Modèle de partition en mémoire.
//!
//! Ce module ne lit ni n'écrit aucun XML : il ne contient que les structures
//! manipulées par les lecteurs `.mscx` et par l'export MusicXML. Il est
//! volontairement sans entrées/sorties, sans threads, sans `Rc<RefCell<_>>` et
//! sans pointeur cyclique, afin de rester `Send + Sync`, portable et
//! compilable pour `wasm32-unknown-unknown`.
//!
//! # Temps
//!
//! Les positions et durées sont des [`Fraction`] exactes, en unités de
//! **ronde** comme dans MuseScore : `1/1` est une ronde, `1/4` une noire. Une
//! mesure 4/4 vaut donc `1/1`. [`Score::division`] donne le nombre de divisions
//! MusicXML par noire ; [`Score::tick_to_divisions`] et
//! [`Score::divisions_to_tick`] font la conversion.
//!
//! # Pistes
//!
//! Chaque [`Segment`] range ses éléments par piste ([`Track`]). La formule est
//! celle de MuseScore : `track = staff_idx * VOICES + voice`, avec
//! [`VOICES`] = 4. Les éléments non rythmiques (clef, armure, indication de
//! mesure, barre de mesure) occupent en pratique la voix 0 de leur portée.
//!
//! # Arènes et identifiants
//!
//! Les objets qui ont besoin d'être référencés depuis plusieurs endroits
//! (notes, n-olets, spanners) vivent dans des `Vec` possédées par [`Score`] et
//! sont désignés par des identifiants typés ([`NoteId`], [`TupletId`],
//! [`SpannerId`]). Les accords et silences restent possédés par leur segment,
//! comme dans MuseScore. Aucun type ne contient de pointeur vers son parent :
//! les liaisons de prolongation sont des [`NoteId`] dans [`Note`].
//!
//! # Parcours typique
//!
//! ```text
//! Score
//! ├── parts: Vec<Part>            (instrument, noms, portées)
//! ├── staves: Vec<Staff>
//! ├── measures: Vec<Measure>      (numéro, tick, len, nominal_len, barres)
//! │   └── segments: Vec<Segment>  (tick, type, élément par piste,
//! │                                annotations avec piste)
//! ├── notes: Vec<Note>            (pitch, tpc, liaisons, altération, tête)
//! ├── tuplets: Vec<Tuplet>        (ratio, base_len, imbrication)
//! └── spanners: Vec<Spanner>      (début/fin en tick et piste, type)
//! ```
//!
//! # Correspondance avec MuseScore
//!
//! Chaque type public cite, dans sa documentation, le fichier C++ dont il est
//! le portage. Les sources de référence sont dans `src/engraving/dom/`,
//! `src/engraving/types/` et
//! `src/importexport/musicxml/internal/export/exportmusicxml.cpp`.

pub mod accidentals;
pub mod annotation;
pub mod chord;
pub mod duration;
pub mod figured_bass;
pub mod fraction;
pub mod frames;
pub mod fret_diagram;
pub mod gregorian;
pub mod hairpin;
pub mod ids;
pub mod instrument_channel;
pub mod inventory;
pub mod layers;
pub mod lyrics;
pub mod measure;
pub mod measure_number;
pub mod mmrest;
pub mod notation;
pub mod note;
pub mod part;
pub mod playback;
pub mod repeat;
pub mod score;
pub mod segment;
pub mod spanner;
pub mod stable_ids;
pub mod style;
mod style_header_footer;
mod style_legacy;
pub mod text;
pub mod tremolo_bar;
pub mod tuplet;
pub mod vertical_frames;

pub use accidentals::{apply_accidentals, key_alter, AccidentalState};
pub use annotation::{
    text_style_defaults, Annotation, Dynamic, Harmony, HarmonyDegree, HarmonyDegreeKind,
    InstrumentChange, Placement, RehearsalFrame, RehearsalMark, StaffText, SwingParameters,
    SwingUnit, SystemText, Tempo, TempoKind, UserOffset,
};
pub use chord::{
    Articulation, ArticulationAnchor, ArticulationType, BeamMode, Chord, ChordRest, ChordRestKind,
    GraceChord, GraceType, Rest, StemDirection,
};
pub use duration::{Duration, DurationType};
pub use figured_bass::{FiguredBass, FiguredBassContLine, FiguredBassItem, FiguredBassModifier};
pub use fraction::{Fraction, Tick};
pub use frames::{HorizontalFrame, DEFAULT_HBOX_WIDTH};
pub use fret_diagram::{
    FretBarre, FretDiagram, FretDot, FretDotType, FretMarker, FretMarkerType, FretOrientation,
};
pub use gregorian::{
    BarKind, Gregorian, GregorianHeader, GregorianHeaderItem, GregorianNote, GroupToken,
    GroupTokenKind, NabcSnippet, NeumeSign, NoteAttribute, SignKind, Syllable,
};
pub use hairpin::Hairpin;
pub use ids::{MeasureId, NoteId, PartId, SpannerId, StaffId, Track, TupletId, VOICES};
pub use instrument_channel::InstrumentChannel;
pub use inventory::{
    compare, compare_with_kinds, essential, inventory, Coverage, InventoryItem, LayerCounts,
    LayerInventory, LAYERS,
};
pub use layers::metric::{
    BarLine, BarLineType, Clef, ClefSign, ClefType, Key, KeyMode, KeySig, Metric, TimeSig,
    TimeSigType, Tuplet, TupletNumberType,
};
pub use layers::{
    Capabilities, ChordEngraving, ChordRestEngraving, ConversionReport, Engraving, Extension,
    Extensions, Layers, Loss, NotePlayback, Playback, Text,
};
pub use lyrics::{Lyrics, LyricsSyllabic};
pub use measure::{Measure, MeasureRepeatMark};
pub use measure_number::{AlignH, MeasureNumberMode, MeasureNumberPlacement};
pub use mmrest::{derived_mmrest_runs, valid_mmrest_measure, MultiMeasureRests};
pub use notation::{
    Arpeggio, ArpeggioType, ChordLineType, Fermata, FermataType, Fingering, Glissando,
    GlissandoType, LineStyle, Ornament, OrnamentAccidental, OrnamentType, Slur, SpannerNotation,
    Tremolo, TremoloKind, Trill, TrillCueNote, TrillCueNoteShow, TrillOrnament, TrillType,
};
pub use note::{
    tpc, Accidental, AccidentalType, Note, NoteHeadGroup, NoteHeadType, NoteSource, VeloType,
};
pub use part::{
    recognize_musicxml_id, transpose_tpc, Instrument, MidiArticulation, Part, Staff, StaffBracket,
    Transpose,
};
pub use playback::PlaybackTransposition;
pub use repeat::{Jump, JumpType, Marker, MarkerType, RepeatMark, VoltaInfo};
pub use score::{CoreScore, Score, ScoreMetadata, DEFAULT_DIVISION};
pub use segment::{Breath, BreathType, Segment, SegmentAnnotation, SegmentItem, SegmentType};
pub use spanner::{
    AlignV, HairpinType, HookType, LineFont, LineSegmentOffsets, OttavaType, PedalInfo, Spanner,
    SpannerAnchor, SpannerType, TextAlign, TextLineInfo, TextLineStyle,
};
pub use stable_ids::{stable_grace_note_id, stable_measure_id, stable_note_id};
pub use style::{
    HairpinPositions, KeySigNatural, RaggedLines, StyleSettings, TieDotsPlacement, TiePlacement,
    TENTHS,
};
pub use text::{
    symbol_character, Credit, CreditJustify, CreditStyle, CreditValign, RichText, TboxText,
    TextFormat, TextFragment, DEFAULT_TEXT_FONT, DEFAULT_TEXT_SIZE, MUSICAL_TEXT_FONT,
};
pub use tremolo_bar::{TremoloBar, TremoloBarPoint, TremoloBarType};
pub use vertical_frames::{FrameText, VerticalFrame, VerticalFrameKind, DEFAULT_VBOX_HEIGHT};

#[cfg(test)]
mod tests;
