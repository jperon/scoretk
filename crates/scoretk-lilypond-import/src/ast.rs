// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage d'un sous-ensemble de `lily/parser.yy` de LilyPond, Copyright (C)
// 1998--2026 Han-Wen Nienhuys et al., modifié (réécrit en Rust) en 2026.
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

//! Arbre syntaxique du sous-ensemble LilyPond lu.
//!
//! Les productions reprennent celles de `lily/parser.yy` : `music_list`,
//! `sequential_music` (`{ … }`), `simultaneous_music` (`<< … >>`),
//! `note_chord_element`, `repeated_music`, `alternative_music`,
//! `context_change` (`\new`, `\with`) et `\score`. Les événements de portée
//! (`\key`, `\time`, `\clef`…) restent des commandes du flux musical, comme
//! dans le langage : c'est l'interpréteur qui les replace sur la trame.

use scoretk_core::model::{
    ArpeggioType, ArticulationType, ClefType, Fraction, GraceType, KeyMode, NoteHeadGroup,
    OrnamentType, Placement, TremoloKind, TupletNumberType,
};

/// Classe d'octave d'une hauteur écrite.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct PitchSpec {
    /// Degré diatonique : 0 = do, 1 = ré, …, 6 = si.
    pub step: u8,
    /// Altération en demi-tons.
    pub alter: i8,
    /// Marques d'octave écrites (`'` positifs, `,` négatifs).
    pub octave: i8,
    /// Contrôle d'octave `n='` : octave absolue imposée, ou `None`.
    pub octave_check: Option<i8>,
    /// Vrai si le nom donne une octave explicite (marques ou `=`).
    pub explicit_octave: bool,
    /// Altération forcée (`!`).
    pub force: bool,
    /// Altération de courtoisie (`?`).
    pub cautionary: bool,
}

/// Événement attaché à une note ou à un accord (`post_event`).
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum PostEvent {
    /// `\rest` : la note écrite est en fait un silence (`lily/parser.yy`,
    /// `event_chord` ; `Note_event` converti en `Rest_event`).
    Rest,
    /// Liaison de prolongation (`~`).
    Tie,
    /// `\repeatTie` : prolongation d'une liaison ouverte avant une reprise,
    /// donc une **tête de fin** sans nouvelle attaque
    /// (`ly/declarations-init.ly:104`, `lily/tie-performer.cc`).
    RepeatTie,
    /// Début de liaison d'expression (`(`, `\=N(`) avec son numéro.
    SlurStart(u8),
    /// Fin de liaison d'expression (`)`, `\=N)`).
    SlurStop(u8),
    /// Début de ligature manuelle (`[`, `BEAM_START` de `lily/parser.yy`).
    ///
    /// `scm/define-context-properties.scm:518-524,998` met
    /// `beamMelismaBusy` dans `melismaBusyProperties` par défaut, et
    /// `lily/beam-engraver.cc:112-133` le pose au début de la ligature :
    /// `\lyricsto` saute alors les notes couvertes (`ignoreMelismata`
    /// excepté, `lily/lyric-combine-music-iterator.cc:140-153`). Les
    /// ligatures automatiques ne produisent pas cet événement.
    BeamStart,
    /// Fin de ligature manuelle (`]`, `BEAM_STOP` de `lily/parser.yy` ;
    /// `lily/beam-engraver.cc:181-190` retire `beamMelismaBusy`).
    BeamStop,
    /// Articulation (`-.`, `->`, `\fermata`…).
    Articulation(ArticulationType),
    /// Ornement (`\trill`, `\mordent`…).
    Ornament(OrnamentType),
    /// Genre de trémolo porté par un `\markup` privé (Notation §4.2.2).
    TremoloKindOverride(TremoloKind),
    /// Identifiant exact d'un groupe de tête, quand le style LilyPond est
    /// approché (plusieurs groupes MuseScore partagent le même style).
    HeadExact(NoteHeadGroup),
    /// Nuance (`\p`, `\mf`) et vélocité transportée par
    /// `\set Staff.midiMinimumVolume`/`midiMaximumVolume` (Notation §24.4.2).
    Dynamic(String, Placement, Option<u8>),
    /// Texte (`^\markup { … }`, `_\markup`).
    Text(String, Placement),
    /// Doigté (`-1`, `^\markup { "T" }`).
    Fingering(String),
    /// Début de soufflet (`\<`, `\>`, `\cresc`, `\decresc`).
    HairpinStart(bool),
    /// Fin de soufflet (`\!`).
    HairpinStop,
    /// Début de trille (`\startTrillSpan`).
    TrillStart,
    /// Fin de trille (`\stopTrillSpan`).
    TrillStop,
    /// Pédale (`\sustainOn`, `\sustainOff`) : un post-événement
    /// (`ly/declarations-init.ly`), pas une commande de contexte isolée.
    Sustain(bool),
    /// Glissando (`\glissando`).
    Glissando,
    /// Arpège (`\arpeggio`).
    Arpeggio(ArpeggioType),
    /// Trémolo (`:8`, `:16`…), valeur de la figure.
    Tremolo(TremoloKind, u8),
    /// Chute ou montée (`\bendAfter`).
    BendAfter(i8),
}

/// Note d'un accord.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct NoteSpec {
    /// Hauteur écrite.
    pub pitch: PitchSpec,
    /// Événements de la note (liaison, articulations internes).
    pub posts: Vec<PostEvent>,
    /// Groupe de tête (`\tweak style #'cross`).
    pub head_group: NoteHeadGroup,
    /// Hauteur MIDI imposée (`\drummode`, `\chordmode`) : dans ces modes les
    /// noms ne sont pas des hauteurs diatoniques et l'interprète n'applique
    /// ni octave relative ni transposition.
    pub midi: Option<u8>,
    /// Vrai pour un nom de `\chordmode` : `\transpose` décale bien la
    /// hauteur réalisée (contrairement à `\drummode`, dont la table de
    /// percussion ne se transpose pas).
    pub transposable: bool,
    /// Nom LilyPond complet de l'accord (`a:m7`, `c/g`…), pour graver le
    /// symbole dans un contexte `ChordNames`. Les notes restent utilisées
    /// pour la réalisation MIDI ou pour un `\chordmode` dans une `Staff`.
    pub chord_name: Option<String>,
}

/// Contenu rythmique d'un élément.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ChordKind {
    /// Notes de l'accord.
    Notes(Vec<NoteSpec>),
    /// Silence (`r`).
    Rest,
    /// Silence invisible (`s`) : sa durée devient la durée par défaut.
    Skip,
    /// `\skip <durée numérique>` : sa durée ne change pas la durée par défaut
    /// (Notation Reference §2.2.2, compatibilité avec l'implémentation historique).
    SkipNumeric,
    /// Silence multi-mesures (`R`). `explicit` distingue un `R1*3` d'un `R`
    /// nu : une figure plus courte qu'une mesure est un silence daté
    /// (`lily/parser.yy:3117`), pas un silence de mesure entière.
    MultiRest { explicit: bool },
    /// Répétition du dernier accord (`q`).
    ///
    /// Les hauteurs sont celles, déjà résolues, du dernier accord joué :
    /// l'analyse syntaxique ne les connaît pas, contrairement à
    /// l'interprétation.
    Repeat,
    /// Durée seule (`8`, `4`) : répète la hauteur de l'élément précédent,
    /// note **ou** accord (`expand-repeat-notes!`, `scm/music-functions.scm`
    /// l. 972-1015), contrairement à `q` qui ne reprend qu'un `EventChord`
    /// (`< … >`).
    PitchRepeat,
}

/// Accord, silence ou silence multi-mesures avec sa durée.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Chord {
    /// Notes ou silence.
    pub kind: ChordKind,
    /// Figure écrite, points compris.
    pub duration: Option<scoretk_core::model::Duration>,
    /// Durée réelle quand un multiplicateur `*n/d` l'allonge.
    pub multiplier: Option<scoretk_core::model::Fraction>,
    /// Le multiplicateur vient de `\scaleDurations`, pas d'un `*n/d` écrit :
    /// il ne devient pas la durée par défaut de la musique qui suit.
    pub from_scale: bool,
    /// Écrit entre chevrons (`< … >`), donc `EventChord` pour LilyPond.
    ///
    /// Seul un `EventChord` sert de référence à `q` (`expand-repeat-chords!`,
    /// `scm/music-functions.scm:920-945`) : une note nue est un `NoteEvent` et
    /// ne met pas à jour le dernier accord répété (`czerny-op840-4` :
    /// `g4 < b d > q g q q`, où les `q` après `g` reprennent `< b d >`).
    pub bracketed: bool,
    /// Événements attachés à l'accord.
    pub posts: Vec<PostEvent>,
    /// Vrai pour un silence rendu invisible (`Rest.transparent`).
    pub invisible: bool,
}

/// Commande qui change le contexte ou la trame.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Context {
    /// `\clef`.
    Clef(ClefType),
    /// `\key`.
    Key { fifths: i8, mode: KeyMode },
    /// `\time`.
    Time { numerator: i32, denominator: i32 },
    /// `\partial`, en ticks (multiplicateur `*n/d` déjà appliqué, §2.3.3).
    Partial(scoretk_core::model::Fraction),
    /// `\set Timing.measureLength = #n/d`.
    MeasureLength(scoretk_core::model::Fraction),
    /// `\set Timing.measurePosition = #n/d` : position, en ticks, dans la
    /// mesure courante (négative pour une anacrouse, `lily/timing-translator.cc`
    /// l. 470-505).
    MeasurePosition(scoretk_core::model::Fraction),
    /// `\set tieWaitForNote = ##t` : une liaison attend une note de même
    /// hauteur même si la note liée est déjà terminée (`lily/tie-performer.cc`
    /// l. 166-180).
    TieWaitForNote(bool),
    /// `TimeSignature.style` overridden (`Some(true)` for numbers) or
    /// reverted (`None`), in `Score` or in the current staff.
    TimeSigStyle {
        score_wide: bool,
        numbered: Option<bool>,
    },
    /// `\autoBeamOff` / `\autoBeamOn`, ou `\set [Staff.|Score.]autoBeaming
    /// = ##f/##t` : propriété de contexte lue par `Beam_engraver::set_melisma`
    /// (`lily/beam-engraver.cc:111-116`) pour décider si une ligature
    /// **manuelle** crée un mélisme. Vrai par défaut (`ly/engraver-init.ly`).
    /// Porté dans la musique pour survivre à l'expansion des variables.
    AutoBeaming(bool),
    /// `\cadenzaOn` (`true`) / `\cadenzaOff` (`false`), ou
    /// `\set Timing.timing = ##f` / `##t`. La valeur `true` coupe les barres
    /// automatiques jusqu'au prochain `false` ou à une barre explicite.
    Cadenza(bool),
    /// `\bar "…"`, ou une barre `|` écrite dans la musique.
    Bar(String),
    /// `\section`.
    Section,
    /// `\break`.
    Break,
    /// `\pageBreak` / `\pageTurn` : rupture de page explicite.
    PageBreak,
    /// `\fine` : `FineEvent` (`ly/declarations-init.ly:68`), gravé par
    /// `Jump_engraver` (`lily/jump-engraver.cc:177-191`).
    Fine,
    /// `\tempo`.
    Tempo {
        text: String,
        beats_per_minute: Option<f64>,
        /// False for the `\tempo` of a `\midi` block: it sets the playback
        /// tempo but prints nothing.
        visible: bool,
    },
    /// `\mark`.
    Mark(String),
    /// `\ottava`, avec le drapeau de visibilité posé par
    /// `\override OttavaBracket.transparent`.
    Ottava(i8, bool),
    /// `\octaveCheck` : hauteur de contrôle, sans note.
    OctaveCheck(PitchSpec),
    /// `\sustainOn` / `\sustainOff`.
    Sustain(bool),
    /// `\voiceOne` … `\voiceFour`.
    Voice(u8),
    /// `\stemUp` / `\stemDown`.
    Stem(scoretk_core::model::StemDirection),
    /// `\once \override Stem.direction = #UP`.
    StemOverride(scoretk_core::model::StemDirection),
    /// `\tuplet` : ratio, affichage du nombre et musique.
    Tuplet {
        numerator: u32,
        denominator: u32,
        number_type: TupletNumberType,
        music: Box<Music>,
    },
    /// `\grace` et variantes.
    Grace {
        kind: GraceType,
        slash: bool,
        music: Box<Music>,
    },
    /// `\afterGrace` : accord principal puis ornements.
    AfterGrace {
        main: Box<Music>,
        grace: Box<Music>,
        /// Fraction de la note principale écoulée avant l'ornement
        /// (`afterGraceFraction`, 3/4 par défaut).
        fraction: Fraction,
    },
    /// `\repeat`.
    Repeat {
        kind: RepeatKind,
        count: u32,
        body: Box<Music>,
        alternatives: Vec<Music>,
        /// `\repeat … \etc` : fonction partielle, le corps est fourni à
        /// l'appel de la variable (`lily/parser.yy` `REPEAT ... partial_function`).
        partial: bool,
        /// Vrai quand le compte manque encore (`\repeat percent \etc`) :
        /// le premier argument de l'appel de la variable est ce compte
        /// (`lily/parser.yy`, `REPEAT simple_string partial_function`).
        count_missing: bool,
    },
    /// `\transpose`.
    Transpose {
        from: PitchSpec,
        to: PitchSpec,
        /// Vrai pour un `\transpose` littéral : son contenu reste absolu dans
        /// un `\relative` environnant (Notation Reference §1.2.2). Faux quand
        /// le corps vient d'une fonction `make-relative`, qui a déjà relu ses
        /// arguments dans le contexte relatif avant de construire le
        /// `TransposedMusic` (`scm/music-functions.scm`).
        absolute: bool,
        music: Box<Music>,
    },
    /// `\harmonicByFret` / `\harmonicByRatio` : `calc-harmonic-pitch`
    /// (`scm/tablature.scm:351-366`) ajoute un intervalle aux hauteurs **déjà
    /// résolues** de son argument. À la différence de `\transpose`, il ne
    /// décale donc pas la référence d'un `\relative` environnant.
    Harmonic { semitones: i8, music: Box<Music> },
    /// `\transposition` : transposition de l'instrument pour la hauteur
    /// concert, sans changer la hauteur écrite (`instrumentTransposition` de
    /// `ly/engraver-init.ly`).
    InstrumentTranspose(PitchSpec),
    /// `\transposition` posé dans le bloc `\midi` : il concerne toutes les
    /// portées (réglage du performer MIDI), et non un seul instrument. Son
    /// décalage est appliqué à toutes les voix sans déclarer `<transpose>`
    /// quand la partie réunit plusieurs portées.
    MidiInstrumentTranspose(PitchSpec),
    /// `\instrumentSwitch` : transposition posée en cours de musique, qui
    /// vaut pour toutes les notes suivantes (`ly/music-functions-init.ly`).
    /// Portée comme transposition **écrite** persistante : le son est exact
    /// dans le MusicXML exporté, qui ne peut pas poser `<transpose>` au
    /// milieu d'une mesure.
    InstrumentSwitch(PitchSpec),
    /// `\unfoldRepeats` : ne déplie que les reprises de son argument
    /// (`ly/music-functions-init.ly:2616-2625`, `scm/music-functions.scm:408-438`).
    UnfoldRepeats { music: Box<Music> },
    /// `\fixed` : octave de référence absolue.
    Fixed {
        reference: Option<PitchSpec>,
        music: Box<Music>,
    },
    /// `\relative` : hauteurs relatives.
    Relative {
        reference: Option<PitchSpec>,
        /// Vrai quand le `\relative` enveloppait un `<< … >>` : ses branches
        /// s'enchaînent pour la conversion relative.
        chain: bool,
        music: Box<Music>,
    },
    /// `make-non-relative-music` (`ly/music-functions-init.ly`) : musique
    /// soustraite à la conversion d'un `\relative` environnant (ses hauteurs
    /// écrites gardent l'octave absolue par défaut). `\partCombine` enveloppe
    /// ainsi ses deux parties (`make-directed-part-combine-music`).
    NonRelative { music: Box<Music> },
    /// Musique insérée par `\cueDuring` ou `\quoteDuring` : ses notes sont
    /// des notes de cue (`ly/music-functions-init.ly:545-574`), gravées en
    /// petit dans les autres formats via `Note::small` / `Chord::small`.
    /// `cue_notes` distingue les vraies notes de cue (`\cueDuring`), que
    /// `\killCues` retire, des citations ordinaires (`\quoteDuring`), qu'il
    /// conserve (`ly/music-functions-init.ly:955-964`).
    Cue {
        music: Box<Music>,
        cue_notes: bool,
        /// Durée de l'argument principal de `\cueDuring`/`\quoteDuring`
        /// (le fragment à citer). La citation est découpée à l'exécution sur
        /// cette fenêtre, au temps absolu de la partition
        /// (`lily/quote-iterator.cc:161-211`).
        duration: Fraction,
        /// Musique écrite dans l'argument principal. `Quote_iterator` ne
        /// remplace pas cette musique : il ajoute la citation dans une
        /// `CueVoice` parallèle (`lily/quote-iterator.cc:229-271`). Le lecteur
        /// l'interprète donc à la même attache que la citation, sans quoi les
        /// notes réelles d'un `\cueDuring "flûte" #UP { c'4 g'4 }` disparaissent.
        principal: Option<Box<Music>>,
    },
    /// Musique dont les notes sont invisibles et silencieuses (`NullVoice`) :
    /// la trame et les paroles restent dans le modèle, seul le MIDI les ignore.
    Invisible { music: Box<Music> },
    /// Musique dont les notes restent dans le modèle mais ne sont pas jouées
    /// (`ClusterNoteEvent`, scm/music-functions.scm note-to-cluster : aucun
    /// performer MIDI). Les autres formats exportent normalement la musique.
    Silent { music: Box<Music> },
    /// Zone traversed while `skipTypesetting` is on: LilyPond still resolves
    /// relative octaves over the whole tree but folds the skipped time
    /// (`lily/score-performer.cc:151-176`, `midiSkipOffset`). The interpreter
    /// walks it silently and restores the cursor afterwards.
    Skipped { music: Box<Music> },
    /// `\partCombine` : deux parties simultanées dont les unissons sont
    /// fusionnés (scm/part-combiner.scm, état `unisono`).
    PartCombine {
        first: Box<Music>,
        second: Box<Music>,
    },
    /// `\alternative` isolé (déjà consommé par `\repeat`).
    Alternative(Vec<Music>),
    /// `\volta n, m musique` : musique réservée aux passages n et m d'une
    /// reprise (`lily/parser.yy`, `VOLTA`; `lily/alternative-sequence-iterator.cc`
    /// et `lily/unfolded-repeat-iterator.cc` filtrent sur `volta-numbers`).
    /// Les numéros sont sélectionnés au dépliage (`events.rs`) ; hors
    /// dépliage la musique reste dans le modèle pour la gravure.
    Volta {
        numbers: Vec<u32>,
        music: Box<Music>,
    },
    /// `\voices ids << … \\ … >>` (`ly/music-functions-init.ly:2631-2665`) :
    /// chaque branche est affectée à une voix (numéro ou nom). Une branche
    /// affectée au nom de la voix courante la prolonge.
    Voices {
        /// Identifiants, dans l'ordre des branches.
        ids: Vec<VoicesId>,
        /// Musique simultanée.
        music: Box<Music>,
    },
    /// `\after delta ev mus` (`ly/music-functions-init.ly:67-83`) :
    /// `\context Bottom << { \skip delta <> ev } #mus >>` — `ev` (souvent un
    /// post-événement) est posé à `delta` après le début de `mus`, dans un
    /// contexte parallèle.
    After {
        /// Délai en ticks.
        delta: Fraction,
        /// Événement retardé.
        event: Box<Music>,
        /// Musique principale, jouée normalement.
        music: Box<Music>,
    },
    /// `\retrograde` (`ly/music-functions-init.ly:2138-2143`,
    /// `scm/modal-transforms.scm:183-290`) : musique renversée. LilyPond
    /// résout d'abord les octaves relatives dans l'ordre écrit
    /// (`to_relative_octave`), puis renverse la liste des événements ; la
    /// transformation est donc faite sur les événements interprétés
    /// (`events.rs`).
    Retrograde { music: Box<Music> },
    /// `\change <Contexte> = <nom>` : les notes qui suivent passent sur la
    /// portée nommée, sans changer de voix.
    Change {
        /// Nom du contexte cible (portée).
        name: String,
        /// Ligne de la commande `\change`, pour les avertissements.
        line: u32,
        /// Colonne de la commande `\change`.
        column: u32,
    },
}

/// Identifiant de voix d'un `\voices`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum VoicesId {
    /// Numéro de voix (1 à 4).
    Number(u8),
    /// Nom de contexte (`"sop"`, `sop`).
    Name(String),
}

impl VoicesId {
    /// Nom de voix, pour un identifiant nominal.
    pub(crate) fn name(&self) -> Option<&str> {
        match self {
            Self::Name(name) => Some(name),
            Self::Number(_) => None,
        }
    }
}

/// Nature d'une reprise.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RepeatKind {
    /// `\repeat volta n`.
    Volta,
    /// `\repeat unfold n`.
    Unfold,
    /// `\repeat segno n` : `SegnoRepeatedMusic`, gravé avec un segno, un
    /// éventuel Fine et un D.S. (`lily/repeat-styler.cc`).
    Segno,
    /// `\repeat percent n` : lue une fois (pas dépliée dans les références MIDI).
    Ignored,
    /// `\repeat tremolo n { a b }` : durées étirées d'un facteur n, sans
    /// nouvelles attaques (Notation Reference §4.2.2).
    Tremolo,
}

impl RepeatKind {
    /// Nature correspondant au mot de LilyPond.
    pub(crate) fn from_word(word: &str) -> Self {
        match word {
            "volta" => Self::Volta,
            // `scm/music-functions.scm::make-repeat` maps `segno` to
            // `SegnoRepeatedMusic` (`scm/define-music-types.scm:684-691`),
            // whose `Repeat_styler` is `Segno_repeat_styler`
            // (`lily/repeat-styler.cc:108-220`) : without unfolding, the body
            // is engraved once, framed by a segno mark and a D.S. instruction.
            "segno" => Self::Segno,
            "unfold" => Self::Unfold,
            "tremolo" => Self::Tremolo,
            _ => Self::Ignored,
        }
    }
}

/// Filtre appliqué par `\keepWithTag` ou `\removeWithTag`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TagFilter {
    Keep,
    Remove,
}

/// Expression musicale.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Music {
    /// Rien (musique vide ou ignorée).
    Empty,
    /// Séquence `{ … }`.
    Seq(Vec<Music>),
    /// Simultané `<< … >>`.
    ///
    /// L'interpréteur le lit branche par branche : la première reste dans la
    /// voix courante, les suivantes ouvrent des voix sœurs au même tick ; `\\`
    /// sépare les passages polyphoniques temporaires (« Temporary polyphonic
    /// passages » de la référence de notation).
    Sim(Vec<Music>),
    /// `<< … \\ … >>` : les éléments sont les **voix** d'une même portée
    /// (`lily/parser.yy`, `simultaneous_music`), à distinguer de `Sim` pour la
    /// structure : `\score { << \soprano \alto >> }` ouvre une piste par
    /// élément (idiome Mutopia), mais `\relative << { … } \\ { … } >>` reste
    /// une seule portée à plusieurs voix, dont le MIDI fusionne les unissons
    /// (`lily/midi-walker.cc`).
    SimVoices(Vec<Music>),
    /// Accord, silence ou silence multi-mesures.
    Chord(Chord),
    /// Bloc `\new …` rencontré dans le flux musical.
    New(Box<GroupBlock>),
    /// Bloc de paroles `\new Lyrics …`.
    Lyrics(Box<LyricsBlock>),
    /// Commande de contexte ou structurelle.
    Context(Context),
    /// Musique marquée par `\tag` (Notation Reference §22.2.2).
    ///
    /// Plusieurs `\tag` successifs s'empilent : les noms sont réunis dans
    /// l'ordre, comme les `tags` de `ly:music-property` du C++ amont. Le
    /// filtrage par `\keepWithTag`/`\removeWithTag` parcourt cet arbre et
    /// retire les sous-arbres dont les tags ne satisfont pas le prédicat.
    Tag {
        tags: Vec<String>,
        music: Box<Music>,
    },
    /// Filtre de tags à appliquer **après** la conversion relative.
    ///
    /// LilyPond porte `\keepWithTag`/`\removeWithTag` sur le résultat d'une
    /// fonction musicale (`music-filter`, `scm/music-functions.scm`) : le
    /// `\relative` a donc déjà résolu les octaves de toutes les branches,
    /// y compris celles que le filtre retire ensuite. Le lecteur doit différer
    /// ce filtrage jusqu'à l'interprétation pour préserver la référence
    /// d'octave (Chop-28-16, `\tag #'layout` + `\tag #'midi`).
    Filtered {
        filter: TagFilter,
        wanted: Vec<String>,
        groups: Vec<Vec<String>>,
        music: Box<Music>,
    },
    /// Commande inconnue, ignorée avec un avertissement.
    Unknown(String),
}

impl Music {
    /// Vrai si l'expression ne produit rien.
    pub(crate) const fn is_empty(&self) -> bool {
        matches!(self, Self::Empty)
    }
}

/// Description d'une portée ou d'un groupe dans un bloc `\score`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum GroupKind {
    /// Une portée seule (`\new Staff`).
    Staff,
    /// `\new PianoStaff`.
    PianoStaff,
    /// `\new ChoirStaff`.
    ChoirStaff,
    /// `\new StaffGroup`.
    StaffGroup,
    /// `\new Voice` directement dans le `\score`.
    Voice,
    /// `\new ChordNames` / `\context ChordNames` / `\chords` : une grille de
    /// symboles, gravée comme harmonies sur la portée voisine, pas comme une
    /// portée de notes (`lily/parser.yy`, `mode_changing_head_with_context` ;
    /// `scm/scheme-engravers.scm`, `Chord_name_engraver`).
    ChordNames {
        /// `\with { chordChanges = ##t }` : n'écrire le symbole qu'à un
        /// changement (`Chord_name_engraver`, `scm/scheme-engravers.scm`).
        chord_changes: bool,
    },
    /// Contexte inconnu (`\new Lyrics`, `\new FiguredBass`…).
    Other,
}

impl GroupKind {
    /// Nature correspondant au nom de contexte LilyPond.
    ///
    /// Les noms de contextes sont insensibles à la casse pour LilyPond :
    /// `\new voice` et `\new Voice` désignent le même contexte. Les partitions
    /// Mutopia anciennes écrivent souvent `\new voice`, `\context staff`…
    pub(crate) fn from_name(name: &str) -> Self {
        let minuscules = name.to_ascii_lowercase();
        // Contextes dérivés de `Voice` (`CueVoice`, `DrumVoice`,
        // `VaticanaVoice`, `GregorianTranscriptionVoice`…,
        // `ly/engraver-init.ly`) : ce sont des voix de la portée, pas des
        // contextes de portée. Les traiter comme `Other` les faisait ignorer
        // par l'interpréteur (`nested_context`) et perdait leurs notes
        // (`cue-clef-manually`, `midi-drums`, `lyric-combine-derived-voice`).
        if minuscules.ends_with("voice") {
            return Self::Voice;
        }
        match minuscules.as_str() {
            "staff" | "drumstaff" => Self::Staff,
            "pianostaff" | "grandstaff" => Self::PianoStaff,
            "choirstaff" => Self::ChoirStaff,
            "staffgroup" | "onestaff" => Self::StaffGroup,
            "voice" => Self::Voice,
            "chordnames" => Self::ChordNames {
                chord_changes: false,
            },
            _ => Self::Other,
        }
    }
}

/// Groupe de portées englobant une portée, tel que rencontré par le lecteur.
///
/// Les groupes sont enregistrés du plus externe au plus interne sur chaque
/// portée qu'ils contiennent. Le constructeur s'en sert pour empiler les
/// accolades et crochets dans l'ordre des colonnes
/// (`SystemLayout::setBracketsXPosition`) et pour reconstituer les parties
/// partagées par un groupe imbriqué.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct GroupRef {
    /// Nature du contexte (`PianoStaff`, `ChoirStaff`, `StaffGroup`…).
    pub kind: GroupKind,
    /// Position de la portée dans le groupe (0 pour celle qui porte le symbole).
    pub position: usize,
    /// Nombre de portées couvertes par le groupe.
    pub count: usize,
    /// Identifiant stable du groupe, distinct pour deux groupes frères.
    pub id: usize,
}

/// Une voix nommée ou anonyme d'une portée.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct VoiceBlock {
    /// Nom du contexte (`\new Voice = "…"`), s'il existe.
    pub name: Option<String>,
    /// Musique de la voix.
    pub music: Music,
}

/// Un bloc de paroles.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LyricsBlock {
    /// Nom de la voix cible (`\lyricsto "…" `), ou vide pour `\addlyrics`.
    pub target: String,
    /// Syllabes, dans l'ordre.
    pub syllables: Vec<Syllable>,
    /// Rang du couplet (`stanza`), à partir de zéro.
    pub verse: usize,
    /// Texte réel du `\set stanza` (`"1."`, `"3."`, `"R."`), à poser devant
    /// la première syllabe du bloc. `None` si la source n'en porte pas.
    pub stanza: Option<String>,
    /// Placement des paroles par rapport à la portée cible : `\with {
    /// alignAboveContext = "…" }` place la ligne au-dessus (`Placement::Above`),
    /// `\with { alignBelowContext = "…" }` (et le défaut) en dessous.
    pub placement: Placement,
}

/// Une syllabe de paroles.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Syllable {
    /// Texte de la syllabe.
    pub text: String,
    /// Étiquette `\set stanza` posée immédiatement avant cette syllabe.
    /// La conserver sur la syllabe (et non sur le bloc) permet à un couplet
    /// inséré en variable de garder son étiquette à sa propre position.
    pub stanza: Option<String>,
    /// Vrai si la syllabe est suivie de `--` (mot continué).
    pub hyphen: bool,
    /// Vrai si la syllabe est suivie de `__` (mélisme).
    pub extender: bool,
    /// Vrai pour `\skip 1` : pas de syllabe sur cet accord.
    pub skip: bool,
    /// Durée explicite d'une syllabe (`la4`), pour un alignement par tick
    /// quand les paroles ne sont pas rattachées par `\lyricsto`.
    pub ticks: Option<scoretk_core::model::Fraction>,
}

/// Une portée du bloc `\score`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct StaffBlock {
    /// Nom du contexte (`\new Staff = "…"`).
    pub name: Option<String>,
    /// Vrai pour un `\context Staff = "…"` (contexte **retrouvé**),
    /// faux pour un `\new Staff = "…"` (contexte créé).
    ///
    /// `lily/context.cc` (`find_create_context`, l. 269-273 ; `unchecked_find`,
    /// l. 200-231) réutilise le premier contexte du même nom, alors que
    /// `\new` en crée toujours un nouveau. Deux portées du modèle issues du
    /// même contexte `Staff` partagent donc un seul `Audio_staff`
    /// (`lily/staff-performer.cc` l. 164-182), même si le modèle les sépare.
    pub existing: bool,
    /// Noms d'instrument (`\with { instrumentName = … }`).
    pub instrument_name: Option<String>,
    /// Nom abrégé (`shortInstrumentName`).
    pub short_instrument_name: Option<String>,
    /// `midiInstrument` (`\with { midiInstrument = "…" }`), propriété de
    /// `Staff` lue par `Staff_performer` (`lily/staff-performer.cc:244`) :
    /// elle fixe le programme MIDI de la partie, pas son nom gravé.
    pub midi_instrument: Option<String>,
    /// `midiExpression` : volume du canal (0..=1).
    pub midi_expression: Option<f64>,
    /// `midiPanPosition` : panoramique du canal (0..=1).
    pub midi_pan: Option<f64>,
    /// Vrai si la portée est gravée mais absente du MIDI
    /// (`\with { \remove "Staff_performer" }`).
    pub muted: bool,
    /// `\with { midiMergeUnisons = ##t }` : le performer MIDI ne joue
    /// qu'une attaque pour deux notes de même hauteur qui se chevauchent
    /// (`lily/midi-walker.cc:95-115`).
    pub merge_unisons: bool,
    /// Surcharge portée par `\with { \consists/\remove Merge_rests_engraver }`
    /// pour cette portée seule : `Some(true)` / `Some(false)` si le graveur est
    /// nommé dans le `\with`, `None` sinon (héritage du `\layout`).
    /// Portage de `Merge_rests_engraver` (`scm/scheme-engravers.scm:385-461`),
    /// qui n'est pas dans `ly/engraver-init.ly` : inactif par défaut.
    pub merge_matching_rests: Option<bool>,
    /// Faux pour une portée de type NullVoice : gravée dans le modèle mais
    /// masquée à l'export (`Staff::visible`, `<staff-details print-object="no">`).
    pub visible: bool,
    /// Vrai si cette portée commence après la précédente du même groupe.
    ///
    /// Dans un groupe de portées, une **séquence** `{ \new Staff … \new Staff … }`
    /// joue les portées l'une après l'autre (`lily/parser.yy`
    /// `sequential_music`), alors qu'un `<< … >>` les joue ensemble. Vérifié
    /// sur LilyPond 2.27 : `\new StaffGroup { \new Staff { c'1 } \new Staff { e'1 } }`
    /// produit deux pistes, la seconde à partir du temps 4.
    pub sequence_start: bool,
    /// Vrai pour les autres portées du **même** élément de séquence que la
    /// portée marquée `sequence_start`.
    ///
    /// `\new Staff c1 << { c1 } \new Staff { c1 } >>` : le `\new Staff`
    /// imbriqué est créé au moment courant, comme le premier élément du
    /// `<< … >>`, pas à zéro (`lily/context-specced-music-iterator.cc:38-99`,
    /// `create_contexts` crée le contexte à la position de l'itérateur). Il
    /// partage donc le début calculé pour son élément.
    pub sequence_continue: bool,
    /// `\midi { \context { \Staff \remove "Staff_performer" }
    /// \context { \Voice \consists "Staff_performer" } }` : chaque `Voice`
    /// reçoit son propre `Audio_staff`, donc sa piste MIDI
    /// (`lily/staff-performer.cc:138-182`, `get_audio_staff`).
    pub midi_voices_as_staves: bool,
    /// Voix de la portée.
    pub voices: Vec<VoiceBlock>,
    /// Paroles attachées à une voix de la portée.
    pub lyrics: Vec<LyricsBlock>,
    /// Groupes englobants, du plus externe au plus interne ; vide pour une
    /// portée directement contenue dans le `\score`.
    pub groups: Vec<GroupRef>,
}

impl StaffBlock {
    /// Portée vide.
    pub(crate) fn new() -> Self {
        Self {
            name: None,
            existing: false,
            instrument_name: None,
            short_instrument_name: None,
            midi_instrument: None,
            midi_expression: None,
            midi_pan: None,
            muted: false,
            merge_unisons: false,
            merge_matching_rests: None,
            visible: true,
            sequence_start: false,
            sequence_continue: false,
            midi_voices_as_staves: false,
            voices: Vec::new(),
            lyrics: Vec::new(),
            groups: Vec::new(),
        }
    }
}

/// Un groupe du bloc `\score` (partie).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct GroupBlock {
    /// Nature du contexte.
    pub kind: GroupKind,
    /// Vrai pour un `\context` (contexte existant retrouvé), faux pour un
    /// `\new` : seul le premier peut prolonger la voix courante sans ouvrir
    /// une nouvelle piste.
    pub existing: bool,
    /// Vrai quand ce groupe ouvre un élément d'une séquence `{ … }` après un
    /// élément précédent. Sa musique commence alors après celle du précédent
    /// (`lily/parser.yy` `sequential_music`), et non au tick 0 comme les
    /// éléments simultanés d'un `<< … >>`. Sert à la reprise de contextes
    /// nommés (`\context Staff = "x"` réapparaissant plus loin).
    pub sequence_start: bool,
    /// Début absolu imposé par une branche ossia : le contexte ouvert par un
    /// élément de `{ … }` commence à l'écoulement **de sa branche**, pas après
    /// la musique des autres branches d'un `<< … >>`
    /// (`lily/context-specced-music-iterator.cc:38-99`).
    pub absolute_start: Option<Fraction>,
    /// Nom d'instrument du groupe (`\with`).
    pub instrument_name: Option<String>,
    /// Nom abrégé du groupe.
    pub short_instrument_name: Option<String>,
    /// `midiInstrument` porté par le groupe (`\with`).
    pub midi_instrument: Option<String>,
    /// Portées du groupe ; un `\new Staff` isolé en compte une.
    pub staves: Vec<StaffBlock>,
    /// Paroles directement dans le groupe.
    pub lyrics: Vec<LyricsBlock>,
}

/// Contenu d'un bloc `\score`.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ScoreAst {
    /// Groupes et portées, dans l'ordre du fichier.
    pub groups: Vec<GroupBlock>,
    /// Paroles trouvées hors portée.
    pub lyrics: Vec<LyricsBlock>,
}

/// Métadonnées lues dans `\header`.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct HeaderAst {
    /// Champ du `\header` et sa valeur, dans l'ordre du fichier.
    pub entries: Vec<(String, String)>,
    /// Taille `\fontsize #n` portée par un champ en markup, par nom de champ
    /// (Notation Reference §8.3 et §21.1.2).
    pub font_sizes: Vec<(String, f64)>,
    /// Champs dont le markup contient `\bold` (§8.3) : signal standard qui
    /// distingue un titre d'œuvre d'un simple crédit de titre.
    pub bold_fields: Vec<String>,
}

impl HeaderAst {
    /// Valeur d'un champ, s'il existe.
    pub(crate) fn get(&self, field: &str) -> Option<&str> {
        self.entries
            .iter()
            .find(|(name, _)| name == field)
            .map(|(_, value)| value.as_str())
    }
}

/// Document LilyPond lu.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Document {
    /// Version annoncée par `\version`.
    pub version: Option<String>,
    /// Langue des hauteurs (`\language`).
    pub language: String,
    /// En-tête.
    pub header: HeaderAst,
    /// Réglages de `\paper` (format de page, marges), en millimètres.
    pub paper: HeaderAst,
    /// Line geometry of the `\paper` blocks.
    pub paper_lines: crate::line_geometry::LineSettings,
    /// Line geometry of the `\layout` blocks outside any `\score`.
    pub layout_lines: crate::line_geometry::LineSettings,
    /// Line geometry of the engraved `\score`'s own `\layout`.
    pub score_lines: crate::line_geometry::LineSettings,
    /// Taille globale de la portée en points `#(set-global-staff-size n)`
    /// (Notation Reference §27.2) : `Spatium = n × 2540/7227/4 mm`.
    pub staff_size: Option<f64>,
    /// Bloc `\score`, s'il existe.
    pub score: Option<ScoreAst>,
    /// Toutes les partitions candidates, avec la recommandation.
    pub candidates: crate::scores::ScoreCandidates,
    /// Message d'erreur quand un index de partition demandé n'existe pas.
    pub score_selection_error: Option<String>,
    /// Écart chromatique (demi-tons) d'un second `\score` MIDI dont la musique
    /// est la même que la partition gravée enveloppée dans `\transpose`
    /// (Notation Reference §1.2.2, §24.3). `None` sinon : seul l'écrivain MIDI
    /// s'en sert, les autres écrivains gardent la partition gravée.
    pub playback_transposition: Option<i32>,
    /// `\articulate` a été rencontré : l'écrivain MIDI applique les facteurs
    /// de `ly/articulate.ly`.
    pub playback_articulate: bool,
    /// `\unfoldRepeats` a été rencontré : les reprises sont dépliées.
    pub playback_unfold_repeats: bool,
    /// Tags retirés par le second `\score` MIDI (`\removeWithTag`) : les notes
    /// de la gravure qui les portent restent écrites mais ne sont pas jouées.
    pub playback_removed_tags: Vec<String>,
    /// `\set melismaBusyProperties = #'()` a été lu : `\lyricsto` ne saute
    /// alors aucune note. Par défaut, les notes sous une liaison
    /// d'expression et les continuations de liaison sont sautées.
    pub melisma_busy_disabled: bool,
    /// `autoBeaming` posé hors musique (`\set Staff.autoBeaming`,
    /// `Score.autoBeaming`) et transmis comme état initial des voix ; `None`
    /// vaut `##t` (`ly/engraver-init.ly`).
    pub auto_beaming: Option<bool>,
    /// Le bloc `\layout` a explicitement retiré `Timing_translator` du
    /// contexte `Score` et l'a ajouté à `Staff` : les `\time` sont alors
    /// propres à chaque portée (polymétrie). Sans ce déplacement, tout
    /// `\time` vaut pour toutes les portées à partir de sa position.
    pub staff_local_timing: bool,
    /// `\layout` charge `Merge_rests_engraver` dans le contexte `Staff` :
    /// les portées de ce type fusionnent alors les silences identiques de
    /// leurs voix (`scm/scheme-engravers.scm:385-461`, inactif par défaut).
    pub merge_rests_layout_staff: bool,
    /// Idem pour le contexte `Score` : le graveur y voit les silences de
    /// toutes les portées et les fusionne (effet global, pas seulement par
    /// portée). Un `\consists` dans `\Voice` n'a en revanche aucun effet
    /// (un seul silence par voix à un instant donné, condition
    /// `has-at-least-two?` de `merge-rests`).
    pub merge_rests_layout_score: bool,
    /// `showFirstLength` (`scm/music-functions.scm:1526-1600`) : longueur du
    /// début conservée ; le MIDI ne joue que cette partie au début.
    pub show_first_length: Option<Fraction>,
    /// `showLastLength` : longueur de la fin conservée ; le temps sauté est
    /// replié (`lily/score-performer.cc:151-176`, `midiSkipOffset`).
    pub show_last_length: Option<Fraction>,
}
